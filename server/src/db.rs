//! PostgreSQL pool and embedded migrations.

use std::collections::HashSet;
use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::{Executor, PgPool};

/// Every migration under `server/migrations/`, embedded at compile time.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Connects with sane pool limits. `search_path`, when given, is set on every
/// connection (tests isolate themselves in a throwaway schema; on `ubuntu-vm` the
/// roles' own `search_path` selects the `app` schema instead).
pub async fn connect(url: &str, search_path: Option<String>) -> Result<PgPool, sqlx::Error> {
    connect_with_role(url, search_path, None).await
}

/// Connects with optional `search_path` and `SET ROLE` (used by `feltprep-api migrate`
/// when `DB_OWNER_ROLE` / `FELTPREP_MIGRATION_ROLE` is configured for NOINHERIT
/// least-privilege migration roles on `ubuntu-vm`).
pub async fn connect_with_role(
    url: &str,
    search_path: Option<String>,
    owner_role: Option<String>,
) -> Result<PgPool, sqlx::Error> {
    if let Some(ref role) = owner_role {
        if !is_safe_pg_ident(role) {
            return Err(sqlx::Error::Configuration(format!("invalid PostgreSQL role identifier: `{role}`").into()));
        }
    }
    let mut opts = PgPoolOptions::new().max_connections(10).acquire_timeout(Duration::from_secs(5));
    if search_path.is_some() || owner_role.is_some() {
        opts = opts.after_connect(move |conn, _meta| {
            let schema = search_path.clone();
            let role = owner_role.clone();
            Box::pin(async move {
                if let Some(role) = role {
                    let stmt = format!("SET ROLE \"{role}\"");
                    conn.execute(sqlx::AssertSqlSafe(stmt)).await?;
                }
                if let Some(schema) = schema {
                    // The schema name comes from test setup, never from a request; quotes are
                    // stripped anyway before it is spliced into the statement.
                    let stmt = format!("SET search_path TO \"{}\"", schema.replace('"', ""));
                    conn.execute(sqlx::AssertSqlSafe(stmt)).await?;
                }
                Ok(())
            })
        });
    }
    opts.connect(url).await
}

fn is_safe_pg_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !s.as_bytes()[0].is_ascii_digit()
}

/// Schema readiness: `ok` when every embedded migration is applied, `pending` when
/// some are not, `error` when the ledger cannot be read.
pub async fn schema_status(db: &PgPool) -> &'static str {
    let applied: Result<Vec<(i64,)>, _> =
        sqlx::query_as("SELECT version FROM _sqlx_migrations WHERE success").fetch_all(db).await;
    match applied {
        Ok(rows) => {
            let have: HashSet<i64> = rows.into_iter().map(|r| r.0).collect();
            if MIGRATOR.iter().all(|m| have.contains(&m.version)) {
                "ok"
            } else {
                "pending"
            }
        }
        Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("42P01") => "pending",
        Err(_) => "error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pg_ident_validation_rejects_injection_and_empty() {
        assert!(is_safe_pg_ident("feltprep_owner"));
        assert!(is_safe_pg_ident("app_role_2"));
        assert!(!is_safe_pg_ident(""));
        assert!(!is_safe_pg_ident("1bad"));
        assert!(!is_safe_pg_ident("feltprep_owner; DROP TABLE users"));
        assert!(!is_safe_pg_ident("feltprep-owner"));
        assert!(!is_safe_pg_ident("feltprep\"owner"));
    }
}
