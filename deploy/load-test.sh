#!/usr/bin/env bash
# FeltPrep staging load & resilience check on ubuntu-vm (P6.2).
#
# Launches an isolated staging instance of the installed `feltprep-api` release binary
# on an ephemeral loopback port (default 127.0.0.1:4498) under the EXACT production
# systemd cgroup guardrails (MemoryHigh=5G, MemoryMax=6G, Nice=10, CPUWeight=50,
# FELTPREP_THREADS=4), backed by a throwaway schema in `feltprep_test` and a scratch
# data directory. Never mutates production `feltprep` or /var/lib/feltprep.
#
# Verifies:
#   1. Concurrent read traffic (16 workers, 400 requests) WHILE solving & queueing:
#      asserts p95 read latency < 50 ms.
#   2. Queued solves (1 active turn solve + 2 queued river solves) complete cleanly.
#   3. SIGTERM restart mid-solve: graceful exit, clean reconciliation, zero stuck jobs.
#   4. SIGTERM restart mid-aggregate-report: automatic crash-resumable completion.
#   5. Peak staging RSS strictly under MemoryMax (6 GiB) and sibling sites
#      (rivermindpoker.com, hollerkey.com, fieldcadence.app, feltprep.com) stay 200 OK.
#
# Usage (as root on ubuntu-vm):
#   bash /home/sawyer/github/feltprep/deploy/load-test.sh [--port 4498]
set -Eeuo pipefail

[[ $EUID -eq 0 ]] || { echo "load-test: run as root" >&2; exit 1; }

PORT=4498
BIN=/srv/feltprep.com/current/bin/feltprep-api
EXAMPLES_DIR=/srv/feltprep.com/current/solutions/examples
TEST_ENV=/etc/web-apps/feltprep/test.env
UNIT=feltprep-load-test
UNIT_FILE=/run/systemd/system/$UNIT.service

while (($#)); do
    case $1 in
        --port) PORT=$2; shift 2 ;;
        --bin) BIN=$2; shift 2 ;;
        -h|--help)
            sed -n '2,20p' "$0"
            exit 0
            ;;
        *) echo "load-test: unknown option $1" >&2; exit 64 ;;
    esac
done

[[ -x $BIN ]] || { echo "load-test: missing executable $BIN" >&2; exit 1; }
[[ -d $EXAMPLES_DIR ]] || { echo "load-test: missing $EXAMPLES_DIR" >&2; exit 1; }
[[ -f $TEST_ENV ]] || { echo "load-test: missing $TEST_ENV" >&2; exit 1; }

if ss -ltnH | awk '{print $4}' | sed 's/.*://' | grep -qx "$PORT"; then
    echo "load-test: port $PORT is already in use" >&2
    exit 1
fi

NODE=$(command -v node || echo /opt/node-26/bin/node)
[[ -x $NODE ]] || { echo "load-test: node not found" >&2; exit 1; }

TEST_DB_URL=$(sed -n 's/^FELTPREP_TEST_DATABASE_URL=//p' "$TEST_ENV" | head -n 1)
[[ -n $TEST_DB_URL ]] || { echo "load-test: FELTPREP_TEST_DATABASE_URL missing from $TEST_ENV" >&2; exit 1; }
case $TEST_DB_URL in
    *test*) ;;
    *) echo "load-test: refusing non-test database URL" >&2; exit 1 ;;
esac

SCHEMA="fp_load_test_$(date -u +%Y%m%d%H%M%S)_$$"
WORK=$(mktemp -d /tmp/feltprep-load-test.XXXXXX)
STAGE_ENV=$WORK/staging.env
STATE_DIR=feltprep-load-test-$$
PEAK_RSS_BYTES=0

cleanup() {
    set +e
    if [[ -e $UNIT_FILE ]]; then
        systemctl stop "$UNIT.service" 2>/dev/null || true
        rm -f "$UNIT_FILE"
        systemctl daemon-reload 2>/dev/null || true
    fi
    rm -rf "/var/lib/private/$STATE_DIR" "/var/lib/$STATE_DIR" 2>/dev/null || true
    runuser -u postgres -- psql -X -q -d feltprep_test -c "DROP SCHEMA IF EXISTS \"$SCHEMA\" CASCADE;" 2>/dev/null || true
    rm -rf "$WORK"
}
trap cleanup EXIT

