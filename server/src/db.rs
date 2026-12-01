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
    let mut opts = PgPoolOptions::new().max_connections(10).acquire_timeout(Duration::from_secs(5));
    if let Some(schema) = search_path {
        opts = opts.after_connect(move |conn, _meta| {
            let schema = schema.clone();
            Box::pin(async move {
                // The schema name comes from test setup, never from a request; quotes are
                // stripped anyway before it is spliced into the statement.
                let stmt = format!("SET search_path TO \"{}\"", schema.replace('"', ""));
                conn.execute(sqlx::AssertSqlSafe(stmt)).await?;
                Ok(())
            })
        });
    }
    opts.connect(url).await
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
