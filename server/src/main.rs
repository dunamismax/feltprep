//! `feltprep-api` entry point.
//!
//! ```text
//! feltprep-api [serve] [--bind ADDR] [--static-dir DIR]   # default: serve
//! feltprep-api migrate                                    # apply migrations and exit
//! feltprep-api --counts [--json] [--socket PATH]          # privacy-safe aggregate counts
//! ```
//!
//! Configuration comes from `FELTPREP_*` environment variables (see `config.rs` and
//! `docs/api.md`).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};
use feltprep_server::config::Config;
use feltprep_server::counts;
use feltprep_server::jobs::{JobManager, Limits};
use feltprep_server::state::AppState;
use feltprep_server::{db, router};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "feltprep-api", version, about = "FeltPrep solver API server")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Listen address (overrides FELTPREP_BIND).
    #[arg(long, global = true)]
    bind: Option<SocketAddr>,
    /// Serve a static web bundle at `/` (overrides FELTPREP_STATIC_DIR).
    #[arg(long, global = true)]
    static_dir: Option<PathBuf>,
    /// Print privacy-preserving aggregate operational counts and exit.
    #[arg(long)]
    counts: bool,
    /// Emit JSON output for `--counts` / `counts`.
    #[arg(long, global = true)]
    json: bool,
    /// Path to the read-only admin Unix socket (defaults to FELTPREP_ADMIN_SOCKET or /run/feltprep-api/admin.sock).
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the HTTP server (default).
    Serve,
    /// Apply pending database migrations and exit.
    Migrate,
    /// Print privacy-preserving aggregate operational counts and exit.
    Counts,
}

/// How long shutdown waits for running solves to write their snapshots.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(60);

