//! Runtime configuration, read from `FELTPREP_*` environment variables (plus a few
//! command-line overrides in `main.rs`).
//!
//! Every limit has a conservative default sized for the shared `ubuntu-vm` host (D-8);
//! self-hosters raise them in their own environment.

use std::net::SocketAddr;
use std::path::PathBuf;

use rand::Rng;
use serde::Serialize;
use url::Url;

/// Google OAuth 2.0 / OIDC configuration (`D-14`: Sign in with Google is the sole hosted sign-in provider).
#[derive(Clone, Debug)]
pub struct GoogleOAuthConfig {
    pub client_id: String,
    pub client_secret: String,
    pub auth_url: String,
    pub token_url: String,
    pub jwks_url: String,
    pub issuers: Vec<String>,
}

/// Stripe hosted billing configuration (`P2.6`, `Q-6`), active only when `FELTPREP_MODE=hosted`.
#[derive(Clone, Debug)]
pub struct StripeConfig {
    pub secret_key: String,
    pub webhook_secret: String,
    pub price_id_monthly: Option<String>,
    pub price_id_annual: Option<String>,
    pub api_base: String,
    pub webhook_tolerance_secs: i64,
}

impl StripeConfig {
    pub fn price_for_interval(&self, interval: &str) -> Option<&str> {
        match interval {
            "monthly" => self.price_id_monthly.as_deref(),
            "annual" => self.price_id_annual.as_deref(),
            _ => None,
        }
    }

    pub fn plan_for_price(&self, price_id: &str) -> Option<&'static str> {
        if self.price_id_monthly.as_deref() == Some(price_id) {
            Some("monthly")
        } else if self.price_id_annual.as_deref() == Some(price_id) {
            Some("annual")
        } else {
            None
        }
    }
}

/// The two deployment modes (D-14).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// MIT self-hosting: every endpoint is open to the single local operator.
    Selfhost,
    /// `feltprep.com`: compute and private storage need sign-in plus a subscription.
    Hosted,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Selfhost => "selfhost",
            Mode::Hosted => "hosted",
        }
    }
}

/// Everything the server needs to start.
#[derive(Clone, Debug)]
pub struct Config {
    pub mode: Mode,
    pub bind: SocketAddr,
    pub database_url: String,
    /// Root for `.fpsol` archives (`solutions/`) and warm-start checkpoints (`checkpoints/`).
    pub data_dir: PathBuf,
    /// Optional static web bundle to serve at `/` (local and Docker runs; Caddy serves
    /// it on `ubuntu-vm`).
    pub static_dir: Option<PathBuf>,
    /// Read-only candidate check mode (`FELTPREP_CANDIDATE=1`): never mutate jobs, run
    /// migrations, or start solves.
    pub candidate: bool,
    /// Apply pending migrations at startup. Defaults on in `selfhost`, off in `hosted`,
    /// where the migration role runs `feltprep-api migrate` instead.
    pub auto_migrate: bool,
    /// Git revision reported by `/healthz`.
    pub revision: String,
    /// Admission budget for solver working sets, in bytes.
    pub max_solve_mem_bytes: u64,
    pub max_concurrent_solves: usize,
    /// Most jobs that may wait behind the running ones.
    pub max_queue_len: usize,
    /// Size of the dedicated Rayon pool that runs every solve.
    pub threads: usize,
    /// Ceiling on `max_iterations` (and on resume's additional iterations).
    pub max_iterations: u64,
    /// Request body cap for JSON endpoints.
    pub max_body_bytes: usize,
    /// Request body cap for `.fpsol` / `.json` solution imports (`POST /api/v1/solutions/import`).
    pub max_import_bytes: usize,
    /// Memory budget for the in-memory LRU `SolutionView` inspection cache, in bytes.
    pub cache_mem_bytes: usize,
    /// Per-user storage quota covering `.fpsol` archives plus `.fpckpt` checkpoints, in bytes (Q-6).
    pub user_storage_bytes: u64,
    /// Maximum time a warm-start `.fpckpt` checkpoint is kept idle before pruning.
    pub checkpoint_ttl_secs: u64,
    /// Global disk cap across all `.fpckpt` warm-start checkpoints, in bytes (LRU-pruned).
    pub max_checkpoint_disk_bytes: u64,
    /// Directory holding curated pre-solved `.fpsol` examples seeded on boot.
    pub examples_dir: Option<PathBuf>,
    /// Extra origins allowed on unsafe methods besides the request's own host.
    pub allowed_origins: Vec<String>,
    /// Take the client address from the last `X-Forwarded-For` hop (behind Caddy).
    pub trust_proxy: bool,
    /// General API requests per minute per client.
    pub rate_limit_per_min: u32,
    /// Preflight / solve / resume / import requests per minute per client.
    pub compute_rate_limit_per_min: u32,
    /// Auth initiation / verification requests per minute per client (`P1.4`).
    pub auth_rate_limit_per_min: u32,
    /// Public base URL (used for Google OAuth callback redirects and cookie `Secure` flag).
    pub public_url: String,
    /// Whether auth cookies carry the `Secure` attribute (true outside loopback or under `https://`).
    pub cookie_secure: bool,
    /// Secret key used to sign short-lived OAuth state/nonce cookies.
    pub session_secret: Vec<u8>,
    /// Session lifetime in seconds (default 30 days).
    pub session_ttl_secs: u64,
    /// Normalized lowercase emails automatically promoted to the super-admin `owner` role (`D-14`).
    pub owner_emails: Vec<String>,
    /// Google OIDC client credentials (`Sign in with Google`, sole hosted sign-in provider).
    pub google: Option<GoogleOAuthConfig>,
    /// Stripe subscription & webhook credentials (active only under `FELTPREP_MODE=hosted`).
    pub stripe: Option<StripeConfig>,
    /// Seconds a finished job stays in memory for status and SSE replay.
    pub job_retention_secs: u64,
    /// Seconds between SSE keepalive comments.
    pub sse_keepalive_secs: u64,
    /// Optional read-only Unix domain socket path for privacy-preserving aggregate counts (`P6.2`).
    pub admin_socket: Option<PathBuf>,
}