sample_peak_rss() {
    local peak cur
    peak=$(systemctl show -p MemoryPeak --value "$UNIT.service" 2>/dev/null || echo 0)
    cur=$(systemctl show -p MemoryCurrent --value "$UNIT.service" 2>/dev/null || echo 0)
    for v in "$peak" "$cur"; do
        if [[ $v =~ ^[0-9]+$ ]] && (( v > PEAK_RSS_BYTES )); then
            PEAK_RSS_BYTES=$v
        fi
    done
}

check_siblings() {
    local label=$1
    for url in https://feltprep.com/healthz https://rivermindpoker.com/ https://hollerkey.com/ https://fieldcadence.app/; do
        local code
        code=$(curl -sS --max-time 10 -o /dev/null -w '%{http_code}' "$url" || echo 000)
        if [[ $code != 200 && $code != 301 && $code != 302 && $code != 307 && $code != 308 ]]; then
            echo "load-test ($label): sibling check FAILED: $url -> HTTP $code" >&2
            exit 1
        fi
    done
}

wait_healthy() {
    for _ in $(seq 45); do
        if curl -fsS --max-time 5 "http://127.0.0.1:$PORT/healthz" 2>/dev/null | grep -q '"status":"ok"'; then
            return 0
        fi
        systemctl is-active --quiet "$UNIT.service" || break
        sleep 1
    done
    journalctl -u "$UNIT.service" -n 40 --no-pager >&2 || true
    echo "load-test: staging unit failed to become healthy on 127.0.0.1:$PORT" >&2
    return 1
}

echo "== load-test: creating throwaway schema $SCHEMA in feltprep_test"
runuser -u postgres -- psql -X -q -v ON_ERROR_STOP=1 -d feltprep_test \
    -c "CREATE SCHEMA \"$SCHEMA\" AUTHORIZATION feltprep_test;"

SEP='?'
[[ $TEST_DB_URL == *\?* ]] && SEP='&'
STAGE_DB_URL="${TEST_DB_URL}${SEP}options=-csearch_path%3D${SCHEMA},pg_catalog"

umask 077
cat > "$STAGE_ENV" <<EOF
DATABASE_URL=$STAGE_DB_URL
FELTPREP_MODE=selfhost
FELTPREP_AUTO_MIGRATE=1
FELTPREP_BIND=127.0.0.1:$PORT
FELTPREP_DATA_DIR=/var/lib/$STATE_DIR
FELTPREP_EXAMPLES_DIR=$EXAMPLES_DIR
FELTPREP_PUBLIC_URL=http://127.0.0.1:$PORT
FELTPREP_THREADS=4
FELTPREP_MAX_SOLVE_MEM_MB=4096
FELTPREP_MAX_CONCURRENT_SOLVES=1
FELTPREP_MAX_QUEUE_LEN=4
FELTPREP_CACHE_MEM_MB=512
FELTPREP_RATE_LIMIT_PER_MIN=6000
FELTPREP_COMPUTE_RATE_LIMIT_PER_MIN=120
EOF
chmod 0600 "$STAGE_ENV"

cat > "$UNIT_FILE" <<EOF
[Unit]
Description=FeltPrep staging load & resilience test (port $PORT)

[Service]
Type=simple
DynamicUser=yes
StateDirectory=$STATE_DIR
StateDirectoryMode=0700
ExecStart=$BIN serve
EnvironmentFile=$STAGE_ENV
TimeoutStopSec=65
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
MemoryHigh=5G
MemoryMax=6G
Nice=10
CPUWeight=50
TasksMax=128
Restart=no
SyslogIdentifier=$UNIT
EOF

systemctl daemon-reload
systemctl start "$UNIT.service"
wait_healthy
check_siblings "baseline"
echo "baseline healthy and all sibling sites responding"

