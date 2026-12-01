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
        },
        !config.candidate,
    )
    .unwrap();
    jobs.prepare_dirs().unwrap();
    let (tx, rx) = tokio::sync::watch::channel(false);
    let state = AppState::new(config, pool.clone(), jobs, rx);
    Some(TestApp { router: router(state), pool, admin, schema, data, _shutdown: tx })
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