pub const DEFAULT_BIND: &str = "127.0.0.1:4326";

impl Config {
    /// Reads configuration from the process environment, falling back to a `REVISION`
    /// file in the working directory or release root when `FELTPREP_REVISION` is unset.
    pub fn from_env() -> Result<Config, String> {
        let mut cfg = Config::from_lookup(|k| std::env::var(k).ok())?;
        if std::env::var("FELTPREP_REVISION").map(|v| v.trim().is_empty()).unwrap_or(true) {
            if let Some(rev) = read_revision_file() {
                cfg.revision = rev;
            }
        }
        Ok(cfg)
    }

    /// Reads configuration through `get`, so tests can supply a fake environment.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Config, String> {
        let var = |k: &str| get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let mode = match var("FELTPREP_MODE").as_deref() {
            None | Some("selfhost") => Mode::Selfhost,
            Some("hosted") => Mode::Hosted,
            Some(other) => return Err(format!("FELTPREP_MODE must be `selfhost` or `hosted`, got `{other}`")),
        };
        let bind = var("FELTPREP_BIND")
            .unwrap_or_else(|| DEFAULT_BIND.to_string())
            .parse::<SocketAddr>()
            .map_err(|e| format!("FELTPREP_BIND: {e}"))?;
        let database_url = var("DATABASE_URL").ok_or("DATABASE_URL is required")?;
        let data_dir = PathBuf::from(var("FELTPREP_DATA_DIR").unwrap_or_else(|| "./artifacts/data".to_string()));
        let static_dir = var("FELTPREP_STATIC_DIR").map(PathBuf::from);
        let candidate = parse_bool(&var, "FELTPREP_CANDIDATE", false)?;
        let auto_migrate = parse_bool(&var, "FELTPREP_AUTO_MIGRATE", mode == Mode::Selfhost)?;
        let revision = var("FELTPREP_REVISION")
            .or_else(|| option_env!("FELTPREP_REVISION").map(str::to_string))
            .unwrap_or_else(|| "dev".to_string());
        let default_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
        let public_url =
            var("FELTPREP_PUBLIC_URL").unwrap_or_else(|| format!("http://{bind}")).trim_end_matches('/').to_string();
        let parsed_public = Url::parse(&public_url).map_err(|e| format!("FELTPREP_PUBLIC_URL: {e}"))?;
        let default_secure = parsed_public.scheme() == "https"
            || !matches!(parsed_public.host_str(), Some("localhost" | "127.0.0.1" | "[::1]" | "::1"));
        let cookie_secure = parse_bool(&var, "FELTPREP_COOKIE_SECURE", default_secure)?;
        let session_secret = match var("FELTPREP_SESSION_SECRET") {
            Some(s) => s.into_bytes(),
            None => {
                let mut key = vec![0u8; 32];
                rand::rng().fill_bytes(&mut key);
                key
            }
        };
        let session_ttl_days = parse_num::<u64>(&var, "FELTPREP_SESSION_TTL_DAYS", 30)?;
        let owner_emails = var("FELTPREP_OWNER_EMAILS")
            .map(|v| v.split(',').map(|e| e.trim().to_ascii_lowercase()).filter(|e| !e.is_empty()).collect::<Vec<_>>())
            .unwrap_or_default();