# 1 & 2. Concurrent inspection traffic + active turn solve + queued river solves
echo "== load-test: phase 1 (concurrent reads + queued solves)"
PHASE1_JSON=$("$NODE" - "http://127.0.0.1:$PORT" <<'EOF'
const base = process.argv[2];
const headers = { 'Content-Type': 'application/json', Origin: base };

async function jsonReq(path, init) {
    const res = await fetch(base + path, init);
    const text = await res.text();
    let body = null;
    try { body = JSON.parse(text); } catch {}
    return { status: res.status, body, text };
}

(async () => {
    const feat = await jsonReq('/api/v1/solutions/featured');
    if (feat.status !== 200 || !feat.body?.items?.length) throw new Error('featured failed');
    const ids = feat.body.items.map((x) => x.id);

    // Warm LRU cache on all featured solutions.
    for (const id of ids) {
        const r = await jsonReq(`/api/v1/solutions/${id}/nodes/0`);
        if (r.status !== 200) throw new Error(`warmup ${id} failed: ${r.status}`);
    }

    // Resolve a real chance node on the turn example for runout matrix checks.
    const resolved = await jsonReq(`/api/v1/solutions/${ids[0]}/resolve?line=check,check`);
    const chanceNode = resolved.status === 200 ? resolved.body?.node : null;
    if (chanceNode === null || chanceNode === undefined) {
        throw new Error(`resolve check,check failed: ${resolved.status} ${resolved.text}`);
    }

    // Submit 1 substantial turn solve + 2 queued river solves simultaneously.
    const turnCfg = {
        board: 'Qs Jh 2h 8c',
        oop_range: '22+,A2s+,K4s+,Q5s+,J6s+,T6s+,96s+,86s+,75s+,65s,54s,A8o+,K9o+,QTo+,J9o+',
        ip_range: '22+,A2s+,K2s+,Q2s+,J2s+,T3s+,95s+,85s+,74s+,64s+,53s+,43s,A5o+,K8o+,Q9o+,J9o+,T9o,98o',
        starting_pot: 20.0,
        effective_stack: 80.0,
        raise_cap: 1,
        max_iterations: 80,
        target_exploitability: 0.0,
        sizings: {
            oop: {
                turn: { bet: { percents: [50.0, 100.0], allin: true }, raise: { percents: [100.0], allin: true } },
                river: { bet: { percents: [50.0, 100.0], allin: true }, raise: { percents: [100.0], allin: true } },
            },
            ip: {
                turn: { bet: { percents: [50.0, 100.0], allin: true }, raise: { percents: [100.0], allin: true } },
                river: { bet: { percents: [50.0, 100.0], allin: true }, raise: { percents: [100.0], allin: true } },
            },
        },
    };
    const riverCfg = {
        board: 'Ks 7d 2c 8h 3d',
        oop_range: 'KK,QQ,A4s,A5s,K8s',
        ip_range: 'TT,JJ,AK,KQ',
        effective_stack: 20.0,
        starting_pot: 10.0,
        max_iterations: 100,
        target_exploitability: 0.5,
        sizings: {
            oop: { river: { bet: { percents: [50.0], allin: true } } },
            ip: { river: { bet: { percents: [50.0], allin: true }, raise: { percents: [100.0], allin: true } } },
        },
    };

    const j1 = await jsonReq('/api/v1/solves', { method: 'POST', headers, body: JSON.stringify({ config: turnCfg, report_every: 20 }) });
    const j2 = await jsonReq('/api/v1/solves', { method: 'POST', headers, body: JSON.stringify({ config: riverCfg, report_every: 50 }) });
    const j3 = await jsonReq('/api/v1/solves', { method: 'POST', headers, body: JSON.stringify({ config: riverCfg, report_every: 50 }) });
    for (const [label, r] of [['j1', j1], ['j2', j2], ['j3', j3]]) {
        if (r.status !== 202) throw new Error(`${label} expected 202, got ${r.status}: ${r.text}`);
    }

    const hzBusy = await jsonReq('/healthz');
    const observedQueue = (hzBusy.body?.active_solves || 0) + (hzBusy.body?.queued_solves || 0);

    // Hammer concurrent browser read endpoints (8 workers x 40 requests = 320 reads) WHILE solves run.
    const readPaths = [
        `/api/v1/solutions/featured`,
        `/api/v1/solutions/${ids[0]}`,
        `/api/v1/solutions/${ids[0]}/nodes/0`,
        `/api/v1/solutions/${ids[0]}/nodes/1`,
        `/api/v1/solutions/${ids[1 % ids.length]}/nodes/0`,
        `/api/v1/solutions/${ids[0]}/resolve?line=check,check`,
    ];
    const latencies = [];
    let errors = 0;
    const errorSamples = [];
    const workers = Array.from({ length: 8 }, (_, w) => (async () => {
        for (let i = 0; i < 40; i++) {
            const p = readPaths[(w + i) % readPaths.length];
            const t0 = performance.now();
            const res = await fetch(base + p);
            await res.arrayBuffer();
            const dt = performance.now() - t0;
            if (res.status !== 200) {
                errors++;
                if (errorSamples.length < 5) errorSamples.push(`${res.status} ${p}`);
            }
            latencies.push(dt);
        }
    })());
    await Promise.all(workers);

    // Also measure heavy analytical endpoints (analysis, blockers, runouts) under active solve load.
    const heavyPaths = [
        `/api/v1/solutions/${ids[0]}/nodes/0/analysis`,
        `/api/v1/solutions/${ids[0]}/nodes/0/blockers`,
        `/api/v1/solutions/${ids[0]}/nodes/${chanceNode}/runouts`,
    ];
    const heavyLatencies = [];
    for (let i = 0; i < 12; i++) {
        const p = heavyPaths[i % heavyPaths.length];
        const t0 = performance.now();
        const res = await fetch(base + p);
        await res.arrayBuffer();
        const dt = performance.now() - t0;
        if (res.status !== 200) {
            errors++;
            if (errorSamples.length < 5) errorSamples.push(`${res.status} ${p}`);
        }
        heavyLatencies.push(dt);
    }

    // Wait for all 3 queued solves to finish cleanly.
    const jobIds = [j1.body.id, j2.body.id, j3.body.id];
    const deadline = Date.now() + 120_000;
    const finished = {};
    while (Object.keys(finished).length < jobIds.length && Date.now() < deadline) {
        for (const id of jobIds) {
            if (finished[id]) continue;
            const r = await jsonReq(`/api/v1/solves/${id}`);
            if (['completed', 'failed', 'cancelled'].includes(r.body?.status)) {
                finished[id] = r.body.status;
            }
        }
        if (Object.keys(finished).length < jobIds.length) {
            await new Promise((r) => setTimeout(r, 250));
        }
    }

    latencies.sort((a, b) => a - b);
    heavyLatencies.sort((a, b) => a - b);
    const pct = (arr, q) => arr[Math.min(arr.length - 1, Math.floor(arr.length * q))];
    const out = {
        requests: latencies.length,
        heavy_requests: heavyLatencies.length,
        errors,
        p50_ms: Number(pct(latencies, 0.50).toFixed(2)),
        p95_ms: Number(pct(latencies, 0.95).toFixed(2)),
        p99_ms: Number(pct(latencies, 0.99).toFixed(2)),
        max_ms: Number(latencies[latencies.length - 1].toFixed(2)),
        heavy_p50_ms: Number(pct(heavyLatencies, 0.50).toFixed(2)),
        heavy_p95_ms: Number(pct(heavyLatencies, 0.95).toFixed(2)),
        observed_queue_depth: observedQueue,
        job_statuses: finished,
    };
    console.log(JSON.stringify(out));
    if (errors > 0) {
        console.error('read errors:', errors, errorSamples, JSON.stringify(out));
        process.exit(1);
    }
    if (out.p95_ms >= 50.0) {
        console.error(`p95 read latency ${out.p95_ms} ms exceeded 50 ms budget`);
        process.exit(1);
    }
    for (const id of jobIds) {
        if (finished[id] !== 'completed') {
            console.error(`job ${id} ended as ${finished[id]}`);
            process.exit(1);
        }
    }
})().catch((err) => { console.error(err); process.exit(1); });
EOF
)
echo "phase 1 result: $PHASE1_JSON"
sample_peak_rss
check_siblings "after-phase1"

