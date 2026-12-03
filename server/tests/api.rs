//! End-to-end API tests against a real PostgreSQL 18 database.
//!
//! Set `FELTPREP_TEST_DATABASE_URL` to a disposable database whose name contains
//! `test` (CI does). Each test runs in its own throwaway schema and data directory.
//! Without the variable the tests print a skip notice and pass, so `cargo test` on a
//! machine without PostgreSQL still works; CI always sets it.

use std::net::SocketAddr;
use std::time::Duration;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use engine::solution::Solution;
use feltprep_server::config::{Config, Mode};
use feltprep_server::jobs::{JobManager, Limits};
use feltprep_server::state::AppState;
use feltprep_server::{db, router};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

struct TestApp {
    router: Router,
    state: AppState,
    pool: PgPool,
    admin: PgPool,
    schema: String,
    data: tempfile::TempDir,
    _shutdown: tokio::sync::watch::Sender<bool>,
}

fn database_name(url: &str) -> &str {
    url.split('?').next().unwrap_or("").rsplit('/').next().unwrap_or("")
}

async fn spawn_app(mode: Mode, tweak: impl FnOnce(&mut Config)) -> Option<TestApp> {
    let Ok(url) = std::env::var("FELTPREP_TEST_DATABASE_URL") else {
        eprintln!("skipping: FELTPREP_TEST_DATABASE_URL is not set");
        return None;
    };
    assert!(
        database_name(&url).contains("test"),
        "FELTPREP_TEST_DATABASE_URL must name a disposable database containing `test`"
    );
    let schema = format!("fp_test_{}", Uuid::new_v4().simple());
    let admin = PgPoolOptions::new().max_connections(1).connect(&url).await.expect("connect test database");
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA \"{schema}\""))).execute(&admin).await.unwrap();
    let pool = db::connect(&url, Some(schema.clone())).await.unwrap();
    db::MIGRATOR.run(&pool).await.unwrap();

    let data = tempfile::tempdir().unwrap();
    let data_path = data.path().to_string_lossy().to_string();
    let mode_str = mode.as_str().to_string();
    let mut config = Config::from_lookup(|k| match k {
        "DATABASE_URL" => Some(url.clone()),
        "FELTPREP_MODE" => Some(mode_str.clone()),
        "FELTPREP_DATA_DIR" => Some(data_path.clone()),
        "FELTPREP_THREADS" => Some("2".into()),
        "FELTPREP_SSE_KEEPALIVE_SECS" => Some("1".into()),
        _ => None,
    })
    .unwrap();
    tweak(&mut config);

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
    )
    .unwrap();
    jobs.prepare_dirs().unwrap();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let state = AppState::new(config, pool.clone(), jobs, rx);
    Some(TestApp { router: router(state.clone()), state, pool, admin, schema, data, _shutdown: tx })
}

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: Value,
}

impl TestApp {
    async fn send(&self, req: Request<Body>) -> Reply {
        let resp = self.router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::String(String::from_utf8_lossy(&bytes).into()));
        Reply { status, headers, body }
    }

    async fn get(&self, path: &str) -> Reply {
        self.send(Request::get(path).body(Body::empty()).unwrap()).await
    }

    async fn post(&self, path: &str, body: Value) -> Reply {
        self.send(
            Request::post(path)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::HOST, "127.0.0.1:4326")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
    }

    async fn patch(&self, path: &str, body: Value) -> Reply {
        self.send(
            Request::patch(path)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::HOST, "127.0.0.1:4326")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
    }

    async fn delete(&self, path: &str) -> Reply {
        self.send(Request::delete(path).header(header::HOST, "127.0.0.1:4326").body(Body::empty()).unwrap()).await
    }

    async fn get_bytes(&self, path: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
        let resp = self.router.clone().oneshot(Request::get(path).body(Body::empty()).unwrap()).await.unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes().to_vec();
        (status, headers, bytes)
    }

    async fn post_bytes(&self, path: &str, content_type: &str, bytes: Vec<u8>) -> Reply {
        self.send(
            Request::post(path)
                .header(header::CONTENT_TYPE, content_type)
                .header(header::HOST, "127.0.0.1:4326")
                .body(Body::from(bytes))
                .unwrap(),
        )
        .await
    }

    async fn seed_featured(&self) -> usize {
        let dir = self.state.config().resolved_examples_dir().expect("bundled solutions/examples dir");
        feltprep_server::store::seed_featured_examples(&self.pool, self.data.path(), &dir).await.unwrap()
    }

    async fn solve_and_wait(&self, cfg: Value, report_every: u64) -> String {
        let r = self.post("/api/v1/solves", json!({ "config": cfg, "report_every": report_every })).await;
        assert_eq!(r.status, StatusCode::ACCEPTED, "{}", r.body);
        let id = r.body["id"].as_str().unwrap();
        let events = self.sse(&format!("/api/v1/solves/{id}/events"), |_, _| false).await;
        let (name, last) = events.last().unwrap();
        assert_eq!(name, "completed", "{events:?}");
        last["result"]["solution_id"].as_str().unwrap().to_string()
    }

    /// Reads SSE events until a terminal one (or `stop_after` returns true), bounded
    /// by wall-clock time.
    async fn sse(&self, path: &str, mut stop_after: impl FnMut(&str, &Value) -> bool) -> Vec<(String, Value)> {
        let resp = self.router.clone().oneshot(Request::get(path).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()[header::CONTENT_TYPE], "text/event-stream");
        let mut body = resp.into_body();
        let mut buf = String::new();
        let mut out = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
        loop {
            let frame = tokio::time::timeout_at(deadline, body.frame()).await.expect("SSE stream timed out");
            let Some(frame) = frame else { break };
            let frame = frame.unwrap();
            let Some(data) = frame.data_ref() else { continue };
            buf.push_str(std::str::from_utf8(data).unwrap());
            while let Some(end) = buf.find("\n\n") {
                let chunk: String = buf.drain(..end + 2).collect();
                let mut name = String::new();
                let mut payload = String::new();
                for line in chunk.lines() {
                    if let Some(v) = line.strip_prefix("event:") {
                        name = v.trim().to_string();
                    } else if let Some(v) = line.strip_prefix("data:") {
                        payload.push_str(v.trim());
                    }
                }
                if name.is_empty() {
                    continue; // keepalive comment
                }
                let value: Value = serde_json::from_str(&payload).unwrap();
                let stop = stop_after(&name, &value);
                let terminal = matches!(name.as_str(), "completed" | "cancelled" | "failed");
                out.push((name, value));
                if stop || terminal {
                    return out;
                }
            }
        }
        out
    }

    async fn cleanup(self) {
        self.pool.close().await;
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP SCHEMA \"{}\" CASCADE", self.schema)))
            .execute(&self.admin)
            .await
            .unwrap();
    }
}

/// A small river spot that solves in well under a second.
fn river_cfg(max_iterations: u64) -> Value {
    json!({
        "board": "Ks 7d 2c 8h 3d",
        "oop_range": "KK,QQ,A4s,A5s,K8s",
        "ip_range": "TT,JJ,AK,KQ",
        "effective_stack": 20.0,
        "starting_pot": 10.0,
        "max_iterations": max_iterations,
        "target_exploitability": 0.0,
        "sizings": {
            "oop": { "river": { "bet": { "percents": [50.0], "allin": true } } },
            "ip": { "river": { "bet": { "percents": [50.0], "allin": true }, "raise": { "percents": [100.0], "allin": true } } }
        }
    })
}