        let google = match (var("FELTPREP_GOOGLE_CLIENT_ID"), var("FELTPREP_GOOGLE_CLIENT_SECRET")) {
            (Some(client_id), Some(client_secret)) => {
                let issuers = var("FELTPREP_GOOGLE_ISSUERS")
                    .map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
                    .unwrap_or_else(|| vec!["https://accounts.google.com".into(), "accounts.google.com".into()]);
                Some(GoogleOAuthConfig {
                    client_id,
                    client_secret,
                    auth_url: var("FELTPREP_GOOGLE_AUTH_URL")
                        .unwrap_or_else(|| "https://accounts.google.com/o/oauth2/v2/auth".into()),
                    token_url: var("FELTPREP_GOOGLE_TOKEN_URL")
                        .unwrap_or_else(|| "https://oauth2.googleapis.com/token".into()),
                    jwks_url: var("FELTPREP_GOOGLE_JWKS_URL")
                        .unwrap_or_else(|| "https://www.googleapis.com/oauth2/v3/certs".into()),
                    issuers,
                })
            }
            (None, None) => None,
            _ => {
                return Err(
                    "FELTPREP_GOOGLE_CLIENT_ID and FELTPREP_GOOGLE_CLIENT_SECRET must both be set together".into()
                );
            }
        };

        let stripe = match (var("STRIPE_SECRET_KEY"), var("STRIPE_WEBHOOK_SECRET")) {
            (Some(secret_key), Some(webhook_secret)) => Some(StripeConfig {
                secret_key,
                webhook_secret,
                price_id_monthly: var("STRIPE_PRICE_ID_MONTHLY"),
                price_id_annual: var("STRIPE_PRICE_ID_ANNUAL"),
                api_base: var("STRIPE_API_BASE")
                    .unwrap_or_else(|| "https://api.stripe.com".into())
                    .trim_end_matches('/')
                    .to_string(),
                webhook_tolerance_secs: parse_num(&var, "STRIPE_WEBHOOK_TOLERANCE_SECS", 300)?,
            }),
            (None, None) => None,
            _ => {
                return Err("STRIPE_SECRET_KEY and STRIPE_WEBHOOK_SECRET must both be set together".into());
            }
        };