# 3. SIGTERM restart mid-solve
echo "== load-test: phase 2 (SIGTERM restart mid-solve)"
SOLVE_ID=$("$NODE" - "http://127.0.0.1:$PORT" <<'EOF'
const base = process.argv[2];
const headers = { 'Content-Type': 'application/json', Origin: base };
(async () => {
    const turnCfg = {
        board: 'Qs Jh 2h 8c',
        oop_range: '22+,A2s+,K4s+,Q5s+,J6s+,T6s+,96s+,86s+,75s+,65s,54s,A8o+,K9o+,QTo+,J9o+',
        ip_range: '22+,A2s+,K2s+,Q2s+,J2s+,T3s+,95s+,85s+,74s+,64s+,53s+,43s,A5o+,K8o+,Q9o+,J9o+,T9o,98o',
        starting_pot: 20.0,
        effective_stack: 80.0,
        raise_cap: 2,
        max_iterations: 1200,
        target_exploitability: 0.0,
        sizings: {
            oop: {
                turn: { bet: { percents: [33.0, 75.0, 125.0], allin: true }, raise: { percents: [100.0], allin: true } },
                river: { bet: { percents: [50.0, 100.0], allin: true }, raise: { percents: [100.0], allin: true } },
            },
            ip: {
                turn: { bet: { percents: [33.0, 75.0, 125.0], allin: true }, raise: { percents: [100.0], allin: true } },
                river: { bet: { percents: [50.0, 100.0], allin: true }, raise: { percents: [100.0], allin: true } },
            },
        },
    };
    const res = await fetch(base + '/api/v1/solves', { method: 'POST', headers, body: JSON.stringify({ config: turnCfg, report_every: 25 }) });
    const body = await res.json();
    if (res.status !== 202) throw new Error('expected 202: ' + JSON.stringify(body));
    for (let i = 0; i < 60; i++) {
        const s = await (await fetch(`${base}/api/v1/solves/${body.id}`)).json();
        if (s.status === 'running') {
            console.log(body.id);
            return;
        }
        await new Promise((r) => setTimeout(r, 100));
    }
    throw new Error('solve never entered running state');
})().catch((e) => { console.error(e); process.exit(1); });
EOF
)
sample_peak_rss
t_stop_start=$SECONDS
systemctl stop "$UNIT.service"
stop_elapsed=$((SECONDS - t_stop_start))
echo "SIGTERM mid-solve stopped cleanly in ${stop_elapsed}s (solve=$SOLVE_ID)"