/// The canonical turn benchmark spot: slow enough to cancel and queue behind.
fn slow_turn_cfg() -> Value {
    json!({
        "board": "Qs Jh 2h 8c",
        "oop_range": "22+,A2s+,K4s+,Q5s+,J6s+,T6s+,96s+,86s+,75s+,65s,54s,A8o+,K9o+,QTo+,J9o+",
        "ip_range": "22+,A2s+,K2s+,Q2s+,J2s+,T3s+,95s+,85s+,74s+,64s+,53s+,43s,A5o+,K8o+,Q9o+,J9o+,T9o,98o",
        "effective_stack": 97.5,
        "starting_pot": 5.5,
        "max_iterations": 5000,
        "target_exploitability": 0.0,
        "sizings": {
            "oop": { "turn": { "bet": { "percents": [75.0], "allin": false } }, "river": { "bet": { "percents": [75.0], "allin": true } } },
            "ip": {
                "turn": { "bet": { "percents": [75.0], "allin": false }, "raise": { "percents": [60.0], "allin": false } },
                "river": { "bet": { "percents": [75.0], "allin": true }, "raise": { "percents": [60.0], "allin": false } }
            }
        }
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn healthz_and_config_report_mode_limits_and_presets() {
    let Some(app) = spawn_app(Mode::Selfhost, |c| c.revision = "abc123".into()).await else { return };
    let r = app.get("/healthz").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(r.body["status"], "ok");
    assert_eq!(r.body["database"], "ok");
    assert_eq!(r.body["schema"], "ok");
    assert_eq!(r.body["mode"], "selfhost");
    assert_eq!(r.body["revision"], "abc123");
    assert_eq!(r.body["active_solves"], 0);
    assert_eq!(r.body["queued_solves"], 0);
    assert_eq!(r.body["memory_budget_mb"], 4096);
    assert_eq!(r.headers[header::X_FRAME_OPTIONS], "DENY");
    assert!(r.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap().contains("default-src 'self'"));

    let c = app.get("/api/v1/config").await;
    assert_eq!(c.status, StatusCode::OK);
    assert_eq!(c.body["mode"], "selfhost");
    assert_eq!(c.body["auth"]["required_for_solve"], false);
    assert_eq!(c.body["storage_modes"], json!(["f32", "i16"]));
    assert_eq!(c.body["presets"]["sizings"].as_array().unwrap().len(), 3);
    assert!(c.body["presets"]["ranges"].as_array().unwrap().len() >= 4);
    assert!(c.body["limits"]["max_iterations"].as_u64().unwrap() > 0);

    let missing = app.get("/api/v1/nope").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.body["error"]["code"], "not_found");
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn preflight_reports_exact_stats_and_budget_verdicts() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    let r = app.post("/api/v1/preflight", json!({ "config": river_cfg(50) })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["street"], "river");
    assert_eq!(r.body["metric"], "exploitability");
    assert_eq!(r.body["fits"], true);
    assert_eq!(r.body["verdict"], "fits");
    assert_eq!(r.body["stats"]["boards"], 1);
    assert!(r.body["stats"]["nodes"]["total"].as_u64().unwrap() > 3);
    let f32b = r.body["admission_bytes_f32"].as_u64().unwrap();
    let i16b = r.body["admission_bytes_i16"].as_u64().unwrap();
    assert!(i16b < f32b, "i16 needs less memory ({i16b} vs {f32b})");
    app.cleanup().await;

    // A budget smaller than the tree: preflight says so, and a solve is refused 422
    // with the exact byte figures, before anything is allocated.
    let Some(app) = spawn_app(Mode::Selfhost, |c| c.max_solve_mem_bytes = 1000).await else { return };
    let r = app.post("/api/v1/preflight", json!({ "config": river_cfg(50) })).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["fits"], false);
    assert_eq!(r.body["verdict"], "too_large");
    let s = app.post("/api/v1/solves", json!({ "config": river_cfg(50) })).await;
    assert_eq!(s.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", s.body);
    assert_eq!(s.body["error"]["code"], "memory_budget_exceeded");
    assert_eq!(s.body["error"]["budget_bytes"], 1000);
    assert!(s.body["error"]["needed_bytes"].as_u64().unwrap() > 1000);
    let n: (i64,) = sqlx::query_as("SELECT count(*) FROM solve_jobs").fetch_one(&app.pool).await.unwrap();
    assert_eq!(n.0, 0, "a refused solve leaves no job row");
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalid_configs_are_refused_with_clear_errors() {
    let Some(app) = spawn_app(Mode::Selfhost, |c| c.max_iterations = 1000).await else { return };
    let mut dup = river_cfg(10);
    dup["board"] = json!("Ks Ks 2c 8h 3d");
    let mut unknown = river_cfg(10);
    unknown["bogus_field"] = json!(1);
    let mut sampling = river_cfg(10);
    sampling["turn_chance_sampling"] = json!(true);
    for (cfg, needle) in [
        (dup, ""),
        (unknown, "bogus_field"),
        (sampling, "turn_chance_sampling"),
        (river_cfg(1_000_000), "max_iterations"),
    ] {
        for path in ["/api/v1/preflight", "/api/v1/solves"] {
            let r = app.post(path, json!({ "config": cfg })).await;
            assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{path}: {}", r.body);
            assert_eq!(r.body["error"]["code"], "invalid_config");
            assert!(r.body["error"]["message"].as_str().unwrap().contains(needle), "{}", r.body);
        }
    }
    let r = app.post("/api/v1/solves", json!({ "config": river_cfg(10), "report_every": 0 })).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    let bad_json = app
        .send(
            Request::post("/api/v1/solves")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{not json"))
                .unwrap(),
        )
        .await;
    assert_eq!(bad_json.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_json.body["error"]["code"], "bad_request");
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn full_solve_streams_measured_progress_and_writes_a_valid_fpsol() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    let r = app.post("/api/v1/solves", json!({ "config": river_cfg(40), "report_every": 5 })).await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{}", r.body);
    let id = r.body["id"].as_str().unwrap().to_string();
    assert_eq!(r.headers[header::LOCATION], format!("/api/v1/solves/{id}"));
    assert_eq!(r.body["events_url"], format!("/api/v1/solves/{id}/events"));

    let events = app.sse(&format!("/api/v1/solves/{id}/events"), |_, _| false).await;
    assert_eq!(events[0].0, "snapshot");
    let (last_name, last) = events.last().unwrap();
    assert_eq!(last_name, "completed", "{events:?}");
    // The snapshot carries the curve so far; live progress events carry the rest.
    let mut iterations: Vec<u64> =
        events[0].1["progress"].as_array().unwrap().iter().map(|p| p["iteration"].as_u64().unwrap()).collect();
    iterations.extend(events.iter().filter(|(n, _)| n == "progress").map(|(_, p)| p["iteration"].as_u64().unwrap()));
    assert_eq!(iterations, vec![5, 10, 15, 20, 25, 30, 35, 40]);
    for (name, p) in &events {
        if name == "progress" {
            assert!(p["exploitability_pct_of_pot"].as_f64().unwrap().is_finite());
            assert_eq!(p["gain"].as_array().unwrap().len(), 2);
        }
    }
    let result = &last["result"];
    assert_eq!(result["iterations"], 40);
    let sid = result["solution_id"].as_str().unwrap();

    let job = app.get(&format!("/api/v1/solves/{id}")).await;
    assert_eq!(job.status, StatusCode::OK);
    assert_eq!(job.body["status"], "completed");
    assert_eq!(job.body["progress"].as_array().unwrap().len(), 8);
    assert_eq!(job.body["result"]["solution_id"], sid);

    let path = app.data.path().join("solutions").join(format!("{sid}.fpsol"));
    let sol = Solution::load_fpsol(&path).expect("valid .fpsol with structure guard");
    assert_eq!(sol.meta.iterations, 40);
    let measured = result["exploitability_pct_of_pot"].as_f64().unwrap();
    assert!((sol.meta.exploitability_pct_of_pot as f64 - measured).abs() < 1e-6);
    assert!(app.data.path().join("checkpoints").join(format!("{sid}.fpckpt")).exists());
    assert_eq!(std::fs::metadata(&path).unwrap().len(), result["file_bytes"].as_u64().unwrap());

    let row: (String, i64, Option<Uuid>) =
        sqlx::query_as("SELECT status, iterations, result_solution_id FROM solve_jobs WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(row.0, "completed");
    assert_eq!(row.1, 40);
    assert_eq!(row.2.unwrap().to_string(), sid);

    // A finished job's stream replays the final state and ends at once.
    let replay = app.sse(&format!("/api/v1/solves/{id}/events"), |_, _| false).await;
    assert_eq!(replay.len(), 1);
    assert_eq!(replay[0].1["status"], "completed");

    let list = app.get("/api/v1/solves").await;
    assert_eq!(list.body["items"][0]["id"], id);
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn solve_deeper_resumes_from_the_checkpoint() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    let r = app.post("/api/v1/solves", json!({ "config": river_cfg(20), "report_every": 10 })).await;
    let id = r.body["id"].as_str().unwrap().to_string();
    let done = app.sse(&format!("/api/v1/solves/{id}/events"), |_, _| false).await;
    let first = done.last().unwrap().1["result"].clone();
    let sid = first["solution_id"].as_str().unwrap();

    let r = app
        .post(
            &format!("/api/v1/solutions/{sid}/resume"),
            json!({ "additional_iterations": 30, "target_exploitability": 0.0, "report_every": 10 }),
        )
        .await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{}", r.body);
    assert_eq!(r.body["kind"], "resume");
    assert_eq!(r.body["parent_solution_id"], sid);
    let rid = r.body["id"].as_str().unwrap();
    let events = app.sse(&format!("/api/v1/solves/{rid}/events"), |_, _| false).await;
    let (name, last) = events.last().unwrap();
    assert_eq!(name, "completed", "{events:?}");
    assert_eq!(last["result"]["iterations"], 50, "20 + 30 iterations, continued not restarted");
    let progress: Vec<u64> =
        events.iter().filter(|(n, _)| n == "progress").map(|(_, p)| p["iteration"].as_u64().unwrap()).collect();
    assert_eq!(progress.last(), Some(&50));
    assert!(
        last["result"]["exploitability_pct_of_pot"].as_f64().unwrap()
            <= first["exploitability_pct_of_pot"].as_f64().unwrap(),
        "deeper is at least as converged"
    );

    let unknown = app.post(&format!("/api/v1/solutions/{}/resume", Uuid::new_v4()), json!({})).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_mid_solve_snapshots_the_partial_solution() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    let r = app.post("/api/v1/solves", json!({ "config": slow_turn_cfg(), "report_every": 1 })).await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{}", r.body);
    let id = r.body["id"].as_str().unwrap().to_string();

    let seen = app.sse(&format!("/api/v1/solves/{id}/events"), |name, _| name == "progress").await;
    assert_eq!(seen.last().unwrap().0, "progress");
    let c = app.post(&format!("/api/v1/solves/{id}/cancel"), json!({})).await;
    assert_eq!(c.status, StatusCode::ACCEPTED, "{}", c.body);

    let rest = app.sse(&format!("/api/v1/solves/{id}/events"), |_, _| false).await;
    // Either the live `cancelled` event or, if it already finished, the final snapshot;
    // both carry `result` at the top level.
    let (name, last) = rest.last().unwrap();
    assert!(matches!(name.as_str(), "cancelled" | "snapshot"), "{rest:?}");
    let sid = last["result"]["solution_id"].as_str().expect("a cancelled solve with progress keeps a snapshot");
    let sol = Solution::load_fpsol(app.data.path().join("solutions").join(format!("{sid}.fpsol"))).unwrap();
    assert!(sol.meta.iterations >= 1 && sol.meta.iterations < 5000);

    let job = app.get(&format!("/api/v1/solves/{id}")).await;
    assert_eq!(job.body["status"], "cancelled");
    let health = app.get("/healthz").await;
    assert_eq!(health.body["active_solves"], 0);
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_full_queue_applies_backpressure() {
    let Some(app) = spawn_app(Mode::Selfhost, |c| {
        c.max_concurrent_solves = 1;
        c.max_queue_len = 1;
    })
    .await
    else {
        return;
    };
    let a = app.post("/api/v1/solves", json!({ "config": slow_turn_cfg(), "report_every": 50 })).await;
    assert_eq!(a.status, StatusCode::ACCEPTED);
    let b = app.post("/api/v1/solves", json!({ "config": river_cfg(10) })).await;
    assert_eq!(b.status, StatusCode::ACCEPTED);
    assert_eq!(b.body["status"], "queued");
    assert_eq!(b.body["queue_position"], 1);
    let c = app.post("/api/v1/solves", json!({ "config": river_cfg(10) })).await;
    assert_eq!(c.status, StatusCode::TOO_MANY_REQUESTS, "{}", c.body);
    assert_eq!(c.body["error"]["code"], "queue_full");

    let health = app.get("/healthz").await;
    assert_eq!(health.body["active_solves"], 1);
    assert_eq!(health.body["queued_solves"], 1);

    // Cancelling the queued job takes effect immediately.
    let bid = b.body["id"].as_str().unwrap();
    let cb = app.post(&format!("/api/v1/solves/{bid}/cancel"), json!({})).await;
    assert_eq!(cb.body["status"], "cancelled");
    assert!(cb.body["result"].is_null());

    let aid = a.body["id"].as_str().unwrap();
    app.post(&format!("/api/v1/solves/{aid}/cancel"), json!({})).await;
    let end = app.sse(&format!("/api/v1/solves/{aid}/events"), |_, _| false).await;
    assert!(matches!(end.last().unwrap().0.as_str(), "cancelled" | "snapshot"));
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hosted_mode_refuses_every_unauthenticated_solve() {
    let Some(app) = spawn_app(Mode::Hosted, |_| {}).await else { return };
    assert_eq!(app.get("/healthz").await.body["mode"], "hosted");
    let c = app.get("/api/v1/config").await;
    assert_eq!(c.status, StatusCode::OK);
    assert_eq!(c.body["auth"]["required_for_solve"], true);
    for path in ["/api/v1/preflight", "/api/v1/solves"] {
        let r = app.post(path, json!({ "config": river_cfg(10) })).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(r.body["error"]["code"], "unauthenticated");
    }
    let id = Uuid::new_v4();
    for path in [format!("/api/v1/solves/{id}"), format!("/api/v1/solves/{id}/events"), "/api/v1/solves".to_string()] {
        assert_eq!(app.get(&path).await.status, StatusCode::UNAUTHORIZED, "{path}");
    }
    let r = app.post(&format!("/api/v1/solutions/{id}/resume"), json!({})).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let n: (i64,) = sqlx::query_as("SELECT count(*) FROM solve_jobs").fetch_one(&app.pool).await.unwrap();
    assert_eq!(n.0, 0);
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn foreign_origins_rate_limits_and_body_caps_are_enforced() {
    let Some(app) = spawn_app(Mode::Selfhost, |c| {
        c.compute_rate_limit_per_min = 2;
        c.max_body_bytes = 4096;
    })
    .await
    else {
        return;
    };
    let foreign = app
        .send(
            Request::post("/api/v1/preflight")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::HOST, "127.0.0.1:4326")
                .header(header::ORIGIN, "https://evil.example")
                .body(Body::from(json!({ "config": river_cfg(10) }).to_string()))
                .unwrap(),
        )
        .await;
    assert_eq!(foreign.status, StatusCode::FORBIDDEN);
    assert_eq!(foreign.body["error"]["code"], "forbidden_origin");

    let same = app
        .send(
            Request::post("/api/v1/preflight")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::HOST, "127.0.0.1:4326")
                .header(header::ORIGIN, "http://127.0.0.1:4326")
                .body(Body::from(json!({ "config": river_cfg(10) }).to_string()))
                .unwrap(),
        )
        .await;
    assert_eq!(same.status, StatusCode::OK, "{}", same.body);

    let peer: SocketAddr = "203.0.113.5:40000".parse().unwrap();
    let mut statuses = Vec::new();
    for _ in 0..3 {
        let mut req = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/preflight")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({ "config": river_cfg(10) }).to_string()))
            .unwrap();
        req.extensions_mut().insert(ConnectInfo(peer));
        let r = app.send(req).await;
        statuses.push(r.status);
        if r.status == StatusCode::TOO_MANY_REQUESTS {
            assert_eq!(r.body["error"]["code"], "rate_limited");
            assert!(r.headers.contains_key(header::RETRY_AFTER));
        }
    }
    assert_eq!(statuses, vec![StatusCode::OK, StatusCode::OK, StatusCode::TOO_MANY_REQUESTS]);

    let big = json!({ "config": river_cfg(10), "pad": "x".repeat(8192) });
    let r = app.post("/api/v1/preflight", big).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", r.body);
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn candidate_mode_is_read_only_and_restart_reconciles_jobs() {
    let Some(app) = spawn_app(Mode::Selfhost, |c| c.candidate = true).await else { return };
    let h = app.get("/healthz").await;
    assert_eq!(h.status, StatusCode::OK);
    assert_eq!(h.body["candidate"], true);
    assert_eq!(h.body["accepting_solves"], false);
    let r = app.post("/api/v1/solves", json!({ "config": river_cfg(10) })).await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.body["error"]["code"], "not_accepting");

    // A row a crashed process left `running` is failed on the next real startup.
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO solve_jobs (id, kind, status, street, board, storage_mode, payoff_unit, config, estimated_bytes) \
         VALUES ($1, 'solve', 'running', 'river', 'Ks 7d 2c 8h 3d', 'f32', 'chips', '{}', 0)",
    )
    .bind(id)
    .execute(&app.pool)
    .await
    .unwrap();
    assert_eq!(JobManager::reconcile_interrupted(&app.pool).await.unwrap(), 1);
    let row: (String, Option<String>) = sqlx::query_as("SELECT status, error FROM solve_jobs WHERE id = $1")
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(row.0, "failed");
    assert!(row.1.unwrap().contains("restart"));
    let j = app.get(&format!("/api/v1/solves/{id}")).await;
    assert_eq!(j.body["status"], "failed");
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn static_dir_serves_the_bundle_with_spa_fallback() {
    let site = tempfile::tempdir().unwrap();
    std::fs::write(site.path().join("index.html"), "<p>home</p>").unwrap();
    std::fs::write(site.path().join("style.html"), "<p>style</p>").unwrap();
    std::fs::write(site.path().join("200.html"), "<p>spa</p>").unwrap();
    std::fs::create_dir_all(site.path().join("_app/immutable")).unwrap();
    std::fs::write(site.path().join("_app/immutable/app.js"), "export{}").unwrap();
    let dir = site.path().to_path_buf();
    let Some(app) = spawn_app(Mode::Selfhost, move |c| c.static_dir = Some(dir)).await else { return };

    let home = app.get("/").await;
    assert_eq!(home.status, StatusCode::OK);
    assert_eq!(home.body, "<p>home</p>");
    assert_eq!(home.headers[header::CONTENT_TYPE], "text/html; charset=utf-8");
    assert_eq!(app.get("/style").await.body, "<p>style</p>");
    assert_eq!(app.get("/library/anything").await.body, "<p>spa</p>");
    let js = app.get("/_app/immutable/app.js").await;
    assert_eq!(js.headers[header::CACHE_CONTROL], "public, max-age=31536000, immutable");
    assert_eq!(js.headers[header::CONTENT_TYPE], "text/javascript; charset=utf-8");
    let api = app.get("/api/v1/unknown").await;
    assert_eq!(api.status, StatusCode::NOT_FOUND);
    assert_eq!(api.body["error"]["code"], "not_found");
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn featured_example_seeds_idempotently_and_is_inspectable_without_auth_in_hosted_mode() {
    let Some(app) = spawn_app(Mode::Hosted, |_| {}).await else { return };
    let expected = feltprep_server::store::FEATURED_EXAMPLES.len();
    assert_eq!(expected, 3, "bundled turn, river, and flop curated examples");
    assert_eq!(app.seed_featured().await, expected);
    assert_eq!(app.seed_featured().await, expected, "seeding twice must be idempotent");

    // Seed a private solution row owned by another user to verify strict isolation.
    let private_id = Uuid::new_v4();
    let other_user = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, email, display_name, role) VALUES ($1, 'other@example.com', 'Other', 'member')",
    )
    .bind(other_user)
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO solutions (id, user_id, title, street, board, pot, effective_stack, payoff_unit, \
         iterations, exploitability_pct, storage_mode, file_bytes, is_featured) \
         VALUES ($1, $2, 'Secret Spot', 'river', 'As Kd 2c 7h 3s', 10.0, 20.0, 'chips', 50, 0.2, 'f32', 1024, false)",
    )
    .bind(private_id)
    .bind(other_user)
    .execute(&app.pool)
    .await
    .unwrap();

    // Unauthenticated hosted caller can inspect all three featured examples freely (D-5).
    let feat = app.get("/api/v1/solutions/featured").await;
    assert_eq!(feat.status, StatusCode::OK, "{}", feat.body);
    let items = feat.body["items"].as_array().unwrap();
    assert_eq!(items.len(), expected);
    assert_eq!(feat.body["default"]["slug"], "turn-srp-qjh2h8c");
    assert_eq!(feat.body["default"]["is_featured"], true);
    assert!(
        feat.body["default"]["exploitability_pct"].as_f64().unwrap() <= 0.15,
        "curated turn spot must be solved to <= 0.15% pot"
    );
    let river = items.iter().find(|i| i["slug"] == "river-srp-qjh2h8c4d").expect("curated river example");
    assert_eq!(river["street"], "river");
    assert_eq!(river["storage_mode"], "f32");
    assert!(river["exploitability_pct"].as_f64().unwrap() <= 0.15);
    let flop = items.iter().find(|i| i["slug"] == "flop-srp-qjh2h").expect("curated flop example");
    assert_eq!(flop["street"], "flop");
    assert_eq!(flop["storage_mode"], "i16");
    assert!(flop["exploitability_pct"].as_f64().unwrap() <= 0.30);
    let fid = feat.body["default"]["id"].as_str().unwrap().to_string();

    // Listing in hosted mode while signed out shows ONLY featured examples, never private rows.
    let list = app.get("/api/v1/solutions").await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.body["total"], expected);
    assert!(list.body["items"].as_array().unwrap().iter().all(|i| i["is_featured"] == true));

    // Private solution IDs return 404 (never leaking existence).
    assert_eq!(app.get(&format!("/api/v1/solutions/{private_id}")).await.status, StatusCode::NOT_FOUND);
    assert_eq!(app.get(&format!("/api/v1/solutions/{private_id}/nodes/0")).await.status, StatusCode::NOT_FOUND);
    assert_eq!(app.get(&format!("/api/v1/solutions/{private_id}/export")).await.status, StatusCode::NOT_FOUND);

    // Mutations and imports remain blocked 401 in hosted mode without a session.
    assert_eq!(
        app.patch(&format!("/api/v1/solutions/{fid}"), json!({ "title": "x" })).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(app.delete(&format!("/api/v1/solutions/{fid}")).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        app.post_bytes("/api/v1/solutions/import", "application/octet-stream", vec![1, 2, 3]).await.status,
        StatusCode::UNAUTHORIZED
    );

    // Cold detail load warms the LRU cache; slug and UUID both work.
    let detail = app.get("/api/v1/solutions/turn-srp-qjh2h8c").await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.body);
    assert_eq!(detail.body["id"], fid);
    assert_eq!(detail.body["meta"]["board"], "Qs Jh 2h 8c");
    assert_eq!(detail.body["config"]["starting_pot"], 5.5);
    assert_eq!(app.state.cache().stats().entries, 1);
    assert_eq!(app.state.cache().stats().misses, 1);

    // Warm inspection hits RAM in milliseconds.
    let t_node = std::time::Instant::now();
    let root = app.get(&format!("/api/v1/solutions/{fid}/nodes/0")).await;
    let node_ms = t_node.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(root.status, StatusCode::OK, "{}", root.body);
    assert_eq!(root.body["node"]["kind"], "decision");
    assert_eq!(root.body["grid"].as_array().unwrap().len(), 169);
    assert_eq!(root.body["range_action_freqs"].as_array().unwrap().len(), 2);

    let t_analysis = std::time::Instant::now();
    let analysis = app.get(&format!("/api/v1/solutions/{fid}/nodes/0/analysis")).await;
    let analysis_ms = t_analysis.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(analysis.status, StatusCode::OK, "{}", analysis.body);
    assert_eq!(analysis.body["grid"].as_array().unwrap().len(), 169);
    assert!(!analysis.body["hand_categories"]["made"].as_array().unwrap().is_empty());
    assert!(!analysis.body["combos"].as_array().unwrap().is_empty());

    // Walk check -> check to reach the turn chance node and inspect its 52-card runout matrix.
    let check_child = root.body["node"]["actions"][0]["child"].as_u64().unwrap();
    let ip_node = app.get(&format!("/api/v1/solutions/{fid}/nodes/{check_child}")).await;
    let chance_node = ip_node.body["node"]["actions"][0]["child"].as_u64().unwrap();

    let t_runouts = std::time::Instant::now();
    let runouts = app.get(&format!("/api/v1/solutions/{fid}/nodes/{chance_node}/runouts")).await;
    let runouts_ms = t_runouts.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(runouts.status, StatusCode::OK, "{}", runouts.body);
    assert_eq!(runouts.body["cards"].as_array().unwrap().len(), 52);
    let live_cards = runouts.body["cards"].as_array().unwrap().iter().filter(|c| c["live"] == true).count();
    assert_eq!(live_cards, 48);

    // Runouts for a specific combo marks its two hole cards dead (46 live cards).
    let combo_runouts =
        app.get(&format!("/api/v1/solutions/{fid}/nodes/{chance_node}/runouts?player=0&combo=AhKh")).await;
    assert_eq!(combo_runouts.status, StatusCode::OK, "{}", combo_runouts.body);
    let live_combo = combo_runouts.body["cards"].as_array().unwrap().iter().filter(|c| c["live"] == true).count();
    assert_eq!(live_combo, 46);
    assert!(combo_runouts.body["cards"].as_array().unwrap().iter().any(|c| c["card"] == "Ah" && c["live"] == false));

    // Non-chance node returns 422 invalid_node.
    let bad_runout = app.get(&format!("/api/v1/solutions/{fid}/nodes/0/runouts")).await;
    assert_eq!(bad_runout.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(bad_runout.body["error"]["code"], "invalid_node");

    // Out-of-range node returns 404.
    assert_eq!(app.get(&format!("/api/v1/solutions/{fid}/nodes/999999")).await.status, StatusCode::NOT_FOUND);

    // Every warm inspection hit RAM (0 additional misses).
    let stats = app.state.cache().stats();
    assert_eq!(stats.misses, 1);
    assert!(stats.hits >= 5, "expected warm cache hits, got {stats:?}");
    eprintln!(
        "warm turn-srp-qjh2h8c inspection: node={node_ms:.2}ms analysis={analysis_ms:.2}ms runouts={runouts_ms:.2}ms"
    );

    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn library_crud_filtering_ev_weight_invariants_and_featured_read_only() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    assert_eq!(app.seed_featured().await, feltprep_server::store::FEATURED_EXAMPLES.len());

    // Featured solutions cannot be mutated or deleted even in selfhost mode.
    let fid = feltprep_server::store::FEATURED_TURN_SRP_ID;
    let fp = app.patch(&format!("/api/v1/solutions/{fid}"), json!({ "title": "Nope" })).await;
    assert_eq!(fp.status, StatusCode::FORBIDDEN);
    assert_eq!(fp.body["error"]["code"], "featured_read_only");
    let fd = app.delete(&format!("/api/v1/solutions/{fid}")).await;
    assert_eq!(fd.status, StatusCode::FORBIDDEN);
    assert_eq!(fd.body["error"]["code"], "featured_read_only");

    // Solve an asymmetric-mass river spot (Ac5c, As5s, AcAd vs AcKd, AdKc) and verify registration.
    let asym_cfg = json!({
        "board": "2h 7d 9c Jd 3s",
        "oop_range": "Ac5c,As5s,AcAd",
        "ip_range": "AcKd,AdKc",
        "effective_stack": 10.0,
        "starting_pot": 10.0,
        "raise_cap": 0,
        "max_iterations": 40,
        "target_exploitability": 0.0,
        "sizings": {
            "oop": { "river": { "bet": { "percents": [50.0], "allin": false } } },
            "ip": { "river": { "bet": { "percents": [50.0], "allin": false } } }
        }
    });
    let sid = app.solve_and_wait(asym_cfg, 20).await;

    // PATCH title, notes, and tags; verify filtering by street, board, tag, and q.
    let patched = app
        .patch(
            &format!("/api/v1/solutions/{sid}"),
            json!({ "title": "Asymmetric River Check", "notes": "Tests card removal", "tags": ["River", "Blocker", "river"] }),
        )
        .await;
    assert_eq!(patched.status, StatusCode::OK, "{}", patched.body);
    assert_eq!(patched.body["title"], "Asymmetric River Check");
    assert_eq!(patched.body["tags"], json!(["river", "blocker"]));
    assert_eq!(patched.body["has_checkpoint"], true);

    let filtered = app.get("/api/v1/solutions?street=river&board=9c&tag=blocker&q=removal").await;
    assert_eq!(filtered.status, StatusCode::OK, "{}", filtered.body);
    assert_eq!(filtered.body["total"], 1);
    assert_eq!(filtered.body["items"][0]["id"], sid);

    // Analysis must serialize zero-compatible-mass EV/equity/EQR as null (never 0.0) and
    // average A5s strictly by combo_ev_weights.
    let analysis = app.get(&format!("/api/v1/solutions/{sid}/nodes/0/analysis")).await;
    assert_eq!(analysis.status, StatusCode::OK, "{}", analysis.body);
    let combos = analysis.body["combos"].as_array().unwrap();
    let aa = combos.iter().find(|c| c["cards"] == "AcAd" || c["cards"] == "AdAc").unwrap();
    assert_eq!(aa["ev_weight"], 0.0);
    assert!(aa["ev"].is_null(), "zero compatible mass EV must be null, got {}", aa["ev"]);
    assert!(aa["equity"].is_null(), "zero compatible mass equity must be null");
    assert!(aa["eqr"].is_null(), "zero compatible mass EQR must be null");

    let c0 = combos.iter().find(|c| c["cards"] == "Ac5c" || c["cards"] == "5cAc").unwrap();
    let c1 = combos.iter().find(|c| c["cards"] == "As5s" || c["cards"] == "5sAs").unwrap();
    let w0 = c0["ev_weight"].as_f64().unwrap();
    let w1 = c1["ev_weight"].as_f64().unwrap();
    assert!((w0 - w1).abs() > 0.5);
    let expected_a5s = (c0["ev"].as_f64().unwrap() * w0 + c1["ev"].as_f64().unwrap() * w1) / (w0 + w1);
    let a5s_cell = analysis.body["grid"].as_array().unwrap().iter().find(|g| g["label"] == "A5s").unwrap();
    assert!((a5s_cell["ev"].as_f64().unwrap() - expected_a5s).abs() < 1e-4);

    // DELETE removes DB row, disk files, cache entry, and makes subsequent GET & resume 404.
    let del = app.delete(&format!("/api/v1/solutions/{sid}")).await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);
    assert!(!app.data.path().join("solutions").join(format!("{sid}.fpsol")).exists());
    assert!(!app.data.path().join("checkpoints").join(format!("{sid}.fpckpt")).exists());
    assert_eq!(app.get(&format!("/api/v1/solutions/{sid}")).await.status, StatusCode::NOT_FOUND);
    assert_eq!(app.post(&format!("/api/v1/solutions/{sid}/resume"), json!({})).await.status, StatusCode::NOT_FOUND);
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn export_and_import_round_trip_fpsol_and_cli_json_with_guards() {
    let Some(app) = spawn_app(Mode::Selfhost, |c| c.max_import_bytes = 512 * 1024).await else { return };
    let sid = app.solve_and_wait(river_cfg(30), 15).await;
    let orig_node = app.get(&format!("/api/v1/solutions/{sid}/nodes/0")).await;
    assert_eq!(orig_node.status, StatusCode::OK);

    // Export as `.fpsol` and `.json`.
    let (st_fp, h_fp, fpsol_bytes) = app.get_bytes(&format!("/api/v1/solutions/{sid}/export?format=fpsol")).await;
    assert_eq!(st_fp, StatusCode::OK);
    assert_eq!(h_fp[header::CONTENT_TYPE], "application/octet-stream");
    assert!(h_fp[header::CONTENT_DISPOSITION].to_str().unwrap().contains(".fpsol"));

    let (st_js, h_js, json_bytes) = app.get_bytes(&format!("/api/v1/solutions/{sid}/export?format=json")).await;
    assert_eq!(st_js, StatusCode::OK);
    assert_eq!(h_js[header::CONTENT_TYPE], "application/json");
    assert!(h_js[header::CONTENT_DISPOSITION].to_str().unwrap().contains(".json"));

    // Exported JSON parses cleanly with `solver` CLI's Solution::from_reader.
    let cli_sol = Solution::from_reader(json_bytes.as_slice()).expect("CLI-compatible JSON v1/v2/v3");
    assert_eq!(cli_sol.meta.iterations, 30);

    // Import JSON back -> 201 Created and identical root strategy.
    let imp_json = app
        .post_bytes(
            "/api/v1/solutions/import?title=From%20CLI&tags=cli,imported",
            "application/json",
            json_bytes.clone(),
        )
        .await;
    assert_eq!(imp_json.status, StatusCode::CREATED, "{}", imp_json.body);
    let imp_json_id = imp_json.body["id"].as_str().unwrap();
    assert_eq!(imp_json.body["title"], "From CLI");
    assert_eq!(imp_json.body["tags"], json!(["cli", "imported"]));
    assert_eq!(imp_json.body["has_checkpoint"], false);
    let imp_node = app.get(&format!("/api/v1/solutions/{imp_json_id}/nodes/0")).await;
    assert_eq!(imp_node.body["strategy"], orig_node.body["strategy"]);

    // Import `.fpsol` back -> 201 Created.
    let imp_fp = app.post_bytes("/api/v1/solutions/import", "application/octet-stream", fpsol_bytes.clone()).await;
    assert_eq!(imp_fp.status, StatusCode::CREATED, "{}", imp_fp.body);

    // Corrupted `.fpsol` (flipped checksum byte) -> 422 invalid_config.
    let mut bad_fp = fpsol_bytes;
    *bad_fp.last_mut().unwrap() ^= 0x01;
    let corrupt = app.post_bytes("/api/v1/solutions/import", "application/octet-stream", bad_fp).await;
    assert_eq!(corrupt.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(corrupt.body["error"]["code"], "invalid_config");

    // Structure-guard failure on tampered JSON -> 422 invalid_config.
    let mut bad_json: Value = serde_json::from_slice(&json_bytes).unwrap();
    bad_json["node_count"] = json!(99999);
    let tampered =
        app.post_bytes("/api/v1/solutions/import", "application/json", serde_json::to_vec(&bad_json).unwrap()).await;
    assert_eq!(tampered.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(tampered.body["error"]["code"], "invalid_config");

    // Oversized upload -> 413 payload_too_large in JSON error shape.
    let too_big = app.post_bytes("/api/v1/solutions/import", "application/octet-stream", vec![0u8; 600 * 1024]).await;
    assert_eq!(too_big.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(too_big.body["error"]["code"], "payload_too_large");

    // Invalid export format -> 422.
    assert_eq!(
        app.get(&format!("/api/v1/solutions/{sid}/export?format=xml")).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn checkpoint_pruning_storage_quotas_and_lru_cache_eviction_are_enforced() {
    // 1. Global checkpoint LRU pruning: cap checkpoints at 2 KiB (~2 river checkpoints) so
    //    solving 4 spots prunes the oldest checkpoints; Solve Deeper then returns 409.
    let Some(app) = spawn_app(Mode::Selfhost, |c| {
        c.max_checkpoint_disk_bytes = 2048;
        c.cache_mem_bytes = 40 * 1024;
    })
    .await
    else {
        return;
    };
    let s1 = app.solve_and_wait(river_cfg(20), 10).await;
    let d1 = app.get(&format!("/api/v1/solutions/{s1}")).await;
    let ckpt1 = d1.body["checkpoint_bytes"].as_u64().unwrap();
    assert!(ckpt1 > 0, "first solve keeps its checkpoint within cap");

    // Solve enough spots to exceed the 2 KiB global checkpoint cap so LRU pruning kicks in.
    let mut ids = vec![s1.clone()];
    let need = (2048 / ckpt1.max(1)).clamp(2, 10) + 1;
    for _ in 0..need {
        ids.push(app.solve_and_wait(river_cfg(20), 10).await);
    }

    // Oldest checkpoint was pruned LRU-style while its `.fpsol` stays intact and inspectable.
    let d1_after = app.get(&format!("/api/v1/solutions/{s1}")).await;
    assert_eq!(d1_after.status, StatusCode::OK);
    assert_eq!(
        d1_after.body["has_checkpoint"], false,
        "oldest checkpoint (size {ckpt1} B, {need} extra solves) must be pruned under 2 KiB cap"
    );
    assert!(!app.data.path().join("checkpoints").join(format!("{s1}.fpckpt")).exists());
    let resume_gone = app.post(&format!("/api/v1/solutions/{s1}/resume"), json!({})).await;
    assert_eq!(resume_gone.status, StatusCode::CONFLICT, "{}", resume_gone.body);
    assert_eq!(resume_gone.body["error"]["code"], "checkpoint_unavailable");

    // TTL pruning: backdate the newest solution's checkpoint timestamp and prune.
    let newest = ids.last().unwrap();
    sqlx::query("UPDATE solutions SET checkpoint_accessed_at = now() - interval '2 days' WHERE id = $1::uuid")
        .bind(newest)
        .execute(&app.pool)
        .await
        .unwrap();
    let freed = feltprep_server::store::prune_checkpoints_global(&app.pool, app.data.path(), 3600, 2048).await.unwrap();
    assert!(freed >= ckpt1, "TTL pass must prune expired checkpoint");
    let resume_ttl = app.post(&format!("/api/v1/solutions/{newest}/resume"), json!({})).await;
    assert_eq!(resume_ttl.status, StatusCode::CONFLICT);
    assert_eq!(resume_ttl.body["error"]["code"], "checkpoint_unavailable");

    // Inspect all solutions through the tight 40 KiB LRU cache -> evictions must occur and stay within budget.
    for id in &ids {
        let r = app.get(&format!("/api/v1/solutions/{id}/nodes/0")).await;
        assert_eq!(r.status, StatusCode::OK);
    }
    let cstats = app.state.cache().stats();
    assert!(cstats.used_bytes <= cstats.budget_bytes, "cache stayed within budget: {cstats:?}");
    assert!(cstats.evictions >= 1, "tight LRU cache evicted cold solutions: {cstats:?}");
    app.cleanup().await;

    // 2. Per-user storage quota enforcement (`507 storage_quota_exceeded`).
    let Some(app) = spawn_app(Mode::Selfhost, |c| c.user_storage_bytes = 3 * 1024).await else { return };
    let first = app.solve_and_wait(river_cfg(20), 10).await;
    let (_, _, fpsol_bytes) = app.get_bytes(&format!("/api/v1/solutions/{first}/export?format=fpsol")).await;
    // Keep importing until the 3 KiB quota is exceeded.
    let mut hit_quota = false;
    for _ in 0..10 {
        let r = app.post_bytes("/api/v1/solutions/import", "application/octet-stream", fpsol_bytes.clone()).await;
        if r.status == StatusCode::INSUFFICIENT_STORAGE {
            assert_eq!(r.body["error"]["code"], "storage_quota_exceeded");
            assert_eq!(r.body["error"]["quota_bytes"], 3 * 1024);
            hit_quota = true;
            break;
        }
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    }
    assert!(hit_quota, "expected storage_quota_exceeded once 3 KiB cap was reached");
    app.cleanup().await;
}

fn cookie_pair_from_set_cookie(headers: &HeaderMap, name: &str) -> Option<(String, String)> {
    for val in headers.get_all(header::SET_COOKIE) {
        let Ok(s) = val.to_str() else { continue };
        let first = s.split(';').next()?.trim();
        let (k, v) = first.split_once('=')?;
        if k == name {
            return Some((v.to_string(), s.to_string()));
        }
    }
    None
}

impl TestApp {
    async fn get_cookie(&self, path: &str, cookie: &str) -> Reply {
        self.send(Request::get(path).header(header::COOKIE, cookie).body(Body::empty()).unwrap()).await
    }

    async fn post_cookie(&self, path: &str, cookie: &str, body: Value) -> Reply {
        self.send(
            Request::post(path)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::HOST, "127.0.0.1:4326")
                .header(header::COOKIE, cookie)
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
    }

    async fn patch_cookie(&self, path: &str, cookie: &str, body: Value) -> Reply {
        self.send(
            Request::patch(path)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::HOST, "127.0.0.1:4326")
                .header(header::COOKIE, cookie)
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
    }

    async fn delete_cookie(&self, path: &str, cookie: &str) -> Reply {
        self.send(
            Request::delete(path)
                .header(header::HOST, "127.0.0.1:4326")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
    }

    async fn post_bytes_cookie(&self, path: &str, cookie: &str, content_type: &str, bytes: Vec<u8>) -> Reply {
        self.send(
            Request::post(path)
                .header(header::CONTENT_TYPE, content_type)
                .header(header::HOST, "127.0.0.1:4326")
                .header(header::COOKIE, cookie)
                .body(Body::from(bytes))
                .unwrap(),
        )
        .await
    }

    async fn sse_cookie(&self, path: &str, cookie: &str) -> Vec<(String, Value)> {
        let resp = self
            .router
            .clone()
            .oneshot(Request::get(path).header(header::COOKIE, cookie).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let mut body = resp.into_body();
        let mut buf = String::new();
        let mut out = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        loop {
            let frame = tokio::time::timeout_at(deadline, body.frame()).await.expect("SSE timed out");
            let Some(frame) = frame else { break };
            let frame = frame.unwrap();
            let Some(data) = frame.data_ref() else { continue };
            buf.push_str(std::str::from_utf8(data).unwrap());
            while let Some(end) = buf.find("\n\n") {
                let chunk: String = buf.drain(..end + 2).collect();
                let mut name = String::new();
                let mut payload = String::new();
                for line in chunk.lines() {
                    if let Some(v) = line.strip_prefix("event:") {
                        name = v.trim().to_string();
                    } else if let Some(v) = line.strip_prefix("data:") {
                        payload.push_str(v.trim());
                    }
                }
                if name.is_empty() {
                    continue;
                }
                let value: Value = serde_json::from_str(&payload).unwrap();
                let terminal = matches!(name.as_str(), "completed" | "cancelled" | "failed");
                out.push((name, value));
                if terminal {
                    return out;
                }
            }
        }
        out
    }
}

struct MockGoogleOidc {
    addr: SocketAddr,
    expected_challenge: std::sync::Arc<std::sync::Mutex<String>>,
    next_claims: std::sync::Arc<std::sync::Mutex<Value>>,
    task: tokio::task::JoinHandle<()>,
}

impl MockGoogleOidc {
    async fn spawn() -> Self {
        use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
        use base64::Engine;
        use sha2::{Digest, Sha256};
        use std::sync::{Arc, Mutex};

        // Ephemeral test-only P-256 PKCS#8 DER keypair + matching public JWK (x, y).
        const TEST_EC_PKCS8_B64: &str = concat!(
            "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgn2b958FsME+xNp+k",
            "eiCHbX1DagV/G6LV1JqCO+vo3IyhRANCAASY6cd+tIsa+7OS91DWnAnt9YQETcF9",
            "C7cTsPYI1yuPsQmTE7wuyWClgW3AOIhwAU1cP4rnK4rpd1doeCCmeyhH"
        );
        const TEST_JWK_X: &str = "mOnHfrSLGvuzkvdQ1pwJ7fWEBE3BfQu3E7D2CNcrj7E";
        const TEST_JWK_Y: &str = "CZMTvC7JYKWBbcA4iHABTVw_iucriul3V2h4IKZ7KEc";

        #[derive(Clone)]
        struct State {
            expected_challenge: Arc<Mutex<String>>,
            next_claims: Arc<Mutex<Value>>,
            encoding_key: Arc<jsonwebtoken::EncodingKey>,
        }

        let der = STANDARD.decode(TEST_EC_PKCS8_B64).unwrap();
        let st = State {
            expected_challenge: Arc::new(Mutex::new(String::new())),
            next_claims: Arc::new(Mutex::new(json!({}))),
            encoding_key: Arc::new(jsonwebtoken::EncodingKey::from_ec_der(&der)),
        };

        let mock_router = {
            let s1 = st.clone();
            let s2 = st.clone();
            Router::new()
                .route(
                    "/jwks",
                    axum::routing::get(move || async move {
                        axum::Json(json!({
                            "keys": [{
                                "kty": "EC",
                                "crv": "P-256",
                                "use": "sig",
                                "alg": "ES256",
                                "kid": "test-es256-1",
                                "x": TEST_JWK_X,
                                "y": TEST_JWK_Y,
                            }]
                        }))
                    }),
                )
                .route(
                    "/token",
                    axum::routing::post(
                        move |axum::Form(params): axum::Form<std::collections::HashMap<String, String>>| {
                            let s = s1.clone();
                            async move {
                                assert_eq!(params.get("grant_type").map(String::as_str), Some("authorization_code"));
                                assert_eq!(params.get("client_id").map(String::as_str), Some("test-google-client"));
                                assert_eq!(params.get("client_secret").map(String::as_str), Some("test-google-secret"));
                                let verifier = params.get("code_verifier").expect("PKCE code_verifier");
                                let digest: [u8; 32] = Sha256::digest(verifier.as_bytes()).into();
                                let got_challenge = URL_SAFE_NO_PAD.encode(digest);
                                let want = s.expected_challenge.lock().unwrap().clone();
                                assert_eq!(got_challenge, want, "PKCE S256 verifier must match code_challenge");

                                let claims = s.next_claims.lock().unwrap().clone();
                                let mut hdr = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::ES256);
                                hdr.kid = Some("test-es256-1".to_string());
                                let id_token = jsonwebtoken::encode(&hdr, &claims, &s.encoding_key).unwrap();
                                axum::Json(
                                    json!({ "id_token": id_token, "access_token": "mock-at", "token_type": "Bearer" }),
                                )
                            }
                        },
                    ),
                )
                .with_state(s2)
        };

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, mock_router).await;
        });
        Self { addr, expected_challenge: st.expected_challenge, next_claims: st.next_claims, task }
    }

    fn oauth_config(&self) -> feltprep_server::config::GoogleOAuthConfig {
        feltprep_server::config::GoogleOAuthConfig {
            client_id: "test-google-client".into(),
            client_secret: "test-google-secret".into(),
            auth_url: format!("http://{}/auth", self.addr),
            token_url: format!("http://{}/token", self.addr),
            jwks_url: format!("http://{}/jwks", self.addr),
            issuers: vec!["https://accounts.google.com".into()],
        }
    }

    async fn sign_in(&self, app: &TestApp, sub: &str, email: &str, name: &str, next: &str) -> (String, String, Reply) {
        let start = app.get(&format!("/api/v1/auth/google/start?next={next}")).await;
        assert_eq!(start.status, StatusCode::FOUND, "{}", start.body);
        let loc = url::Url::parse(start.headers[header::LOCATION].to_str().unwrap()).unwrap();
        let qp: std::collections::HashMap<String, String> = loc.query_pairs().into_owned().collect();
        assert_eq!(qp.get("code_challenge_method").map(String::as_str), Some("S256"));
        let oauth_state = qp["state"].clone();
        let nonce = qp["nonce"].clone();
        *self.expected_challenge.lock().unwrap() = qp["code_challenge"].clone();
        let (oauth_cookie_val, _) = cookie_pair_from_set_cookie(&start.headers, "fp_oauth").expect("fp_oauth cookie");
        let oauth_cookie = format!("fp_oauth={oauth_cookie_val}");

        *self.next_claims.lock().unwrap() = json!({
            "iss": "https://accounts.google.com",
            "aud": "test-google-client",
            "exp": chrono::Utc::now().timestamp() + 300,
            "sub": sub,
            "email": email,
            "email_verified": true,
            "name": name,
            "nonce": nonce,
        });
        let cb = app
            .get_cookie(&format!("/api/v1/auth/google/callback?code=code-{sub}&state={oauth_state}"), &oauth_cookie)
            .await;
        assert_eq!(cb.status, StatusCode::FOUND, "{}", cb.body);
        let (tok, full_cookie) = cookie_pair_from_set_cookie(&cb.headers, "fp_session").expect("fp_session issued");
        (format!("fp_session={tok}"), full_cookie, cb)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hosted_google_oauth_super_admin_entitlements_and_cross_user_isolation() {
    let mock = MockGoogleOidc::spawn().await;
    let Some(app) = spawn_app(Mode::Hosted, |c| {
        c.public_url = "https://feltprep.com".into();
        c.cookie_secure = true;
        c.owner_emails = vec!["stephenvsawyer@gmail.com".into()];
        // Tiny per-user quota (1 KiB) to prove super admin bypasses per-user storage cap.
        c.user_storage_bytes = 1024;
        c.google = Some(mock.oauth_config());
    })
    .await
    else {
        mock.task.abort();
        return;
    };

    // Config advertises ONLY google in hosted mode (never email).
    let cfg = app.get("/api/v1/config").await;
    assert_eq!(cfg.body["auth"]["required_for_solve"], true);
    assert_eq!(cfg.body["auth"]["providers"], json!(["google"]));

    // Email auth endpoints do not exist and email_login_tokens table is dropped by migration 0004.
    assert_eq!(
        app.post("/api/v1/auth/email/start", json!({ "email": "a@example.com" })).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.post("/api/v1/auth/email/verify", json!({ "email": "a@example.com", "code": "123456" })).await.status,
        StatusCode::NOT_FOUND
    );
    let table_exists: (Option<String>,) =
        sqlx::query_as("SELECT to_regclass('email_login_tokens')::text").fetch_one(&app.pool).await.unwrap();
    assert!(table_exists.0.is_none(), "0004 migration must drop email_login_tokens");

    // Signed-out /auth/me reports unauthenticated, not owner, cannot solve; /admin/overview returns 401.
    let anon_me = app.get("/api/v1/auth/me").await;
    assert_eq!(anon_me.status, StatusCode::OK);
    assert_eq!(anon_me.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(anon_me.body["authenticated"], false);
    assert_eq!(anon_me.body["is_owner"], false);
    assert_eq!(anon_me.body["can_solve"], false);
    assert_eq!(app.get("/api/v1/admin/overview").await.status, StatusCode::UNAUTHORIZED);

    // 1. Free Google user signs in via OIDC + PKCE + JWKS.
    let (free_cookie, full_cookie, free_cb) =
        mock.sign_in(&app, "google-sub-free", "Free@Example.com", "Free Player", "/setup").await;
    assert_eq!(free_cb.headers[header::LOCATION], "/setup");
    assert!(full_cookie.contains("HttpOnly"));
    assert!(full_cookie.contains("SameSite=Lax"));
    assert!(full_cookie.contains("Secure"));
    let (_, cleared_oauth) = cookie_pair_from_set_cookie(&free_cb.headers, "fp_oauth").expect("fp_oauth cleared");
    assert!(cleared_oauth.contains("Max-Age=0"));

    // Raw session token must not be stored in PostgreSQL (32-byte SHA-256 digest only).
    let raw_tok = free_cookie.strip_prefix("fp_session=").unwrap();
    let sess_hash: (Vec<u8>,) = sqlx::query_as("SELECT token_hash FROM sessions").fetch_one(&app.pool).await.unwrap();
    assert_eq!(sess_hash.0.len(), 32);
    assert_ne!(sess_hash.0.as_slice(), raw_tok.as_bytes());

    let free_me = app.get_cookie("/api/v1/auth/me", &free_cookie).await;
    assert_eq!(free_me.status, StatusCode::OK);
    assert_eq!(free_me.body["authenticated"], true);
    assert_eq!(free_me.body["is_owner"], false);
    assert_eq!(free_me.body["can_solve"], false);
    assert_eq!(free_me.body["user"]["email"], "free@example.com");
    assert_eq!(free_me.body["user"]["role"], "member");
    assert_eq!(free_me.body["subscription"]["status"], "none");
    assert_eq!(free_me.body["storage"]["unlimited"], false);
    let free_uid = free_me.body["user"]["id"].as_str().unwrap().to_string();

    // 2. Signed-in free user receives 402 on compute/private-write endpoints and 403 on admin routes.
    let fake_id = Uuid::new_v4();
    for (label, r) in [
        ("preflight", app.post_cookie("/api/v1/preflight", &free_cookie, json!({ "config": river_cfg(10) })).await),
        ("solves", app.post_cookie("/api/v1/solves", &free_cookie, json!({ "config": river_cfg(10) })).await),
        ("list solves", app.get_cookie("/api/v1/solves", &free_cookie).await),
        ("resume", app.post_cookie(&format!("/api/v1/solutions/{fake_id}/resume"), &free_cookie, json!({})).await),
        (
            "import",
            app.post_bytes_cookie("/api/v1/solutions/import", &free_cookie, "application/json", b"{}".to_vec()).await,
        ),
        (
            "patch",
            app.patch_cookie(&format!("/api/v1/solutions/{fake_id}"), &free_cookie, json!({ "title": "x" })).await,
        ),
        ("delete", app.delete_cookie(&format!("/api/v1/solutions/{fake_id}"), &free_cookie).await),
    ] {
        assert_eq!(r.status, StatusCode::PAYMENT_REQUIRED, "{label}: {}", r.body);
        assert_eq!(r.body["error"]["code"], "subscription_required", "{label}: {}", r.body);
    }
    let free_admin = app.get_cookie("/api/v1/admin/overview", &free_cookie).await;
    assert_eq!(free_admin.status, StatusCode::FORBIDDEN);
    assert_eq!(free_admin.body["error"]["code"], "forbidden");
    let free_grant = app
        .patch_cookie(
            &format!("/api/v1/admin/users/{free_uid}/access"),
            &free_cookie,
            json!({ "subscription_status": "active" }),
        )
        .await;
    assert_eq!(free_grant.status, StatusCode::FORBIDDEN);

    // 3. Super admin (stephenvsawyer@gmail.com) signs in via Google OAuth: full access + unlimited quota + admin routes.
    let (owner_cookie, _, owner_cb) =
        mock.sign_in(&app, "google-sub-owner", "StephenVSawyer@gmail.com", "Stephen Sawyer", "/library").await;
    assert_eq!(owner_cb.headers[header::LOCATION], "/library");

    let owner_me = app.get_cookie("/api/v1/auth/me", &owner_cookie).await;
    assert_eq!(owner_me.status, StatusCode::OK);
    assert_eq!(owner_me.body["authenticated"], true);
    assert_eq!(owner_me.body["is_owner"], true);
    assert_eq!(owner_me.body["can_solve"], true);
    assert_eq!(owner_me.body["user"]["email"], "stephenvsawyer@gmail.com");
    assert_eq!(owner_me.body["user"]["role"], "owner");
    assert_eq!(owner_me.body["subscription"]["status"], "none");
    assert_eq!(owner_me.body["storage"]["unlimited"], true);

    // Super admin solves & saves even though member quota is 1 KiB (bypassed for super admin!).
    let owner_solve =
        app.post_cookie("/api/v1/solves", &owner_cookie, json!({ "config": river_cfg(20), "report_every": 10 })).await;
    assert_eq!(owner_solve.status, StatusCode::ACCEPTED, "{}", owner_solve.body);
    let owner_job_id = owner_solve.body["id"].as_str().unwrap().to_string();
    let owner_events = app.sse_cookie(&format!("/api/v1/solves/{owner_job_id}/events"), &owner_cookie).await;
    let owner_sol_id = owner_events.last().unwrap().1["result"]["solution_id"].as_str().unwrap().to_string();
    assert!(!owner_sol_id.is_empty());

    // Super admin reads /api/v1/admin/overview and grants complimentary active access to the free user.
    let overview = app.get_cookie("/api/v1/admin/overview", &owner_cookie).await;
    assert_eq!(overview.status, StatusCode::OK, "{}", overview.body);
    assert_eq!(overview.body["total_users"], 2);
    assert_eq!(overview.body["owner_users"], 1);
    assert_eq!(overview.body["active_subscriptions"], 0);
    assert_eq!(overview.body["private_solutions"], 1);

    let grant = app
        .patch_cookie(
            &format!("/api/v1/admin/users/{free_uid}/access"),
            &owner_cookie,
            json!({ "subscription_status": "active" }),
        )
        .await;
    assert_eq!(grant.status, StatusCode::OK, "{}", grant.body);
    assert_eq!(grant.body["subscription_status"], "active");
    assert_eq!(grant.body["can_solve"], true);

    // Free user now has active access, can preflight, and cannot see super admin's private solution/job (404).
    let me_sub = app.get_cookie("/api/v1/auth/me", &free_cookie).await;
    assert_eq!(me_sub.body["can_solve"], true);
    assert_eq!(me_sub.body["subscription"]["status"], "active");
    let pre = app.post_cookie("/api/v1/preflight", &free_cookie, json!({ "config": river_cfg(20) })).await;
    assert_eq!(pre.status, StatusCode::OK, "{}", pre.body);

    // 4. Cross-user isolation: another user CANNOT see or mutate owner's private solutions or jobs (all 404).
    for path in [
        format!("/api/v1/solutions/{owner_sol_id}"),
        format!("/api/v1/solutions/{owner_sol_id}/nodes/0"),
        format!("/api/v1/solutions/{owner_sol_id}/nodes/0/analysis"),
        format!("/api/v1/solutions/{owner_sol_id}/export"),
        format!("/api/v1/solves/{owner_job_id}"),
        format!("/api/v1/solves/{owner_job_id}/events"),
    ] {
        let r = app.get_cookie(&path, &free_cookie).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "cross-user GET {path} must return 404, got {}", r.status);
    }
    assert_eq!(
        app.patch_cookie(&format!("/api/v1/solutions/{owner_sol_id}"), &free_cookie, json!({ "title": "steal" }))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.delete_cookie(&format!("/api/v1/solutions/{owner_sol_id}"), &free_cookie).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.post_cookie(&format!("/api/v1/solutions/{owner_sol_id}/resume"), &free_cookie, json!({})).await.status,
        StatusCode::NOT_FOUND
    );
    let free_list = app.get_cookie("/api/v1/solutions", &free_cookie).await;
    assert_eq!(free_list.body["total"], 0, "other users must not see private solutions");

    // 5. Logout revokes the session and rejects subsequent reuse.
    let out = app.post_cookie("/api/v1/auth/logout", &free_cookie, json!({})).await;
    assert_eq!(out.status, StatusCode::OK);
    let (_, cleared) = cookie_pair_from_set_cookie(&out.headers, "fp_session").unwrap();
    assert!(cleared.contains("Max-Age=0"));
    let after_me = app.get_cookie("/api/v1/auth/me", &free_cookie).await;
    assert_eq!(after_me.body["authenticated"], false);
    assert_eq!(
        app.post_cookie("/api/v1/preflight", &free_cookie, json!({ "config": river_cfg(10) })).await.status,
        StatusCode::UNAUTHORIZED
    );

    mock.task.abort();
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn google_oidc_rejects_bad_state_nonce_and_unverified_email() {
    let mock = MockGoogleOidc::spawn().await;
    let Some(app) = spawn_app(Mode::Hosted, |c| {
        c.google = Some(mock.oauth_config());
    })
    .await
    else {
        mock.task.abort();
        return;
    };

    // Start OAuth flow: check 302 redirect params + signed fp_oauth cookie.
    let start = app.get("/api/v1/auth/google/start?next=/library").await;
    assert_eq!(start.status, StatusCode::FOUND, "{}", start.body);
    let loc = url::Url::parse(start.headers[header::LOCATION].to_str().unwrap()).unwrap();
    let qp: std::collections::HashMap<String, String> = loc.query_pairs().into_owned().collect();
    assert_eq!(qp.get("code_challenge_method").map(String::as_str), Some("S256"));
    let oauth_state = qp["state"].clone();
    let nonce = qp["nonce"].clone();
    *mock.expected_challenge.lock().unwrap() = qp["code_challenge"].clone();
    let (oauth_cookie_val, _) = cookie_pair_from_set_cookie(&start.headers, "fp_oauth").expect("fp_oauth cookie");
    let oauth_cookie = format!("fp_oauth={oauth_cookie_val}");

    // 1. State mismatch -> 400 oauth_state_mismatch.
    let bad_state = app.get_cookie("/api/v1/auth/google/callback?code=c1&state=wrong-state", &oauth_cookie).await;
    assert_eq!(bad_state.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_state.body["error"]["code"], "oauth_state_mismatch");

    // 2. Wrong nonce in id_token -> 401 invalid_id_token.
    *mock.next_claims.lock().unwrap() = json!({
        "iss": "https://accounts.google.com",
        "aud": "test-google-client",
        "exp": chrono::Utc::now().timestamp() + 300,
        "sub": "google-sub-123",
        "email": "Alice@Example.com",
        "email_verified": true,
        "name": "Alice Poker",
        "nonce": "wrong-nonce",
    });
    let bad_nonce =
        app.get_cookie(&format!("/api/v1/auth/google/callback?code=c1&state={oauth_state}"), &oauth_cookie).await;
    assert_eq!(bad_nonce.status, StatusCode::UNAUTHORIZED);
    assert_eq!(bad_nonce.body["error"]["code"], "invalid_id_token");

    // 3. Unverified Google email -> 403 email_not_verified.
    *mock.next_claims.lock().unwrap() = json!({
        "iss": "https://accounts.google.com",
        "aud": "test-google-client",
        "exp": chrono::Utc::now().timestamp() + 300,
        "sub": "google-sub-123",
        "email": "Alice@Example.com",
        "email_verified": false,
        "name": "Alice Poker",
        "nonce": nonce,
    });
    let unverified =
        app.get_cookie(&format!("/api/v1/auth/google/callback?code=c1&state={oauth_state}"), &oauth_cookie).await;
    assert_eq!(unverified.status, StatusCode::FORBIDDEN);
    assert_eq!(unverified.body["error"]["code"], "email_not_verified");

    // 4. Valid callback creates user and links Google identity cleanly, surviving repeat sign-ins.
    *mock.next_claims.lock().unwrap() = json!({
        "iss": "https://accounts.google.com",
        "aud": "test-google-client",
        "exp": chrono::Utc::now().timestamp() + 300,
        "sub": "google-sub-123",
        "email": "Alice@Example.com",
        "email_verified": true,
        "name": "Alice Poker",
        "nonce": nonce,
    });
    let ok = app.get_cookie(&format!("/api/v1/auth/google/callback?code=c1&state={oauth_state}"), &oauth_cookie).await;
    assert_eq!(ok.status, StatusCode::FOUND, "{}", ok.body);
    assert_eq!(ok.headers[header::LOCATION], "/library");
    let (sess_tok, _) = cookie_pair_from_set_cookie(&ok.headers, "fp_session").expect("fp_session issued");
    let me = app.get_cookie("/api/v1/auth/me", &format!("fp_session={sess_tok}")).await;
    assert_eq!(me.body["user"]["email"], "alice@example.com");
    assert_eq!(me.body["user"]["display_name"], "Alice Poker");
    let uid = me.body["user"]["id"].as_str().unwrap().to_string();

    // Repeat Google sign-in returns the exact same user ID (idempotent oauth_identities lookup).
    let (sess2, _, _) = mock.sign_in(&app, "google-sub-123", "Alice@Example.com", "Alice Poker", "/").await;
    let me2 = app.get_cookie("/api/v1/auth/me", &sess2).await;
    assert_eq!(me2.body["user"]["id"], uid);

    let linked: (i64,) =
        sqlx::query_as("SELECT count(*) FROM oauth_identities WHERE provider = 'google' AND user_id = $1::uuid")
            .bind(&uid)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(linked.0, 1);

    mock.task.abort();
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn selfhost_mode_bypasses_auth_and_subscription_wall() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    let me = app.get("/api/v1/auth/me").await;
    assert_eq!(me.status, StatusCode::OK);
    assert_eq!(me.body["mode"], "selfhost");
    assert_eq!(me.body["can_solve"], true);
    assert!(me.body["storage"]["quota_bytes"].as_u64().unwrap() > 0);
    let google_start = app.get("/api/v1/auth/google/start").await;
    assert_eq!(google_start.status, StatusCode::BAD_REQUEST);
    assert_eq!(google_start.body["error"]["code"], "auth_disabled");
    assert_eq!(app.post("/api/v1/preflight", json!({ "config": river_cfg(10) })).await.status, StatusCode::OK);
    app.cleanup().await;
}

struct MockStripe {
    base_url: String,
    customer_creates: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    checkout_prices: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    portal_customers: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl MockStripe {
    async fn spawn() -> MockStripe {
        use axum::routing::post as route_post;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex};

        let customer_creates = Arc::new(AtomicUsize::new(0));
        let checkout_prices = Arc::new(Mutex::new(Vec::<String>::new()));
        let portal_customers = Arc::new(Mutex::new(Vec::<String>::new()));

        let cc = customer_creates.clone();
        let cp = checkout_prices.clone();
        let pc = portal_customers.clone();

        let app = Router::new()
            .route(
                "/v1/customers",
                route_post(move |_body: String| {
                    let cc = cc.clone();
                    async move {
                        let n = cc.fetch_add(1, Ordering::SeqCst) + 1;
                        axum::Json(json!({ "id": format!("cus_test_{n}") }))
                    }
                }),
            )
            .route(
                "/v1/checkout/sessions",
                route_post(move |body: String| {
                    let cp = cp.clone();
                    async move {
                        let params: std::collections::HashMap<String, String> =
                            url::form_urlencoded::parse(body.as_bytes()).into_owned().collect();
                        if let Some(price) = params.get("line_items[0][price]") {
                            cp.lock().unwrap().push(price.clone());
                        }
                        let idx = cp.lock().unwrap().len();
                        axum::Json(json!({
                            "id": format!("cs_test_{idx}"),
                            "url": format!("https://checkout.stripe.test/session/{idx}")
                        }))
                    }
                }),
            )
            .route(
                "/v1/billing_portal/sessions",
                route_post(move |body: String| {
                    let pc = pc.clone();
                    async move {
                        let params: std::collections::HashMap<String, String> =
                            url::form_urlencoded::parse(body.as_bytes()).into_owned().collect();
                        let cust = params.get("customer").cloned().unwrap_or_default();
                        pc.lock().unwrap().push(cust.clone());
                        axum::Json(json!({
                            "url": format!("https://billing.stripe.test/portal/{cust}")
                        }))
                    }
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        MockStripe { base_url: format!("http://{addr}"), customer_creates, checkout_prices, portal_customers, task }
    }

    fn stripe_config(&self, webhook_secret: &str) -> feltprep_server::config::StripeConfig {
        feltprep_server::config::StripeConfig {
            secret_key: "sk_test_mock_secret".into(),
            webhook_secret: webhook_secret.into(),
            price_id_monthly: Some("price_monthly_test".into()),
            price_id_annual: Some("price_annual_test".into()),
            api_base: self.base_url.clone(),
            webhook_tolerance_secs: 300,
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stripe_checkout_portal_and_webhooks_grant_and_revoke_access_idempotently() {
    use feltprep_server::routes::billing::sign_stripe_payload;
    use std::sync::atomic::Ordering;

    let webhook_secret = "whsec_test_feltprep_signing_secret";
    let oidc = MockGoogleOidc::spawn().await;
    let stripe = MockStripe::spawn().await;
    let Some(app) = spawn_app(Mode::Hosted, |c| {
        c.public_url = "https://feltprep.com".into();
        c.owner_emails = vec!["stephenvsawyer@gmail.com".into()];
        c.google = Some(oidc.oauth_config());
        c.stripe = Some(stripe.stripe_config(webhook_secret));
    })
    .await
    else {
        oidc.task.abort();
        stripe.task.abort();
        return;
    };

    // 1. /api/v1/config advertises hosted Stripe billing plans.
    let cfg = app.get("/api/v1/config").await;
    assert_eq!(cfg.status, StatusCode::OK);
    assert_eq!(cfg.body["billing"]["enabled"], true);
    assert_eq!(cfg.body["billing"]["plans"]["monthly"], true);
    assert_eq!(cfg.body["billing"]["plans"]["annual"], true);

    // 2. Unauthenticated checkout/portal -> 401.
    assert_eq!(
        app.post("/api/v1/billing/checkout", json!({ "interval": "monthly" })).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(app.post("/api/v1/billing/portal", json!({})).await.status, StatusCode::UNAUTHORIZED);

    // 3. Super admin does not need a subscription (400 already_entitled).
    let (owner_cookie, _, _) =
        oidc.sign_in(&app, "google-owner", "stephenvsawyer@gmail.com", "Stephen Sawyer", "/").await;
    let owner_checkout =
        app.post_cookie("/api/v1/billing/checkout", &owner_cookie, json!({ "interval": "monthly" })).await;
    assert_eq!(owner_checkout.status, StatusCode::BAD_REQUEST);
    assert_eq!(owner_checkout.body["error"]["code"], "already_entitled");

    // 4. Sign in as a free member: blocked on solve (402), no portal yet (400).
    let (member_cookie, _, _) = oidc.sign_in(&app, "google-sub-billing", "pro@example.com", "Pro Player", "/").await;
    let me0 = app.get_cookie("/api/v1/auth/me", &member_cookie).await;
    assert_eq!(me0.body["can_solve"], false);
    assert_eq!(me0.body["subscription"]["status"], "none");
    assert_eq!(me0.body["subscription"]["has_billing_portal"], false);
    let user_id = me0.body["user"]["id"].as_str().unwrap().to_string();

    assert_eq!(
        app.post_cookie("/api/v1/preflight", &member_cookie, json!({ "config": river_cfg(10) })).await.status,
        StatusCode::PAYMENT_REQUIRED
    );
    let portal_missing = app.post_cookie("/api/v1/billing/portal", &member_cookie, json!({})).await;
    assert_eq!(portal_missing.status, StatusCode::BAD_REQUEST);
    assert_eq!(portal_missing.body["error"]["code"], "no_billing_account");

    // 5. Checkout creates a Stripe customer once and reuses it on repeat attempts.
    let c1 = app.post_cookie("/api/v1/billing/checkout", &member_cookie, json!({ "interval": "monthly" })).await;
    assert_eq!(c1.status, StatusCode::OK, "{}", c1.body);
    assert_eq!(c1.body["session_id"], "cs_test_1");
    assert_eq!(c1.body["url"], "https://checkout.stripe.test/session/1");
    assert_eq!(stripe.customer_creates.load(Ordering::SeqCst), 1);

    let c2 = app.post_cookie("/api/v1/billing/checkout", &member_cookie, json!({ "interval": "annual" })).await;
    assert_eq!(c2.status, StatusCode::OK, "{}", c2.body);
    assert_eq!(stripe.customer_creates.load(Ordering::SeqCst), 1, "must reuse existing stripe_customer_id");
    assert_eq!(*stripe.checkout_prices.lock().unwrap(), vec!["price_monthly_test", "price_annual_test"]);

    // Helper for raw Stripe webhook posts (includes foreign Origin to verify Origin exemption).
    let send_webhook = |raw: Vec<u8>, sig: Option<String>| {
        let mut builder = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/billing/webhook")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ORIGIN, "https://stripe.com");
        if let Some(s) = sig {
            builder = builder.header("stripe-signature", s);
        }
        app.send(builder.body(Body::from(raw)).unwrap())
    };

    // 6. Webhook rejects missing, invalid, and expired signatures.
    let now = chrono::Utc::now().timestamp();
    let sample_bytes = serde_json::to_vec(&json!({
        "id": "evt_bad_1",
        "type": "checkout.session.completed",
        "data": { "object": {} }
    }))
    .unwrap();
    assert_eq!(send_webhook(sample_bytes.clone(), None).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        send_webhook(sample_bytes.clone(), Some(sign_stripe_payload("whsec_wrong", now, &sample_bytes))).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send_webhook(sample_bytes.clone(), Some(sign_stripe_payload(webhook_secret, now - 600, &sample_bytes)))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );

    // 7. Signed checkout.session.completed grants immediate solve access; replay is idempotent.
    let checkout_evt = serde_json::to_vec(&json!({
        "id": "evt_checkout_1",
        "type": "checkout.session.completed",
        "data": {
            "object": {
                "id": "cs_test_1",
                "mode": "subscription",
                "customer": "cus_test_1",
                "subscription": "sub_test_1",
                "client_reference_id": user_id,
                "payment_status": "paid"
            }
        }
    }))
    .unwrap();
    let sig = sign_stripe_payload(webhook_secret, now, &checkout_evt);
    let wh1 = send_webhook(checkout_evt.clone(), Some(sig.clone())).await;
    assert_eq!(wh1.status, StatusCode::OK, "{}", wh1.body);
    assert_eq!(wh1.body["received"], true);
    assert_eq!(wh1.body["duplicate"], false);

    // Exact replay is deduplicated cleanly.
    let wh1_dup = send_webhook(checkout_evt, Some(sig)).await;
    assert_eq!(wh1_dup.status, StatusCode::OK);
    assert_eq!(wh1_dup.body["duplicate"], true);

    let me_active = app.get_cookie("/api/v1/auth/me", &member_cookie).await;
    assert_eq!(me_active.body["can_solve"], true);
    assert_eq!(me_active.body["subscription"]["status"], "active");
    assert_eq!(me_active.body["subscription"]["has_billing_portal"], true);
    assert_eq!(
        app.post_cookie("/api/v1/preflight", &member_cookie, json!({ "config": river_cfg(10) })).await.status,
        StatusCode::OK
    );

    // Active subscriber attempting checkout gets 409 already_subscribed, and portal returns 200 URL.
    let dup_checkout =
        app.post_cookie("/api/v1/billing/checkout", &member_cookie, json!({ "interval": "monthly" })).await;
    assert_eq!(dup_checkout.status, StatusCode::CONFLICT);
    assert_eq!(dup_checkout.body["error"]["code"], "already_subscribed");

    let portal_ok = app.post_cookie("/api/v1/billing/portal", &member_cookie, json!({})).await;
    assert_eq!(portal_ok.status, StatusCode::OK, "{}", portal_ok.body);
    assert_eq!(portal_ok.body["url"], "https://billing.stripe.test/portal/cus_test_1");
    assert_eq!(*stripe.portal_customers.lock().unwrap(), vec!["cus_test_1"]);

    // 8. customer.subscription.updated persists plan, period end, and cancel_at_period_end.
    let period_end = now + 86_400 * 30;
    let sub_upd = serde_json::to_vec(&json!({
        "id": "evt_sub_upd_1",
        "type": "customer.subscription.updated",
        "data": {
            "object": {
                "id": "sub_test_1",
                "customer": "cus_test_1",
                "status": "active",
                "current_period_end": period_end,
                "cancel_at_period_end": true,
                "items": { "data": [{ "price": { "id": "price_annual_test" } }] }
            }
        }
    }))
    .unwrap();
    let wh_upd = send_webhook(sub_upd.clone(), Some(sign_stripe_payload(webhook_secret, now, &sub_upd))).await;
    assert_eq!(wh_upd.status, StatusCode::OK);

    let me_upd = app.get_cookie("/api/v1/auth/me", &member_cookie).await;
    assert_eq!(me_upd.body["subscription"]["status"], "active");
    assert_eq!(me_upd.body["subscription"]["plan"], "annual");
    assert_eq!(me_upd.body["subscription"]["cancel_at_period_end"], true);
    assert!(me_upd.body["subscription"]["current_period_end"].as_str().is_some());

    // 8b. Customer Portal cancellation on current API versions (flexible billing mode) sets
    // `cancel_at` and leaves `cancel_at_period_end` false; it must still read as pending.
    let portal_cancel = serde_json::to_vec(&json!({
        "id": "evt_sub_upd_2",
        "type": "customer.subscription.updated",
        "data": {
            "object": {
                "id": "sub_test_1",
                "customer": "cus_test_1",
                "status": "active",
                "cancel_at": period_end,
                "cancel_at_period_end": false,
                "items": { "data": [{ "current_period_end": period_end, "price": { "id": "price_annual_test" } }] }
            }
        }
    }))
    .unwrap();
    let wh_pc =
        send_webhook(portal_cancel.clone(), Some(sign_stripe_payload(webhook_secret, now, &portal_cancel))).await;
    assert_eq!(wh_pc.status, StatusCode::OK);
    let me_pc = app.get_cookie("/api/v1/auth/me", &member_cookie).await;
    assert_eq!(me_pc.body["subscription"]["status"], "active");
    assert_eq!(me_pc.body["subscription"]["cancel_at_period_end"], true);
    assert_eq!(me_pc.body["can_solve"], true);

    // 9. invoice.payment_failed immediately marks past_due and revokes solve access (402).
    let inv_fail = serde_json::to_vec(&json!({
        "id": "evt_inv_fail_1",
        "type": "invoice.payment_failed",
        "data": {
            "object": {
                "id": "in_test_1",
                "customer": "cus_test_1",
                "subscription": "sub_test_1"
            }
        }
    }))
    .unwrap();
    let wh_fail = send_webhook(inv_fail.clone(), Some(sign_stripe_payload(webhook_secret, now, &inv_fail))).await;
    assert_eq!(wh_fail.status, StatusCode::OK);

    let me_past_due = app.get_cookie("/api/v1/auth/me", &member_cookie).await;
    assert_eq!(me_past_due.body["subscription"]["status"], "past_due");
    assert_eq!(me_past_due.body["can_solve"], false);
    assert_eq!(
        app.post_cookie("/api/v1/preflight", &member_cookie, json!({ "config": river_cfg(10) })).await.status,
        StatusCode::PAYMENT_REQUIRED
    );

    // 10. customer.subscription.deleted marks canceled and keeps solve access revoked.
    let sub_del = serde_json::to_vec(&json!({
        "id": "evt_sub_del_1",
        "type": "customer.subscription.deleted",
        "data": {
            "object": {
                "id": "sub_test_1",
                "customer": "cus_test_1",
                "status": "canceled"
            }
        }
    }))
    .unwrap();
    let wh_del = send_webhook(sub_del.clone(), Some(sign_stripe_payload(webhook_secret, now, &sub_del))).await;
    assert_eq!(wh_del.status, StatusCode::OK);

    let me_canceled = app.get_cookie("/api/v1/auth/me", &member_cookie).await;
    assert_eq!(me_canceled.body["subscription"]["status"], "canceled");
    assert_eq!(me_canceled.body["subscription"]["cancel_at_period_end"], false);
    assert_eq!(me_canceled.body["can_solve"], false);

    oidc.task.abort();
    stripe.task.abort();
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn selfhost_mode_omits_stripe_billing_routes() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    let cfg = app.get("/api/v1/config").await;
    assert_eq!(cfg.body["billing"]["enabled"], false);
    assert_eq!(
        app.post("/api/v1/billing/checkout", json!({ "interval": "monthly" })).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(app.post("/api/v1/billing/portal", json!({})).await.status, StatusCode::NOT_FOUND);
    assert_eq!(app.post("/api/v1/billing/webhook", json!({})).await.status, StatusCode::NOT_FOUND);
    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn node_locking_exploit_fit_and_linked_child_solve_end_to_end() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    let parent_id = app.solve_and_wait(river_cfg(300), 100).await;

    // Root node exposes canonical empty line and legal actions.
    let root = app.get(&format!("/api/v1/solutions/{parent_id}/nodes/0")).await;
    assert_eq!(root.status, StatusCode::OK, "{}", root.body);
    assert_eq!(root.body["node"]["line"], "");
    assert_eq!(root.body["node"]["locked"], false);
    let na = root.body["node"]["actions"].as_array().unwrap().len();
    assert_eq!(na, 3); // check, bet:5, allin

    // 1. Range-level frequency fitting: Proportional, Least EV Loss, and Least Exploitable.
    let target = json!([0.2, 0.5, 0.3]);
    for mode in ["proportional", "least_ev_loss", "least_exploitable"] {
        let fit = app
            .post(
                &format!("/api/v1/solutions/{parent_id}/lock-fit"),
                json!({
                    "node": 0,
                    "mode": mode,
                    "target_freqs": target
                }),
            )
            .await;
        assert_eq!(fit.status, StatusCode::OK, "{mode}: {}", fit.body);
        assert_eq!(fit.body["node"], 0);
        assert_eq!(fit.body["mode"], mode);
        assert_eq!(fit.body["grid"].as_array().unwrap().len(), 169);
        let achieved = fit.body["achieved_freqs"].as_array().unwrap();
        assert!((achieved[0].as_f64().unwrap() - 0.2).abs() < 0.02, "{mode}: {achieved:?}");
        assert!((achieved[1].as_f64().unwrap() - 0.5).abs() < 0.02, "{mode}: {achieved:?}");
        assert!((achieved[2].as_f64().unwrap() - 0.3).abs() < 0.02, "{mode}: {achieved:?}");
        if mode == "least_exploitable" {
            assert!(fit.body["opp_exploit_gain_chips"].is_number());
        }
    }

    // 2. Instant Max-Exploit Best Response when OOP is locked to always check at root.
    let exploit = app
        .post(
            &format!("/api/v1/solutions/{parent_id}/exploit"),
            json!({
                "locks": [{ "node": 0, "player": 0, "freqs": [1.0, 0.0, 0.0] }]
            }),
        )
        .await;
    assert_eq!(exploit.status, StatusCode::OK, "{}", exploit.body);
    assert_eq!(exploit.body["hero"], 1); // auto-inferred opponent of locked player 0
    assert_eq!(exploit.body["locked_nodes"], json!([0]));
    assert!(exploit.body["br_ev"].as_f64().unwrap() >= exploit.body["base_ev"].as_f64().unwrap() - 1e-4);
    assert!(exploit.body["exploit_gain"].as_f64().unwrap() >= -1e-4);
    assert!(!exploit.body["top_shifts"].as_array().unwrap().is_empty());
    assert_eq!(exploit.body["inspected"]["grid"].as_array().unwrap().len(), 169);

    // Malformed lock override rejected cleanly with 422.
    let bad = app
        .post(
            &format!("/api/v1/solutions/{parent_id}/exploit"),
            json!({
                "locks": [{ "node": 0, "player": 0, "freqs": [0.5, 0.1, 0.0] }]
            }),
        )
        .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);

    // 3. Re-solve with Locks creates a linked child solution (parent_solution_id + has_locks + JSON v2).
    let mut locked_cfg = river_cfg(200);
    locked_cfg["locks"] = json!([{ "line": "", "player": 0, "freqs": [1.0, 0.0, 0.0] }]);
    let r = app
        .post(
            "/api/v1/solves",
            json!({
                "config": locked_cfg,
                "report_every": 100,
                "parent_solution_id": parent_id,
                "title": "River · Always Check OOP"
            }),
        )
        .await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{}", r.body);
    assert_eq!(r.body["parent_solution_id"], parent_id);
    let job_id = r.body["id"].as_str().unwrap();
    let events = app.sse(&format!("/api/v1/solves/{job_id}/events"), |_, _| false).await;
    let (ev_name, ev_body) = events.last().unwrap();
    assert_eq!(ev_name, "completed", "{events:?}");
    let child_id = ev_body["result"]["solution_id"].as_str().unwrap();

    let child = app.get(&format!("/api/v1/solutions/{child_id}")).await;
    assert_eq!(child.status, StatusCode::OK, "{}", child.body);
    assert_eq!(child.body["title"], "River · Always Check OOP");
    assert_eq!(child.body["has_locks"], true);
    assert_eq!(child.body["parent_solution_id"], parent_id);
    assert_eq!(child.body["meta"]["format_version"], 2);
    assert_eq!(child.body["meta"]["locks"].as_array().unwrap().len(), 1);

    let child_root = app.get(&format!("/api/v1/solutions/{child_id}/nodes/0")).await;
    assert_eq!(child_root.body["node"]["locked"], true);
    let freqs = child_root.body["range_action_freqs"].as_array().unwrap();
    assert!((freqs[0].as_f64().unwrap() - 1.0).abs() < 1e-4);

    // Exported CLI JSON preserves v2 format and validates cleanly.
    let (st, _, raw_json) = app.get_bytes(&format!("/api/v1/solutions/{child_id}/export?format=json")).await;
    assert_eq!(st, StatusCode::OK);
    let sol = Solution::from_reader(raw_json.as_slice()).expect("exported locked JSON v2 validates");
    assert_eq!(sol.format_version, 2);
    assert_eq!(sol.config.locks.len(), 1);

    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hosted_mode_gates_exploit_and_lock_fit_behind_entitlement() {
    let Some(app) = spawn_app(Mode::Hosted, |_| {}).await else { return };
    app.seed_featured().await;

    let ex = app
        .post(
            "/api/v1/solutions/turn-srp-qjh2h8c/exploit",
            json!({ "locks": [{ "node": 0, "player": 0, "freqs": [1.0, 0.0] }] }),
        )
        .await;
    assert_eq!(ex.status, StatusCode::UNAUTHORIZED, "hosted /exploit must reject unauthenticated callers");

    let fit = app
        .post(
            "/api/v1/solutions/turn-srp-qjh2h8c/lock-fit",
            json!({ "node": 0, "mode": "proportional", "target_freqs": [0.5, 0.5] }),
        )
        .await;
    assert_eq!(fit.status, StatusCode::UNAUTHORIZED, "hosted /lock-fit must reject unauthenticated callers");

    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn resolve_line_endpoint_and_icm_companion_meta_work_end_to_end() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    app.seed_featured().await;

    // 1. Exact cross-street line on featured turn example (check -> check -> river card 4d)
    let ok = app.get("/api/v1/solutions/turn-srp-qjh2h8c/resolve?line=check,check,4d").await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
    assert_eq!(ok.body["matched"], true);
    assert_eq!(ok.body["resolved_line"], "check,check,4d");
    assert_eq!(ok.body["matched_steps"], 3);
    assert!(ok.body["node"].as_u64().unwrap() > 0);

    // 2. Divergent sizing falls back cleanly to deepest common ancestor ("check")
    let partial = app.get("/api/v1/solutions/turn-srp-qjh2h8c/resolve?line=check,bet:999,call").await;
    assert_eq!(partial.status, StatusCode::OK, "{}", partial.body);
    assert_eq!(partial.body["matched"], false);
    assert_eq!(partial.body["resolved_line"], "check");
    assert_eq!(partial.body["matched_steps"], 1);
    assert_eq!(partial.body["mismatch_token"], "bet:999");

    // 3. Solve a tournament ICM spot and verify seat_equities + pairwise bubble_factors + ChipEV companion link
    let mut icm_cfg = river_cfg(100);
    icm_cfg["effective_stack"] = json!(15.0);
    icm_cfg["tournament"] = json!({
        "stacks": [45.0, 15.0, 15.0, 15.0],
        "payouts": [50.0, 30.0, 20.0],
        "seats": [0, 1]
    });
    let r = app.post("/api/v1/solves", json!({ "config": icm_cfg, "report_every": 50 })).await;
    assert_eq!(r.status, StatusCode::ACCEPTED, "{}", r.body);
    let job_id = r.body["id"].as_str().unwrap();
    let events = app.sse(&format!("/api/v1/solves/{job_id}/events"), |_, _| false).await;
    let icm_sol_id = events.last().unwrap().1["result"]["solution_id"].as_str().unwrap().to_string();

    let icm_detail = app.get(&format!("/api/v1/solutions/{icm_sol_id}")).await;
    assert_eq!(icm_detail.status, StatusCode::OK, "{}", icm_detail.body);
    assert_eq!(icm_detail.body["payoff_unit"], "cste");
    assert_eq!(icm_detail.body["metric"], "nashconv");
    let seat_eqs = icm_detail.body["meta"]["tournament"]["seat_equities"].as_array().unwrap();
    assert_eq!(seat_eqs.len(), 4);
    let eq_sum: f64 = seat_eqs.iter().map(|v| v.as_f64().unwrap()).sum();
    assert!((eq_sum - 100.0).abs() < 1e-5);
    let bf_oop = icm_detail.body["meta"]["tournament"]["bubble_factors"][0][1].as_f64().unwrap();
    let bf_ip = icm_detail.body["meta"]["tournament"]["bubble_factors"][1][0].as_f64().unwrap();
    assert!(bf_ip > bf_oop);

    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn blockers_endpoint_returns_single_card_and_combo_shifts_with_validation() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    app.seed_featured().await;

    // 1. Root OOP view on featured turn spot: offers Facing Check & Facing Bet targets, 52 cards, live combos.
    let res = app.get("/api/v1/solutions/turn-srp-qjh2h8c/nodes/0/blockers?player=0").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["hero"], 0);
    assert_eq!(res.body["opponent"], 1);
    let cards = res.body["cards"].as_array().unwrap();
    assert_eq!(cards.len(), 52);
    assert_eq!(cards.iter().filter(|c| !c["live"].as_bool().unwrap()).count(), 4);
    let options = res.body["target_options"].as_array().unwrap();
    assert!(options.len() >= 2, "expected multiple opponent response targets: {options:?}");
    let baseline = res.body["baseline_action_freqs"].as_array().unwrap();
    assert!(!baseline.is_empty());
    let combos = res.body["combos"].as_array().unwrap();
    assert!(!combos.is_empty());
    assert!(combos[0]["action_freq_deltas"].is_array());

    // 2. Switching to another valid target_node succeeds; bogus target_node returns 422.
    let other_target = options.iter().find(|o| o["node"] != res.body["target_node"]).unwrap()["node"].as_u64().unwrap();
    let switched = app
        .get(&format!("/api/v1/solutions/turn-srp-qjh2h8c/nodes/0/blockers?player=0&target_node={other_target}"))
        .await;
    assert_eq!(switched.status, StatusCode::OK, "{}", switched.body);
    assert_eq!(switched.body["target_node"], other_target);

    let bad = app.get("/api/v1/solutions/turn-srp-qjh2h8c/nodes/0/blockers?player=0&target_node=99999").await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", bad.body);

    // 3. Non-acting view (player=1 at root) targets current node 0 directly.
    let ip = app.get("/api/v1/solutions/turn-srp-qjh2h8c/nodes/0/blockers?player=1").await;
    assert_eq!(ip.status, StatusCode::OK, "{}", ip.body);
    assert_eq!(ip.body["target_node"], 0);
    assert_eq!(ip.body["target_options"].as_array().unwrap().len(), 1);

    app.cleanup().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn drill_endpoint_deals_weighted_hands_filters_grades_and_enforces_isolation() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    app.seed_featured().await;

    // 1. Specific node deal with deterministic seed returns Cache-Control: no-store and exact action EVs.
    let d1 = app.get("/api/v1/solutions/turn-srp-qjh2h8c/drill?node=0&seed=42").await;
    assert_eq!(d1.status, StatusCode::OK, "{}", d1.body);
    assert_eq!(d1.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(d1.body["node"]["id"], 0);
    assert_eq!(d1.body["hero"], 0);
    assert_eq!(d1.body["seed"], 42);
    assert!(d1.body["ev_weight"].as_f64().unwrap() > 0.0);
    let actions = d1.body["actions"].as_array().unwrap();
    assert!(actions.len() >= 2);
    let best_idx = d1.body["best_action_index"].as_u64().unwrap() as usize;
    assert_eq!(actions[best_idx]["grade"], "best");
    assert!((actions[best_idx]["ev_loss"].as_f64().unwrap()).abs() < 1e-6);

    let d2 = app.get("/api/v1/solutions/turn-srp-qjh2h8c/drill?node=0&seed=42").await;
    assert_eq!(d2.status, StatusCode::OK);
    assert_eq!(d1.body, d2.body, "same seed must reproduce exact drill spot");

    // 2. Pinned combo works in either card order, and exclude avoids immediate repeat.
    let pinned = app.get("/api/v1/solutions/turn-srp-qjh2h8c/drill?node=0&combo=kdah&seed=7").await;
    assert_eq!(pinned.status, StatusCode::OK, "{}", pinned.body);
    assert_eq!(pinned.body["hand_class"], "AKo");
    let first_combo = d1.body["combo_index"].as_u64().unwrap();
    let excluded =
        app.get(&format!("/api/v1/solutions/turn-srp-qjh2h8c/drill?node=0&seed=42&exclude=0:{first_combo}")).await;
    assert_eq!(excluded.status, StatusCode::OK, "{}", excluded.body);
    assert_ne!(excluded.body["combo_index"].as_u64().unwrap(), first_combo);

    // 3. Tree walk supports hero, street, and close_only filters.
    let ip_river =
        app.get("/api/v1/solutions/turn-srp-qjh2h8c/drill?hero=1&street=river&close_only=true&seed=99").await;
    assert_eq!(ip_river.status, StatusCode::OK, "{}", ip_river.body);
    assert_eq!(ip_river.body["hero"], 1);
    assert_eq!(ip_river.body["node"]["street"], "river");
    assert_eq!(ip_river.body["is_close"], true);

    // 4. Validation errors return 404/422 cleanly.
    assert_eq!(
        app.get("/api/v1/solutions/turn-srp-qjh2h8c/drill?hero=2").await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        app.get("/api/v1/solutions/turn-srp-qjh2h8c/drill?street=flop").await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        app.get("/api/v1/solutions/turn-srp-qjh2h8c/drill?node=0&combo=QsKd").await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        app.get("/api/v1/solutions/turn-srp-qjh2h8c/drill?exclude=badpair").await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(app.get("/api/v1/solutions/turn-srp-qjh2h8c/drill?node=999999").await.status, StatusCode::NOT_FOUND);

    app.cleanup().await;

    // 5. Hosted mode: featured examples are publicly drillable, private solutions return 404 across accounts.
    let mock = MockGoogleOidc::spawn().await;
    let Some(hosted) = spawn_app(Mode::Hosted, |c| {
        c.google = Some(mock.oauth_config());
        c.owner_emails = vec!["owner@feltprep.test".into()];
    })
    .await
    else {
        mock.task.abort();
        return;
    };
    hosted.seed_featured().await;

    let public_feat = hosted.get("/api/v1/solutions/turn-srp-qjh2h8c/drill?node=0&seed=5").await;
    assert_eq!(public_feat.status, StatusCode::OK, "featured examples must drill publicly in hosted mode");

    let (owner_cookie, _, _) = mock.sign_in(&hosted, "sub-drill-owner", "owner@feltprep.test", "Owner", "/").await;
    let (other_cookie, _, _) = mock.sign_in(&hosted, "sub-drill-other", "other@feltprep.test", "Other", "/").await;

    let solve = hosted
        .post_cookie("/api/v1/solves", &owner_cookie, json!({ "config": river_cfg(40), "report_every": 20 }))
        .await;
    assert_eq!(solve.status, StatusCode::ACCEPTED, "{}", solve.body);
    let job_id = solve.body["id"].as_str().unwrap().to_string();
    let evs = hosted.sse_cookie(&format!("/api/v1/solves/{job_id}/events"), &owner_cookie).await;
    let priv_id = evs.last().unwrap().1["result"]["solution_id"].as_str().unwrap().to_string();

    assert_eq!(
        hosted.get_cookie(&format!("/api/v1/solutions/{priv_id}/drill?node=0&seed=1"), &owner_cookie).await.status,
        StatusCode::OK
    );
    assert_eq!(
        hosted.get_cookie(&format!("/api/v1/solutions/{priv_id}/drill?node=0&seed=1"), &other_cookie).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        hosted.get(&format!("/api/v1/solutions/{priv_id}/drill?node=0&seed=1")).await.status,
        StatusCode::NOT_FOUND
    );

    mock.task.abort();
    hosted.cleanup().await;
}

/// Small, fast flop SpotConfig for aggregate report integration tests.
fn fast_flop_report_cfg(max_iterations: u64) -> Value {
    json!({
        "board": "Ac Kc 2d",
        "oop_range": "AA,KK,QQ,AKs",
        "ip_range": "QQ,JJ,AQs,KQs",
        "starting_pot": 10.0,
        "effective_stack": 15.0,
        "raise_cap": 1,
        "allin_threshold": 67.0,
        "target_exploitability": 0.5,
        "max_iterations": max_iterations,
        "sizings": {
            "oop": {
                "flop": { "bet": { "percents": [50.0], "allin": true }, "raise": { "percents": [], "allin": true } },
                "turn": {},
                "river": {}
            },
            "ip": {
                "flop": { "bet": { "percents": [50.0], "allin": true }, "raise": { "percents": [], "allin": true } },
                "turn": {},
                "river": {}
            }
        }
    })
}

#[tokio::test]
async fn aggregate_reports_subsets_preflight_run_sse_aggregate_and_drilldown() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };

    // 1. Public canonical subsets catalog (25 / 47 / 95 / 184 / 1755).
    let subs = app.get("/api/v1/reports/subsets").await;
    assert_eq!(subs.status, StatusCode::OK, "{}", subs.body);
    let arr = subs.body["subsets"].as_array().unwrap();
    let ids: Vec<&str> = arr.iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(ids, vec!["25", "47", "95", "184", "1755"]);
    for s in arr {
        assert!((s["total_weight"].as_f64().unwrap() - 22100.0).abs() < 1e-2);
    }

    // 2. Preflight validates config, discovers flop lines, and estimates memory/time.
    let pre = app
        .post(
            "/api/v1/reports/preflight",
            json!({
                "config": fast_flop_report_cfg(15),
                "subset": "25",
                "storage": "f32",
                "save_solutions": true,
            }),
        )
        .await;
    assert_eq!(pre.status, StatusCode::OK, "{}", pre.body);
    assert_eq!(pre.body["total_flops"], 25);
    assert_eq!(pre.body["fits"], true);
    assert!(pre.body["estimated_seconds_per_flop"].as_f64().unwrap() > 0.0);
    assert!(pre.body["estimated_total_seconds"].as_f64().unwrap() > 0.0);
    let avail = pre.body["available_lines"].as_array().unwrap();
    assert!(avail.iter().any(|l| l == ""));
    assert!(avail.iter().any(|l| l == "check"));

    // Rejects board-specific locks on multi-flop reports.
    let mut locked_cfg = fast_flop_report_cfg(15);
    locked_cfg["locks"] = json!([{ "node": 0, "freqs": [1.0, 0.0, 0.0] }]);
    let bad_lock = app.post("/api/v1/reports/preflight", json!({ "config": locked_cfg, "subset": "25" })).await;
    assert_eq!(bad_lock.status, StatusCode::UNPROCESSABLE_ENTITY);

    // 3. Create a 3-flop custom report covering distinct textures with `.fpsol` drill-down enabled.
    let create = app
        .post(
            "/api/v1/reports",
            json!({
                "config": fast_flop_report_cfg(15),
                "subset": "custom",
                "custom_flops": ["Ac Kc 2c", "Qs Qd 7s", "9c 8d 7h"],
                "save_solutions": true,
                "lines": ["", "check"],
                "title": "Three-Texture Smoke Report",
            }),
        )
        .await;
    assert_eq!(create.status, StatusCode::ACCEPTED, "{}", create.body);
    let report_id = create.body["id"].as_str().unwrap().to_string();
    assert!(create.headers.get(header::LOCATION).unwrap().to_str().unwrap().ends_with(&report_id));

    // 4. Stream SSE events to completion and check formatted summary readouts.
    let evs = app.sse(&format!("/api/v1/reports/{report_id}/events"), |_, _| false).await;
    assert!(evs.iter().any(|(name, _)| name == "snapshot"), "expected initial snapshot");
    assert!(evs.iter().any(|(name, _)| name == "completed"), "expected terminal completed event: {evs:?}");
    let flop_completed_events: Vec<&Value> =
        evs.iter().filter(|(name, _)| name == "flop_completed").map(|(_, v)| v).collect();
    for ev in &flop_completed_events {
        let summary = ev["summary"].as_str().unwrap();
        assert!(summary.contains("flop ") && summary.contains("% pot · ETA "), "unexpected summary: {summary}");
    }

    // 5. Inspect report detail and verify every flop saved a valid drill-down `.fpsol`.
    let detail = app.get(&format!("/api/v1/reports/{report_id}")).await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.body);
    assert_eq!(detail.body["status"], "completed");
    assert_eq!(detail.body["completed_flops"], 3);
    let flops = detail.body["flops"].as_array().unwrap();
    assert_eq!(flops.len(), 3);
    let first_sol_id = flops[0]["solution_id"].as_str().expect("drill-down solution_id");
    let drill_node = app.get(&format!("/api/v1/solutions/{first_sol_id}/nodes/0")).await;
    assert_eq!(drill_node.status, StatusCode::OK, "drill-down solution must open in Workbench");

    // 6. Inspect weighted aggregates at root ("") and "check" lines.
    let agg_root = app.get(&format!("/api/v1/reports/{report_id}/aggregate")).await;
    assert_eq!(agg_root.status, StatusCode::OK, "{}", agg_root.body);
    assert_eq!(agg_root.body["completed_flops"], 3);
    assert!((agg_root.body["coverage_pct"].as_f64().unwrap() - 100.0).abs() < 1e-3);
    let oop_ev = agg_root.body["oop_ev"].as_f64().unwrap();
    let ip_ev = agg_root.body["ip_ev"].as_f64().unwrap();
    assert!((oop_ev + ip_ev).abs() < 0.05, "zero-sum EV mismatch: oop={oop_ev}, ip={ip_ev}");
    let oop_eq = agg_root.body["oop_equity"].as_f64().unwrap();
    let ip_eq = agg_root.body["ip_equity"].as_f64().unwrap();
    assert!((oop_eq + ip_eq - 1.0).abs() < 1e-3, "equities must sum to 1: {oop_eq} + {ip_eq}");

    let suit_keys: Vec<&str> =
        agg_root.body["by_suit_texture"].as_array().unwrap().iter().map(|g| g["key"].as_str().unwrap()).collect();
    assert_eq!(suit_keys, vec!["monotone", "two_tone", "rainbow"]);
    let pair_keys: Vec<&str> =
        agg_root.body["by_pairing"].as_array().unwrap().iter().map(|g| g["key"].as_str().unwrap()).collect();
    assert_eq!(pair_keys, vec!["unpaired", "paired"]);
    let conn_keys: Vec<&str> =
        agg_root.body["by_connectedness"].as_array().unwrap().iter().map(|g| g["key"].as_str().unwrap()).collect();
    assert_eq!(conn_keys, vec!["connected", "disconnected"]);
    let hand_classes = agg_root.body["by_hand_class"].as_array().unwrap();
    assert_eq!(hand_classes.len(), 169);
    let aa = &hand_classes[0];
    assert_eq!(aa["label"], "AA");
    assert_eq!(aa["flop_count"], 3);
    assert!(aa["ev"].as_f64().is_some());

    let agg_check = app.get(&format!("/api/v1/reports/{report_id}/aggregate?line=check")).await;
    assert_eq!(agg_check.status, StatusCode::OK, "{}", agg_check.body);
    assert_eq!(agg_check.body["line"], "check");
    assert_eq!(agg_check.body["player"], 1);

    // 7. PATCH metadata + list + DELETE.
    let patched = app
        .send(
            Request::patch(format!("/api/v1/reports/{report_id}"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::HOST, "127.0.0.1:4326")
                .body(Body::from(json!({ "title": "Renamed Report", "notes": "Updated notes" }).to_string()))
                .unwrap(),
        )
        .await;
    assert_eq!(patched.status, StatusCode::OK, "{}", patched.body);
    assert_eq!(patched.body["title"], "Renamed Report");

    let list = app.get("/api/v1/reports").await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.body["total"], 1);

    let del = app
        .send(
            Request::delete(format!("/api/v1/reports/{report_id}"))
                .header(header::HOST, "127.0.0.1:4326")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(del.status, StatusCode::NO_CONTENT);
    assert_eq!(app.get(&format!("/api/v1/reports/{report_id}")).await.status, StatusCode::NOT_FOUND);

    app.cleanup().await;
}

#[tokio::test]
async fn aggregate_reports_crash_resume_pause_and_cancel_across_restarts() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };

    // 1. Run a 2-flop report to completion so we have real persisted metrics, then simulate
    //    a crash mid-report (flop 0 completed, flop 1 stuck 'running', flop 2 'pending') and
    //    verify a fresh ReportRunner reconciles and completes flops 1 & 2 without touching flop 0!
    let create = app
        .post(
            "/api/v1/reports",
            json!({
                "config": fast_flop_report_cfg(10),
                "subset": "custom",
                "custom_flops": ["Ac Kd 7h", "Qs Jh 2h", "8c 7d 6h"],
                "lines": [""],
            }),
        )
        .await;
    assert_eq!(create.status, StatusCode::ACCEPTED, "{}", create.body);
    let report_id = Uuid::parse_str(create.body["id"].as_str().unwrap()).unwrap();
    let _ = app.sse(&format!("/api/v1/reports/{report_id}/events"), |_, _| false).await;

    // Simulate crash state in PostgreSQL: flop 0 stayed completed, flop 1 interrupted while running,
    // flop 2 still pending, report still marked 'running' with completed_flops = 1.
    sqlx::query(
        "UPDATE report_flops SET status = 'running', metrics = NULL, iterations = 0, finished_at = NULL \
         WHERE report_id = $1 AND flop_index = 1",
    )
    .bind(report_id)
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE report_flops SET status = 'pending', metrics = NULL, iterations = 0, finished_at = NULL \
         WHERE report_id = $1 AND flop_index = 2",
    )
    .bind(report_id)
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE reports SET status = 'running', completed_flops = 1, finished_at = NULL WHERE id = $1")
        .bind(report_id)
        .execute(&app.pool)
        .await
        .unwrap();

    let flop0_before: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT finished_at FROM report_flops WHERE report_id = $1 AND flop_index = 0")
            .bind(report_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();

    // Boot a fresh ReportRunner (simulating process restart) and call reconcile_and_resume().
    let restarted = feltprep_server::reports::ReportRunner::new(app.pool.clone(), app.state.jobs().clone(), true);
    let (reset_flops, resumed_reports) = restarted.reconcile_and_resume().await.unwrap();
    assert_eq!(reset_flops, 1, "interrupted flop 1 must reset to pending");
    assert_eq!(resumed_reports, 1, "running report must auto-resume");

    // Wait for restarted runner to finish flops 1 and 2.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let row = restarted.get_row(report_id, None).await.unwrap();
        if row.status == "completed" {
            assert_eq!(row.completed_flops, 3);
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "restarted report did not complete in time");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let flop0_after: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT finished_at FROM report_flops WHERE report_id = $1 AND flop_index = 0")
            .bind(report_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
    assert_eq!(flop0_before, flop0_after, "completed flop 0 must never be lost or re-solved on restart");
    restarted.shutdown(Duration::from_secs(5)).await;

    // 2. Test Pause -> Resume -> Complete and Cancel on a paused report.
    sqlx::query(
        "UPDATE report_flops SET status = 'pending', metrics = NULL, iterations = 0, finished_at = NULL \
         WHERE report_id = $1 AND flop_index = 2",
    )
    .bind(report_id)
    .execute(&app.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE reports SET status = 'paused', completed_flops = 2, paused_at = now(), finished_at = NULL WHERE id = $1")
        .bind(report_id)
        .execute(&app.pool)
        .await
        .unwrap();

    let resumed = app.post(&format!("/api/v1/reports/{report_id}/resume"), json!({})).await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let evs = app.sse(&format!("/api/v1/reports/{report_id}/events"), |_, _| false).await;
    assert!(evs.iter().any(|(name, _)| name == "completed"), "resumed paused report must complete: {evs:?}");

    // Cancel a paused report cleanly.
    sqlx::query("UPDATE reports SET status = 'paused', finished_at = NULL WHERE id = $1")
        .bind(report_id)
        .execute(&app.pool)
        .await
        .unwrap();
    let cancelled = app.post(&format!("/api/v1/reports/{report_id}/cancel"), json!({})).await;
    assert_eq!(cancelled.status, StatusCode::OK, "{}", cancelled.body);
    assert_eq!(cancelled.body["status"], "cancelled");

    app.cleanup().await;
}

#[tokio::test]
async fn aggregate_reports_hosted_auth_entitlement_and_user_isolation() {
    let mock = MockGoogleOidc::spawn().await;
    let Some(hosted) = spawn_app(Mode::Hosted, |c| {
        c.google = Some(mock.oauth_config());
        c.owner_emails = vec!["owner@feltprep.test".into()];
    })
    .await
    else {
        mock.task.abort();
        return;
    };

    // Subsets catalog is public, compute/read routes require auth + entitlement.
    assert_eq!(hosted.get("/api/v1/reports/subsets").await.status, StatusCode::OK);
    assert_eq!(
        hosted
            .post("/api/v1/reports/preflight", json!({ "config": fast_flop_report_cfg(10), "subset": "25" }))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(hosted.get("/api/v1/reports").await.status, StatusCode::UNAUTHORIZED);

    let (owner_cookie, _, _) = mock.sign_in(&hosted, "sub-rep-owner", "owner@feltprep.test", "Owner", "/").await;
    let (free_cookie, _, _) = mock.sign_in(&hosted, "sub-rep-free", "free@feltprep.test", "Free", "/").await;
    let (sub_cookie, _, _) = mock.sign_in(&hosted, "sub-rep-pro", "pro@feltprep.test", "Pro", "/").await;

    // Free user gets 402 subscription_required.
    assert_eq!(
        hosted
            .post_cookie(
                "/api/v1/reports/preflight",
                &free_cookie,
                json!({ "config": fast_flop_report_cfg(10), "subset": "25" }),
            )
            .await
            .status,
        StatusCode::PAYMENT_REQUIRED
    );

    // Grant active subscription to pro@feltprep.test.
    let sub_me = hosted.get_cookie("/api/v1/auth/me", &sub_cookie).await;
    let sub_uuid = Uuid::parse_str(sub_me.body["user"]["id"].as_str().unwrap()).unwrap();
    sqlx::query("INSERT INTO subscriptions (user_id, status) VALUES ($1, 'active') ON CONFLICT (user_id) DO UPDATE SET status = 'active'")
        .bind(sub_uuid)
        .execute(&hosted.pool)
        .await
        .unwrap();

    // Owner creates a 2-flop report.
    let create = hosted
        .post_cookie(
            "/api/v1/reports",
            &owner_cookie,
            json!({
                "config": fast_flop_report_cfg(10),
                "subset": "custom",
                "custom_flops": ["Ac Kd 7h", "7c 5d 2h"],
                "lines": [""],
            }),
        )
        .await;
    assert_eq!(create.status, StatusCode::ACCEPTED, "{}", create.body);
    let report_id = create.body["id"].as_str().unwrap().to_string();
    let _ = hosted.sse_cookie(&format!("/api/v1/reports/{report_id}/events"), &owner_cookie).await;

    assert_eq!(hosted.get_cookie(&format!("/api/v1/reports/{report_id}"), &owner_cookie).await.status, StatusCode::OK);
    assert_eq!(
        hosted.get_cookie(&format!("/api/v1/reports/{report_id}/aggregate"), &owner_cookie).await.status,
        StatusCode::OK
    );

    // Strict cross-user isolation: another subscribed user receives 404 on every endpoint.
    assert_eq!(
        hosted.get_cookie(&format!("/api/v1/reports/{report_id}"), &sub_cookie).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        hosted.get_cookie(&format!("/api/v1/reports/{report_id}/aggregate"), &sub_cookie).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        hosted.post_cookie(&format!("/api/v1/reports/{report_id}/pause"), &sub_cookie, json!({})).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        hosted.post_cookie(&format!("/api/v1/reports/{report_id}/cancel"), &sub_cookie, json!({})).await.status,
        StatusCode::NOT_FOUND
    );

    mock.task.abort();
    hosted.cleanup().await;
}

#[tokio::test]
async fn aggregate_counts_and_admin_socket_report_live_totals_without_pii() {
    let Some(app) = spawn_app(Mode::Selfhost, |_| {}).await else { return };
    let featured = app.seed_featured().await;
    assert!(featured >= 1);

    let sol_id = app.solve_and_wait(river_cfg(40), 20).await;
    // Two node reads: one cold miss (or cache hit from save) + one warm cache hit.
    assert_eq!(app.get(&format!("/api/v1/solutions/{sol_id}/nodes/0")).await.status, StatusCode::OK);
    assert_eq!(app.get(&format!("/api/v1/solutions/{sol_id}/nodes/0")).await.status, StatusCode::OK);

    // /healthz exposes live cache hit/miss counters and hit rate.
    let hz = app.get("/healthz").await;
    assert_eq!(hz.status, StatusCode::OK);
    assert!(hz.body["cache_hits"].as_u64().unwrap_or(0) >= 1, "{}", hz.body);
    assert!(hz.body["cache_hit_rate"].as_f64().is_some(), "{}", hz.body);

    #[cfg(unix)]
    {
        let sock_path = app.data.path().join("admin.sock");
        let task = feltprep_server::counts::spawn_admin_socket(sock_path.clone(), app.state.clone()).unwrap();
        let snap = feltprep_server::counts::read_admin_socket(&sock_path).await.unwrap();
        assert_eq!(snap.solutions_featured as usize, featured);
        assert_eq!(snap.solutions_private, 1);
        assert_eq!(snap.solutions_total as usize, featured + 1);
        assert!(snap.solution_disk_bytes > 0);
        assert_eq!(snap.solves_completed, 1);
        assert_eq!(snap.solves_cancelled, 0);
        assert_eq!(snap.solves_failed, 0);
        assert!(snap.avg_solve_ms.is_some());
        assert!(snap.cache_hits.unwrap_or(0) >= 1);
        assert!(snap.cache_hit_rate.is_some());

        let summary = feltprep_server::counts::format_summary(&snap);
        assert!(summary.contains("solutions: total="), "{summary}");
        assert!(summary.contains("hit_rate="), "{summary}");

        let _ = app._shutdown.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
        assert!(!sock_path.exists(), "admin socket must be removed on shutdown");
    }

    app.cleanup().await;
}

#[tokio::test]
async fn import_fuzzing_zip_bomb_path_traversal_and_hosted_boundaries() {
    // 1. Selfhost upload-fuzzing, zip-bomb, config caps, and path-traversal checks.
    let Some(app) = spawn_app(Mode::Selfhost, |c| {
        c.max_solve_mem_bytes = 256 * 1024;
    })
    .await
    else {
        return;
    };

    // Fuzz malformed / truncated / binary / JSON / structure-mismatch payloads on import.
    let fuzz_cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("short-magic", b"FPSOL\0\x01".to_vec()),
        ("bad-version", {
            let mut v = vec![0u8; 64];
            v[0..6].copy_from_slice(b"FPSOL\0");
            v[6..8].copy_from_slice(&99u16.to_le_bytes());
            v
        }),
        ("bad-flags", {
            let mut v = vec![0u8; 64];
            v[0..6].copy_from_slice(b"FPSOL\0");
            v[6..8].copy_from_slice(&1u16.to_le_bytes());
            v[8..12].copy_from_slice(&0xdead_beefu32.to_le_bytes());
            v
        }),
        ("invalid-json", b"{not valid json".to_vec()),
        ("empty-json-object", b"{}".to_vec()),
        ("nul-bytes", vec![0u8; 256]),
        ("high-entropy", (0..512u32).map(|i| ((i.wrapping_mul(2654435761)) >> 24) as u8).collect()),
    ];
    for (label, payload) in fuzz_cases {
        let r = app.post_bytes("/api/v1/solutions/import", "application/octet-stream", payload).await;
        assert!(
            r.status == StatusCode::BAD_REQUEST || r.status == StatusCode::UNPROCESSABLE_ENTITY,
            "fuzz case {label} returned unexpected {}: {}",
            r.status,
            r.body
        );
    }

    // Crafted .fpsol with spoofed header claiming uncompressed_len > cap -> rejected cleanly.
    let example_path =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../solutions/examples/river-srp-qjh2h8c4d.fpsol");
    let mut bomb = std::fs::read(&example_path).expect("read featured river fpsol");
    bomb[16..24].copy_from_slice(&(600u64 * 1024 * 1024).to_le_bytes());
    let r = app.post_bytes("/api/v1/solutions/import", "application/octet-stream", bomb).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "oversized header must be rejected: {}", r.body);

    // Tampered compressed payload (SHA-256 mismatch) -> rejected cleanly.
    let mut tampered = std::fs::read(&example_path).expect("read featured river fpsol");
    let last = tampered.len() - 1;
    tampered[last] ^= 0x55;
    let r = app.post_bytes("/api/v1/solutions/import", "application/octet-stream", tampered).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "tampered fpsol must be rejected: {}", r.body);

    // Path-traversal attempts on solution ID/slug lookup and export never escape data_dir.
    for path in [
        "/api/v1/solutions/..%2F..%2Fetc%2Fpasswd",
        "/api/v1/solutions/..%2F..%2Fetc%2Fpasswd/export?format=fpsol",
        "/api/v1/solutions/%2e%2e%2fCargo.toml",
        "/api/v1/solutions/turn-srp-qjh2h8c/export?format=../../etc/passwd",
    ] {
        let r = app.get(path).await;
        assert!(
            r.status == StatusCode::NOT_FOUND || r.status == StatusCode::UNPROCESSABLE_ENTITY,
            "traversal path {path} returned unexpected {}",
            r.status
        );
    }

    // Excessive raise_cap and sizing-table length are refused by check_config before tree build.
    let mut bad_cfg = river_cfg(10);
    bad_cfg["raise_cap"] = json!(99);
    let r = app.post("/api/v1/preflight", json!({ "config": bad_cfg })).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "excessive raise_cap: {}", r.body);

    let mut wide_cfg = river_cfg(10);
    wide_cfg["sizings"]["oop"]["river"]["bet"] = json!({
        "percents": [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0, 110.0],
        "allin": true
    });
    let r = app.post("/api/v1/preflight", json!({ "config": wide_cfg })).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "excessive sizing table: {}", r.body);

    app.cleanup().await;

    // 2. Hosted-mode complete unauthenticated boundary & open-redirect audit.
    let Some(hosted) = spawn_app(Mode::Hosted, |c| {
        c.google = Some(feltprep_server::config::GoogleOAuthConfig {
            client_id: "test-client-id".into(),
            client_secret: "test-client-secret".into(),
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            jwks_url: "https://www.googleapis.com/oauth2/v3/certs".into(),
            issuers: vec!["https://accounts.google.com".into()],
        });
        c.stripe = Some(feltprep_server::config::StripeConfig {
            secret_key: "sk_test_dummy".into(),
            webhook_secret: "whsec_dummy".into(),
            price_id_monthly: Some("price_m".into()),
            price_id_annual: Some("price_a".into()),
            api_base: "https://api.stripe.com".into(),
            webhook_tolerance_secs: 300,
        });
    })
    .await
    else {
        return;
    };
    hosted.seed_featured().await;

    // Every compute, private-library, admin, and billing endpoint rejects unauthenticated callers with 401.
    let unauth_posts = [
        ("/api/v1/preflight", json!({ "config": river_cfg(10) })),
        ("/api/v1/solves", json!({ "config": river_cfg(10) })),
        ("/api/v1/solutions/turn-srp-qjh2h8c/resume", json!({ "add_iterations": 10 })),
        ("/api/v1/solutions/turn-srp-qjh2h8c/exploit", json!({ "locks": [] })),
        (
            "/api/v1/solutions/turn-srp-qjh2h8c/lock-fit",
            json!({ "node": 0, "mode": "direct", "target_freqs": [0.5, 0.5] }),
        ),
        ("/api/v1/reports/preflight", json!({ "subset": "25", "config": river_cfg(10) })),
        ("/api/v1/reports", json!({ "subset": "25", "config": river_cfg(10) })),
        ("/api/v1/billing/checkout", json!({ "interval": "monthly" })),
        ("/api/v1/billing/portal", json!({})),
    ];
    for (path, body) in unauth_posts {
        let r = hosted.post(path, body).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "POST {path} must require auth in hosted mode: {}", r.body);
    }
    let r = hosted.post_bytes("/api/v1/solutions/import", "application/octet-stream", b"{}".to_vec()).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "import must require auth in hosted mode");
    let r = hosted.get("/api/v1/admin/overview").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "admin overview must require auth in hosted mode");
    let r = hosted.get("/api/v1/reports").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "reports list must require auth in hosted mode");
    let r = hosted.get("/api/v1/solves").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED, "solves list must require auth in hosted mode");

    // Open-redirect protection on /api/v1/auth/google/start?next=...
    for bad_next in ["https://evil.example", "//evil.example/phish", "/\\evil.example"] {
        let r = hosted.get(&format!("/api/v1/auth/google/start?next={bad_next}")).await;
        assert_eq!(r.status, StatusCode::FOUND);
        let oauth_cookie = cookie_pair_from_set_cookie(&r.headers, "fp_oauth").expect("fp_oauth set");
        let payload =
            feltprep_server::auth::verify_cookie_payload(&hosted.state.config().session_secret, &oauth_cookie.0)
                .expect("valid signed oauth cookie");
        let parsed: Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(parsed["next"], "/", "bad next={bad_next} must be clamped to /");
    }

    // Security headers present on responses.
    let r = hosted.get("/api/v1/config").await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.headers.get("content-security-policy").is_some());
    assert_eq!(r.headers.get("x-frame-options").and_then(|v| v.to_str().ok()), Some("DENY"));
    assert_eq!(r.headers.get("x-content-type-options").and_then(|v| v.to_str().ok()), Some("nosniff"));

    hosted.cleanup().await;
}