        let cfg = Config {
            mode,
            bind,
            database_url,
            data_dir,
            static_dir,
            candidate,
            auto_migrate,
            revision,
            max_solve_mem_bytes: parse_num::<u64>(&var, "FELTPREP_MAX_SOLVE_MEM_MB", 4096)?.saturating_mul(1 << 20),
            max_concurrent_solves: parse_num(&var, "FELTPREP_MAX_CONCURRENT_SOLVES", 1)?,
            max_queue_len: parse_num(&var, "FELTPREP_MAX_QUEUE_LEN", 4)?,
            threads: parse_num(&var, "FELTPREP_THREADS", default_threads)?,
            max_iterations: parse_num(&var, "FELTPREP_MAX_ITERATIONS", 5000)?,
            max_body_bytes: parse_num(&var, "FELTPREP_MAX_BODY_BYTES", 1 << 20)?,
            max_import_bytes: parse_num(&var, "FELTPREP_MAX_IMPORT_BYTES", 64 << 20)?,
            cache_mem_bytes: parse_num::<usize>(&var, "FELTPREP_CACHE_MEM_MB", 512)?.saturating_mul(1 << 20),
            user_storage_bytes: parse_num::<u64>(&var, "FELTPREP_USER_STORAGE_MB", 1024)?.saturating_mul(1 << 20),
            checkpoint_ttl_secs: parse_num(&var, "FELTPREP_CHECKPOINT_TTL_SECS", 86_400)?,
            max_checkpoint_disk_bytes: parse_num::<u64>(&var, "FELTPREP_MAX_CHECKPOINT_DISK_MB", 2048)?
                .saturating_mul(1 << 20),
            examples_dir: var("FELTPREP_EXAMPLES_DIR").map(PathBuf::from),
            allowed_origins: var("FELTPREP_ALLOWED_ORIGINS")
                .map(|v| {
                    v.split(',').map(|o| o.trim().trim_end_matches('/').to_string()).filter(|o| !o.is_empty()).collect()
                })
                .unwrap_or_default(),
            trust_proxy: parse_bool(&var, "FELTPREP_TRUST_PROXY", false)?,
            rate_limit_per_min: parse_num(&var, "FELTPREP_RATE_LIMIT_PER_MIN", 600)?,
            compute_rate_limit_per_min: parse_num(&var, "FELTPREP_COMPUTE_RATE_LIMIT_PER_MIN", 30)?,
            auth_rate_limit_per_min: parse_num(&var, "FELTPREP_AUTH_RATE_LIMIT_PER_MIN", 10)?,
            public_url,
            cookie_secure,
            session_secret,
            session_ttl_secs: session_ttl_days.saturating_mul(86_400),
            owner_emails,
            google,
            stripe,
            job_retention_secs: parse_num(&var, "FELTPREP_JOB_RETENTION_SECS", 3600)?,
            sse_keepalive_secs: parse_num(&var, "FELTPREP_SSE_KEEPALIVE_SECS", 15)?,
            admin_socket: var("FELTPREP_ADMIN_SOCKET").map(PathBuf::from),
        };
        cfg.check()?;
        Ok(cfg)
    }

    /// Rejects values the server cannot run with.
    pub fn check(&self) -> Result<(), String> {
        if self.max_concurrent_solves == 0 {
            return Err("FELTPREP_MAX_CONCURRENT_SOLVES must be at least 1".into());
        }
        if self.threads == 0 {
            return Err("FELTPREP_THREADS must be at least 1".into());
        }
        if self.max_iterations == 0 {
            return Err("FELTPREP_MAX_ITERATIONS must be at least 1".into());
        }
        if self.max_solve_mem_bytes == 0 {
            return Err("FELTPREP_MAX_SOLVE_MEM_MB must be at least 1".into());
        }
        if self.max_body_bytes < 1024 {
            return Err("FELTPREP_MAX_BODY_BYTES must be at least 1024".into());
        }
        if self.max_import_bytes < 1024 {
            return Err("FELTPREP_MAX_IMPORT_BYTES must be at least 1024".into());
        }
        if self.cache_mem_bytes == 0 {
            return Err("FELTPREP_CACHE_MEM_MB must be at least 1".into());
        }
        if self.user_storage_bytes == 0 {
            return Err("FELTPREP_USER_STORAGE_MB must be at least 1".into());
        }
        if self.rate_limit_per_min == 0 || self.compute_rate_limit_per_min == 0 || self.auth_rate_limit_per_min == 0 {
            return Err("rate limits must be at least 1 per minute".into());
        }
        if self.session_ttl_secs == 0 {
            return Err("FELTPREP_SESSION_TTL_DAYS must be at least 1".into());
        }
        if self.session_secret.len() < 16 {
            return Err("FELTPREP_SESSION_SECRET must be at least 16 bytes".into());
        }
        if self.sse_keepalive_secs == 0 {
            return Err("FELTPREP_SSE_KEEPALIVE_SECS must be at least 1".into());
        }
        if let Some(s) = &self.stripe {
            if s.webhook_tolerance_secs <= 0 {
                return Err("STRIPE_WEBHOOK_TOLERANCE_SECS must be positive".into());
            }
            Url::parse(&s.api_base).map_err(|e| format!("STRIPE_API_BASE: {e}"))?;
        }
        Ok(())
    }

    pub fn billing_enabled(&self) -> bool {
        self.mode == Mode::Hosted && self.stripe.is_some()
    }

    pub fn is_owner_email(&self, normalized_email: &str) -> bool {
        self.owner_emails.iter().any(|e| e == normalized_email)
    }

    pub fn enabled_auth_providers(&self) -> Vec<&'static str> {
        if self.mode != Mode::Hosted {
            return Vec::new();
        }
        if self.google.is_some() {
            vec!["google"]
        } else {
            Vec::new()
        }
    }

    pub fn memory_budget_mb(&self) -> u64 {
        self.max_solve_mem_bytes >> 20
    }

    pub fn cache_mem_mb(&self) -> usize {
        self.cache_mem_bytes >> 20
    }

    pub fn user_storage_mb(&self) -> u64 {
        self.user_storage_bytes >> 20
    }

    /// Resolves the directory containing bundled curated `.fpsol` examples.
    ///
    /// Checks `FELTPREP_EXAMPLES_DIR` first, then `./solutions/examples`, next to the
    /// running binary (`<exe>/../solutions/examples`), and finally the workspace layout
    /// at compile time (`<manifest>/../solutions/examples`).
    pub fn resolved_examples_dir(&self) -> Option<PathBuf> {
        if let Some(dir) = &self.examples_dir {
            return Some(dir.clone());
        }
        let cwd = PathBuf::from("solutions/examples");
        if cwd.is_dir() {
            return Some(cwd);
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent().and_then(|p| p.parent()) {
                let beside = parent.join("solutions/examples");
                if beside.is_dir() {
                    return Some(beside);
                }
            }
        }
        let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../solutions/examples");
        if workspace.is_dir() {
            return Some(workspace);
        }
        None
    }
}