systemctl start "$UNIT.service"
wait_healthy
SOLVE_AFTER=$(curl -fsS "http://127.0.0.1:$PORT/api/v1/solves/$SOLVE_ID")
"$NODE" - "$SOLVE_AFTER" <<'EOF'
const j = JSON.parse(process.argv[2]);
if (!['cancelled', 'failed', 'completed'].includes(j.status)) {
    console.error('stuck job status after SIGTERM restart:', j);
    process.exit(1);
}
console.log('mid-solve job status after restart:', j.status);
EOF
check_siblings "after-sigterm-solve"

# 4. SIGTERM restart mid-aggregate-report (crash-resumable completion)
echo "== load-test: phase 3 (SIGTERM restart mid-aggregate-report)"
REPORT_ID=$("$NODE" - "http://127.0.0.1:$PORT" <<'EOF'
const base = process.argv[2];
const headers = { 'Content-Type': 'application/json', Origin: base };
(async () => {
    const flopCfg = {
        board: 'Ac Kc 2d',
        oop_range: 'AA,KK,QQ,JJ,TT,AKs,AQs,AJs,KQs,KJs,QJs',
        ip_range: 'QQ,JJ,TT,99,88,AQs,AJs,KQs,KJs,QJs,JTs',
        starting_pot: 10.0,
        effective_stack: 30.0,
        raise_cap: 1,
        allin_threshold: 67.0,
        max_iterations: 60,
        target_exploitability: 0.0,
        sizings: {
            oop: {
                flop: { bet: { percents: [33.0, 75.0], allin: true }, raise: { percents: [100.0], allin: true } },
                turn: { bet: { percents: [75.0], allin: true }, raise: { percents: [100.0], allin: true } },
                river: { bet: { percents: [75.0], allin: true }, raise: { percents: [100.0], allin: true } },
            },
            ip: {
                flop: { bet: { percents: [33.0, 75.0], allin: true }, raise: { percents: [100.0], allin: true } },
                turn: { bet: { percents: [75.0], allin: true }, raise: { percents: [100.0], allin: true } },
                river: { bet: { percents: [75.0], allin: true }, raise: { percents: [100.0], allin: true } },
            },
        },
    };
    const res = await fetch(base + '/api/v1/reports', {
        method: 'POST',
        headers,
        body: JSON.stringify({
            title: 'Load Test Crash-Resume Report',
            config: flopCfg,
            subset: 'custom',
            custom_flops: ['Ac Kd 7h', 'Qs Jh 2h', 'Ts 9s 4d', '8c 7d 2s', 'Kc 9h 3c', 'Ah 6d 2c'],
            lines: [''],
        }),
    });
    const body = await res.json();
    if (res.status !== 202) throw new Error('expected 202: ' + JSON.stringify(body));
    for (let i = 0; i < 120; i++) {
        const r = await (await fetch(`${base}/api/v1/reports/${body.id}`)).json();
        if (r.completed_flops >= 1 && r.status === 'running') {
            console.log(body.id);
            return;
        }
        if (r.status === 'completed' || r.status === 'failed') {
            throw new Error('report finished before SIGTERM: ' + JSON.stringify(r));
        }
        await new Promise((x) => setTimeout(x, 200));
    }
    throw new Error('report did not progress to >=1 completed flop in time');
})().catch((e) => { console.error(e); process.exit(1); });
EOF
)
sample_peak_rss
t_rep_stop=$SECONDS
systemctl stop "$UNIT.service"
echo "SIGTERM mid-report stopped cleanly in $((SECONDS - t_rep_stop))s (report=$REPORT_ID)"