fn main() -> ExitCode {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env("FELTPREP_LOG")
                .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=info")),
        )
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .with_writer(std::io::stderr)
        .init();

    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("feltprep-api: cannot start runtime: {e}");
            return ExitCode::FAILURE;
        }
    };

    if cli.counts || matches!(cli.command, Some(Command::Counts)) {
        let result = runtime.block_on(print_counts(cli.socket, cli.json));
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("feltprep-api: {e}");
                ExitCode::FAILURE
            }
        };
    }

    let mut config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("feltprep-api: configuration error: {e}");
            return ExitCode::from(2);
        }
    };
    if let Some(b) = cli.bind {
        config.bind = b;
    }
    if let Some(d) = cli.static_dir {
        config.static_dir = Some(d);
    }

    let result = runtime.block_on(async move {
        match cli.command {
            Some(Command::Migrate) => migrate(&config).await,
            Some(Command::Serve) | None => serve(config).await,
            Some(Command::Counts) => unreachable!(),
        }
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn print_counts(socket_arg: Option<PathBuf>, as_json: bool) -> Result<(), String> {
    let explicit_socket = socket_arg.or_else(|| {
        std::env::var("FELTPREP_ADMIN_SOCKET")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
    });
    let default_socket = PathBuf::from(counts::DEFAULT_ADMIN_SOCKET);
    let snapshot = if let Some(sock) = explicit_socket {
        counts::read_admin_socket(&sock).await?
    } else if default_socket.exists() {
        counts::read_admin_socket(&default_socket).await?
    } else {
        let database_url =
            std::env::var("DATABASE_URL").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).ok_or_else(
                || format!("neither admin socket ({}) nor DATABASE_URL is available", counts::DEFAULT_ADMIN_SOCKET),
            )?;
        let pool = db::connect(&database_url, None)
            .await
            .map_err(|e| format!("cannot connect to database ({})", feltprep_server::error::db_error_kind(&e)))?;
        let c = counts::collect(&pool, None, None)
            .await
            .map_err(|e| format!("cannot query aggregate counts ({})", feltprep_server::error::db_error_kind(&e)))?;
        pool.close().await;
        c
    };
    if as_json {
        let out = serde_json::to_string_pretty(&snapshot).map_err(|e| format!("serialize counts: {e}"))?;
        println!("{out}");
    } else {
        println!("{}", counts::format_summary(&snapshot));
    }
    Ok(())
}

async fn migrate(config: &Config) -> Result<(), String> {
    let owner_role = std::env::var("DB_OWNER_ROLE")
        .or_else(|_| std::env::var("FELTPREP_MIGRATION_ROLE"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let pool = db::connect_with_role(&config.database_url, None, owner_role.clone())
        .await
        .map_err(|e| format!("database: {}", feltprep_server::error::db_error_kind(&e)))?;
    db::MIGRATOR.run(&pool).await.map_err(|e| format!("migration failed: {e}"))?;
    tracing::info!(owner_role = owner_role.as_deref().unwrap_or("default"), "migrations applied");
    Ok(())
}

async fn serve(config: Config) -> Result<(), String> {
    let pool = db::connect(&config.database_url, None)
        .await
        .map_err(|e| format!("cannot connect to the database ({})", feltprep_server::error::db_error_kind(&e)))?;

    if config.candidate {
        tracing::info!("candidate mode: read-only checks only (no migrations, no job changes, no solves)");
    } else {
        if config.auto_migrate {
            db::MIGRATOR.run(&pool).await.map_err(|e| format!("migration failed: {e}"))?;
        }
        if db::schema_status(&pool).await != "ok" {
            return Err("database schema is not up to date; run `feltprep-api migrate`".into());
        }
        let n = JobManager::reconcile_interrupted(&pool)
            .await
            .map_err(|e| format!("cannot reconcile jobs ({})", feltprep_server::error::db_error_kind(&e)))?;
        if n > 0 {
            tracing::warn!(jobs = n, "marked jobs interrupted by the previous shutdown as failed");
        }
    }

    let jobs = JobManager::new(
        pool.clone(),
        config.data_dir.clone(),
        config.threads,
        Limits {
            max_solve_mem_bytes: config.max_solve_mem_bytes,
            max_concurrent_solves: config.max_concurrent_solves,
            max_queue_len: config.max_queue_len,
            retention: Duration::from_secs(config.job_retention_secs),
            user_storage_bytes: config.user_storage_bytes,
            checkpoint_ttl_secs: config.checkpoint_ttl_secs,
            max_checkpoint_disk_bytes: config.max_checkpoint_disk_bytes,
        },
        !config.candidate,
    )?;
    if !config.candidate {
        jobs.prepare_dirs().map_err(|e| format!("cannot create data directories: {e}"))?;
        if let Some(examples_dir) = config.resolved_examples_dir() {
            let n = feltprep_server::store::seed_featured_examples(&pool, &config.data_dir, &examples_dir).await?;
            tracing::info!(examples = n, dir = %examples_dir.display(), "featured examples ready");
        } else {
            tracing::warn!("no featured examples directory found; set FELTPREP_EXAMPLES_DIR if needed");
        }
        jobs.prune_checkpoints().await;
        let sweeper = jobs.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            loop {
                tick.tick().await;
                sweeper.sweep();
                sweeper.prune_checkpoints().await;
            }
        });
    }

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let bind = config.bind;
    if config.mode == feltprep_server::config::Mode::Hosted && config.google.is_none() {
        tracing::warn!(
            "hosted mode started without FELTPREP_GOOGLE_CLIENT_ID / FELTPREP_GOOGLE_CLIENT_SECRET; Sign in with Google is disabled"
        );
    }
    if config.mode == feltprep_server::config::Mode::Hosted && config.owner_emails.is_empty() {
        tracing::warn!("hosted mode started without FELTPREP_OWNER_EMAILS; no super-admin account configured");
    }
    tracing::info!(
        %bind,
        mode = config.mode.as_str(),
        revision = %config.revision,
        threads = config.threads,
        memory_budget_mb = config.memory_budget_mb(),
        "feltprep-api starting"
    );
    let is_candidate = config.candidate;
    let admin_socket = config.admin_socket.clone();
    let state = AppState::new(config, pool.clone(), jobs.clone(), shutdown_rx);
    if !is_candidate {
        let (reset_flops, resumed_reports) = state.reports().reconcile_and_resume().await.map_err(|e| {
            format!("cannot reconcile aggregate reports ({})", feltprep_server::error::db_error_kind(&e))
        })?;
        if reset_flops > 0 || resumed_reports > 0 {
            tracing::info!(
                reset_flops,
                resumed_reports,
                "reconciled interrupted aggregate report flops and resumed active reports"
            );
        }
    }
    #[cfg(unix)]
    let admin_socket_task = if !is_candidate {
        if let Some(sock_path) = admin_socket {
            Some(counts::spawn_admin_socket(sock_path, state.clone())?)
        } else {
            None
        }
    } else {
        None
    };
    let drain_reports = state.reports().clone();
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    let listener = tokio::net::TcpListener::bind(bind).await.map_err(|e| format!("cannot bind {bind}: {e}"))?;

    let drain_jobs = jobs.clone();
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            tracing::info!("shutdown requested; interrupting reports, cancelling solves, and closing streams");
            let _ = shutdown_tx.send(true);
            drain_reports.shutdown(SHUTDOWN_GRACE).await;
            drain_jobs.shutdown(SHUTDOWN_GRACE).await;
        })
        .await
        .map_err(|e| format!("server error: {e}"))?;
    #[cfg(unix)]
    if let Some(task) = admin_socket_task {
        let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
    }
    pool.close().await;
    tracing::info!("feltprep-api stopped");
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
    }
}