fn read_revision_file() -> Option<String> {
    let mut candidates = vec![PathBuf::from("REVISION")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent().and_then(|p| p.parent()) {
            candidates.push(parent.join("REVISION"));
        }
    }
    for path in candidates {
        if let Ok(text) = std::fs::read_to_string(path) {
            if let Some(line) = text.lines().next().map(str::trim).filter(|s| !s.is_empty()) {
                return Some(line.to_string());
            }
        }
    }
    None
}

fn parse_bool(var: &impl Fn(&str) -> Option<String>, key: &str, default: bool) -> Result<bool, String> {
    match var(key).as_deref() {
        None => Ok(default),
        Some("1" | "true" | "yes" | "on") => Ok(true),
        Some("0" | "false" | "no" | "off") => Ok(false),
        Some(other) => Err(format!("{key} must be a boolean (1/0, true/false), got `{other}`")),
    }
}

fn parse_num<T: std::str::FromStr>(var: &impl Fn(&str) -> Option<String>, key: &str, default: T) -> Result<T, String>
where
    T::Err: std::fmt::Display,
{
    match var(key) {
        None => Ok(default),
        Some(v) => v.parse::<T>().map_err(|e| format!("{key}: {e} (got `{v}`)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Result<Config, String> {
        let map: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Config::from_lookup(|k| map.get(k).cloned())
    }

    #[test]
    fn defaults_are_selfhost_on_loopback_4326() {
        let c = cfg(&[("DATABASE_URL", "postgres://x/feltprep")]).unwrap();
        assert_eq!(c.mode, Mode::Selfhost);
        assert_eq!(c.bind.to_string(), "127.0.0.1:4326");
        assert!(c.auto_migrate, "selfhost migrates itself by default");
        assert!(!c.candidate);
        assert_eq!(c.memory_budget_mb(), 4096);
        assert_eq!(c.max_concurrent_solves, 1);
    }

    #[test]
    fn hosted_mode_does_not_auto_migrate_and_parses_limits() {
        let c = cfg(&[
            ("DATABASE_URL", "postgres://x/feltprep"),
            ("FELTPREP_MODE", "hosted"),
            ("FELTPREP_MAX_SOLVE_MEM_MB", "512"),
            ("FELTPREP_ALLOWED_ORIGINS", "https://feltprep.com/, https://www.feltprep.com"),
            ("FELTPREP_TRUST_PROXY", "1"),
        ])
        .unwrap();
        assert_eq!(c.mode, Mode::Hosted);
        assert!(!c.auto_migrate);
        assert_eq!(c.max_solve_mem_bytes, 512 << 20);
        assert_eq!(c.allowed_origins, vec!["https://feltprep.com", "https://www.feltprep.com"]);
        assert!(c.trust_proxy);
    }

    #[test]
    fn bad_values_are_refused_loudly() {
        assert!(cfg(&[]).unwrap_err().contains("DATABASE_URL"));
        assert!(cfg(&[("DATABASE_URL", "x"), ("FELTPREP_MODE", "public")]).unwrap_err().contains("FELTPREP_MODE"));
        assert!(cfg(&[("DATABASE_URL", "x"), ("FELTPREP_THREADS", "0")]).unwrap_err().contains("THREADS"));
        assert!(cfg(&[("DATABASE_URL", "x"), ("FELTPREP_CANDIDATE", "maybe")]).unwrap_err().contains("boolean"));
        assert!(cfg(&[("DATABASE_URL", "x"), ("FELTPREP_MAX_QUEUE_LEN", "-1")]).is_err());
        assert!(cfg(&[("DATABASE_URL", "x"), ("FELTPREP_GOOGLE_CLIENT_ID", "only-id")]).is_err());
        assert!(cfg(&[("DATABASE_URL", "x"), ("FELTPREP_SESSION_SECRET", "too-short")]).is_err());
        let prod = cfg(&[
            ("DATABASE_URL", "x"),
            ("FELTPREP_MODE", "hosted"),
            ("FELTPREP_PUBLIC_URL", "https://feltprep.com/"),
            ("FELTPREP_OWNER_EMAILS", "StephenVSawyer@gmail.com"),
            ("FELTPREP_GOOGLE_CLIENT_ID", "cid"),
            ("FELTPREP_GOOGLE_CLIENT_SECRET", "csec"),
        ])
        .unwrap();
        assert!(prod.cookie_secure, "https public URL enables Secure cookies");
        assert_eq!(prod.public_url, "https://feltprep.com");
        assert!(prod.is_owner_email("stephenvsawyer@gmail.com"));
        assert_eq!(prod.enabled_auth_providers(), vec!["google"]);

        let unconfigured = cfg(&[("DATABASE_URL", "x"), ("FELTPREP_MODE", "hosted")]).unwrap();
        assert!(unconfigured.enabled_auth_providers().is_empty());
        assert!(!unconfigured.billing_enabled());

        assert!(cfg(&[("DATABASE_URL", "x"), ("STRIPE_SECRET_KEY", "sk_test_1")]).unwrap_err().contains("STRIPE_"));
        let billed = cfg(&[
            ("DATABASE_URL", "x"),
            ("FELTPREP_MODE", "hosted"),
            ("STRIPE_SECRET_KEY", "sk_test_1"),
            ("STRIPE_WEBHOOK_SECRET", "whsec_test_1"),
            ("STRIPE_PRICE_ID_MONTHLY", "price_m"),
            ("STRIPE_PRICE_ID_ANNUAL", "price_a"),
        ])
        .unwrap();
        assert!(billed.billing_enabled());
        assert_eq!(billed.stripe.as_ref().unwrap().price_for_interval("monthly"), Some("price_m"));
        assert_eq!(billed.stripe.as_ref().unwrap().plan_for_price("price_a"), Some("annual"));

        let selfhost_with_stripe = cfg(&[
            ("DATABASE_URL", "x"),
            ("FELTPREP_MODE", "selfhost"),
            ("STRIPE_SECRET_KEY", "sk_test_1"),
            ("STRIPE_WEBHOOK_SECRET", "whsec_test_1"),
        ])
        .unwrap();
        assert!(!selfhost_with_stripe.billing_enabled(), "selfhost mode never enables Stripe billing");
    }
}