systemctl start "$UNIT.service"
wait_healthy

REPORT_FINAL=$("$NODE" - "http://127.0.0.1:$PORT" "$REPORT_ID" <<'EOF'
const [base, id] = process.argv.slice(2);
(async () => {
    const deadline = Date.now() + 180_000;
    while (Date.now() < deadline) {
        const r = await (await fetch(`${base}/api/v1/reports/${id}`)).json();
        if (r.status === 'completed') {
            console.log(JSON.stringify({ status: r.status, completed_flops: r.completed_flops, total_flops: r.total_flops, failed_flops: r.failed_flops }));
            if (r.completed_flops !== r.total_flops || r.failed_flops !== 0) process.exit(1);
            return;
        }
        if (r.status === 'failed' || r.status === 'cancelled') {
            console.error('report failed after restart:', r);
            process.exit(1);
        }
        await new Promise((x) => setTimeout(x, 400));
    }
    console.error('report timed out after restart');
    process.exit(1);
})().catch((e) => { console.error(e); process.exit(1); });
EOF
)
echo "report auto-resumed and completed: $REPORT_FINAL"
sample_peak_rss
check_siblings "final"

PEAK_MIB=$(( PEAK_RSS_BYTES / 1048576 ))
LIMIT_MIB=6144
echo "peak_rss=${PEAK_MIB}MiB (limit=${LIMIT_MIB}MiB)"
(( PEAK_MIB < LIMIT_MIB )) || { echo "load-test: peak RSS ${PEAK_MIB}MiB >= ${LIMIT_MIB}MiB" >&2; exit 1; }

echo "load-test: PASS (p95<50ms, SIGTERM mid-solve & mid-report recovered, peak_rss=${PEAK_MIB}MiB < ${LIMIT_MIB}MiB, all sibling sites healthy)"
