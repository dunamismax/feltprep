#!/usr/bin/env bash
# FeltPrep PostgreSQL + .fpsol backup/restore drill (P6.2).
#
# Restores a PostgreSQL dump + .fpsol solutions directory into an isolated scratch
# database/directory on ubuntu-vm, boots a strictly read-only candidate `feltprep-api`
# on 127.0.0.1:4499 (FELTPREP_CANDIDATE=1), verifies /healthz and confirms EVERY
# restored solution (featured + private) loads off disk and passes
# Solution::validate_structure() + root node inspection, then cleans up completely.
#
# Never modifies the live `feltprep` database, /var/lib/feltprep, or pg_hba.conf.
#
# Usage (as root on ubuntu-vm):
#   bash /home/sawyer/github/feltprep/deploy/restore-drill.sh [--dump PATH] [--solutions-dir PATH] [--port 4499]
set -Eeuo pipefail

[[ $EUID -eq 0 ]] || { echo "restore-drill: run as root" >&2; exit 1; }

PORT=4499
DUMP_PATH=
SOLUTIONS_DIR=/var/lib/private/feltprep/solutions
BIN=/srv/feltprep.com/current/bin/feltprep-api
TEST_ENV=/etc/web-apps/feltprep/test.env
API_ENV=/etc/web-apps/feltprep/api.env
UNIT=feltprep-restore-drill
UNIT_FILE=/run/systemd/system/$UNIT.service

while (($#)); do
    case $1 in
        --dump) DUMP_PATH=$2; shift 2 ;;
        --solutions-dir) SOLUTIONS_DIR=$2; shift 2 ;;
        --port) PORT=$2; shift 2 ;;
        --bin) BIN=$2; shift 2 ;;
        -h|--help)
            sed -n '2,14p' "$0"
            exit 0
            ;;
        *) echo "restore-drill: unknown option $1" >&2; exit 64 ;;
    esac
done

[[ -x $BIN ]] || { echo "restore-drill: missing executable $BIN" >&2; exit 1; }
[[ -f $TEST_ENV ]] || { echo "restore-drill: missing $TEST_ENV" >&2; exit 1; }
[[ -d $SOLUTIONS_DIR ]] || { echo "restore-drill: missing solutions dir $SOLUTIONS_DIR" >&2; exit 1; }

if [[ -z $DUMP_PATH ]]; then
    # Prefer newest backup in /var/backups/feltprep.com/
    DUMP_PATH=$(find /var/backups/feltprep.com -maxdepth 1 -type f -name '*.dump' -printf '%T@ %p\n' 2>/dev/null \
        | sort -nr | head -n 1 | cut -d' ' -f2- || true)
fi
[[ -n $DUMP_PATH && -f $DUMP_PATH ]] || { echo "restore-drill: no PostgreSQL dump found (pass --dump PATH)" >&2; exit 1; }

if ss -ltnH | awk '{print $4}' | sed 's/.*://' | grep -qx "$PORT"; then
    echo "restore-drill: port $PORT is already in use" >&2
    exit 1
fi

NODE=$(command -v node || echo /opt/node-26/bin/node)
[[ -x $NODE ]] || { echo "restore-drill: node not found" >&2; exit 1; }

# Read disposable feltprep_test connection URL (never touches live `feltprep`).
TEST_DB_URL=$(sed -n 's/^FELTPREP_TEST_DATABASE_URL=//p' "$TEST_ENV" | head -n 1)
[[ -n $TEST_DB_URL ]] || { echo "restore-drill: FELTPREP_TEST_DATABASE_URL missing from $TEST_ENV" >&2; exit 1; }
case $TEST_DB_URL in
    *test*) ;;
    *) echo "restore-drill: refusing non-test database URL" >&2; exit 1 ;;
esac

OWNER_EMAILS=
if [[ -f $API_ENV ]]; then
    OWNER_EMAILS=$(sed -n 's/^FELTPREP_OWNER_EMAILS=//p' "$API_ENV" | head -n 1)
fi

WORK=$(mktemp -d /var/cache/feltprep-restore-drill.XXXXXX)
SCRATCH_ENV=$WORK/candidate.env
SCRATCH_DATA=$WORK/data
SCRATCH_SOLUTIONS=$SCRATCH_DATA/solutions
mkdir -p "$SCRATCH_SOLUTIONS" "$SCRATCH_DATA/checkpoints"
# Readable by the DynamicUser candidate while the parent $WORK dir stays root-owned 0755 -> read-only bind.
chmod 0755 "$WORK" "$SCRATCH_DATA" "$SCRATCH_SOLUTIONS" "$SCRATCH_DATA/checkpoints"

cleanup() {
    set +e
    if [[ -e $UNIT_FILE ]]; then
        systemctl stop "$UNIT.service" 2>/dev/null || true
        rm -f "$UNIT_FILE"
        systemctl daemon-reload 2>/dev/null || true
    fi
    runuser -u postgres -- psql -X -q -d feltprep_test -c 'DROP SCHEMA IF EXISTS app CASCADE;' 2>/dev/null || true
    rm -rf "$WORK"
}
trap cleanup EXIT

echo "== restore-drill: dump=$DUMP_PATH"
echo "== restore-drill: solutions_dir=$SOLUTIONS_DIR"

# 1. Copy .fpsol archives into scratch data directory (read-only copy; live dir untouched).
shopt -s nullglob
fpsol_files=("$SOLUTIONS_DIR"/*.fpsol)
shopt -u nullglob
(( ${#fpsol_files[@]} > 0 )) || { echo "restore-drill: no .fpsol files in $SOLUTIONS_DIR" >&2; exit 1; }
cp -a "${fpsol_files[@]}" "$SCRATCH_SOLUTIONS/"
chmod 0644 "$SCRATCH_SOLUTIONS"/*.fpsol
echo "copied ${#fpsol_files[@]} .fpsol archives into $SCRATCH_SOLUTIONS"

# 2. Restore PostgreSQL dump into clean `app` schema inside disposable `feltprep_test`.
runuser -u postgres -- psql -X -q -v ON_ERROR_STOP=1 -d feltprep_test \
    -c 'DROP SCHEMA IF EXISTS app CASCADE;'
if [[ $DUMP_PATH == *.sql.gz ]]; then
    gzip -dc "$DUMP_PATH" | runuser -u postgres -- psql -X -q -v ON_ERROR_STOP=1 -d feltprep_test >/dev/null
elif [[ $DUMP_PATH == *.sql ]]; then
    runuser -u postgres -- psql -X -q -v ON_ERROR_STOP=1 -d feltprep_test < "$DUMP_PATH" >/dev/null
else
    runuser -u postgres -- pg_restore --no-owner --no-privileges --exit-on-error -d feltprep_test < "$DUMP_PATH"
fi

# Grant feltprep_test full read access to the restored `app` schema.
runuser -u postgres -- psql -X -q -v ON_ERROR_STOP=1 -d feltprep_test <<'SQL'
GRANT USAGE ON SCHEMA app TO feltprep_test;
GRANT SELECT ON ALL TABLES IN SCHEMA app TO feltprep_test;
SQL

# 3. Mint temporary read-only sessions in the scratch `app.sessions` table for any user_id
# owning a restored private solution so the candidate verifies both featured and private rows.
TOKENS_TSV=$WORK/tokens.tsv
: > "$TOKENS_TSV"
chmod 0600 "$TOKENS_TSV"

user_ids=$(runuser -u postgres -- psql -X -At -d feltprep_test \
    -c 'SELECT DISTINCT user_id FROM app.solutions WHERE NOT is_featured AND user_id IS NOT NULL ORDER BY user_id;')
for uid in $user_ids; do
    raw_token=$(openssl rand -hex 24)
    token_hash=$(printf 'feltprep:session:v1:%s' "$raw_token" | openssl dgst -sha256 -binary | xxd -p -c 64)
    sess_id=$(cat /proc/sys/kernel/random/uuid)
    runuser -u postgres -- psql -X -q -v ON_ERROR_STOP=1 -d feltprep_test \
        -v sid="$sess_id" -v uid="$uid" -v thash="$token_hash" <<'SQL'
INSERT INTO app.sessions (id, user_id, token_hash, expires_at)
VALUES (:'sid'::uuid, :'uid'::uuid, decode(:'thash', 'hex'), now() + interval '1 hour');
SQL
    printf '%s\t%s\n' "$uid" "$raw_token" >> "$TOKENS_TSV"
done

# 4. Boot transient strictly read-only candidate `feltprep-api` on 127.0.0.1:$PORT.
SEP='?'
[[ $TEST_DB_URL == *\?* ]] && SEP='&'
CANDIDATE_DB_URL="${TEST_DB_URL}${SEP}options=-csearch_path%3Dapp,pg_catalog"
SESSION_SECRET=$(openssl rand -hex 32)

umask 077
cat > "$SCRATCH_ENV" <<EOF
DATABASE_URL=$CANDIDATE_DB_URL
FELTPREP_MODE=hosted
FELTPREP_CANDIDATE=1
FELTPREP_BIND=127.0.0.1:$PORT
FELTPREP_DATA_DIR=$SCRATCH_DATA
FELTPREP_PUBLIC_URL=https://feltprep.com
FELTPREP_OWNER_EMAILS=$OWNER_EMAILS
FELTPREP_SESSION_SECRET=$SESSION_SECRET
FELTPREP_THREADS=2
FELTPREP_CACHE_MEM_MB=256
EOF
chmod 0600 "$SCRATCH_ENV"

cat > "$UNIT_FILE" <<EOF
[Unit]
Description=FeltPrep backup restore-drill candidate (port $PORT)

[Service]
Type=simple
DynamicUser=yes
ExecStart=$BIN serve
EnvironmentFile=$SCRATCH_ENV
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
ReadOnlyPaths=$SCRATCH_DATA
MemoryHigh=2G
MemoryMax=3G
Restart=no
SyslogIdentifier=$UNIT
EOF

systemctl daemon-reload
systemctl start "$UNIT.service"

healthy=
for _ in $(seq 30); do
    if curl -fsS --max-time 5 "http://127.0.0.1:$PORT/healthz" 2>/dev/null | grep -q '"status":"ok"'; then
        healthy=1
        break
    fi
    systemctl is-active --quiet "$UNIT.service" || break
    sleep 1
done
if [[ -z $healthy ]]; then
    journalctl -u "$UNIT.service" -n 40 --no-pager >&2 || true
    echo "restore-drill: candidate on 127.0.0.1:$PORT failed /healthz" >&2
    exit 1
fi

HEALTH=$(curl -fsS --max-time 5 "http://127.0.0.1:$PORT/healthz")
"$NODE" - "$HEALTH" <<'EOF'
const h = JSON.parse(process.argv[2]);
if (h.status !== 'ok' || h.database !== 'ok' || h.schema !== 'ok' || h.candidate !== true) {
    console.error('unexpected candidate /healthz:', h);
    process.exit(1);
}
EOF
echo "candidate /healthz ok on 127.0.0.1:$PORT (candidate=true, schema=ok)"

# 5. Verify EVERY restored solution loads off disk and passes structure guard + node 0 query.
SOLUTIONS_LIST=$WORK/solutions.tsv
runuser -u postgres -- psql -X -At -F $'\t' -d feltprep_test \
    -c "SELECT id, is_featured, COALESCE(user_id::text, '-'), street, board FROM app.solutions ORDER BY is_featured DESC, created_at ASC;" \
    > "$SOLUTIONS_LIST"

total=0
verified=0
while IFS=$'\t' read -r sid is_feat uid street board; do
    [[ -n $sid ]] || continue
    total=$((total + 1))
    cookie_args=()
    if [[ $is_feat != t && -n $uid && $uid != - ]]; then
        tok=$(awk -F'\t' -v u="$uid" '$1 == u { print $2; exit }' "$TOKENS_TSV")
        [[ -n $tok ]] || { echo "restore-drill: missing scratch session token for user $uid" >&2; exit 1; }
        cookie_args=(-H "Cookie: fp_session=$tok")
    fi

    meta_code=$(curl -sS --max-time 20 "${cookie_args[@]}" -o "$WORK/meta.json" -w '%{http_code}' \
        "http://127.0.0.1:$PORT/api/v1/solutions/$sid")
    [[ $meta_code == 200 ]] || {
        echo "restore-drill: solution $sid ($street $board) metadata failed HTTP $meta_code: $(head -c 200 "$WORK/meta.json")" >&2
        exit 1
    }

    node_code=$(curl -sS --max-time 20 "${cookie_args[@]}" -o "$WORK/node0.json" -w '%{http_code}' \
        "http://127.0.0.1:$PORT/api/v1/solutions/$sid/nodes/0")
    [[ $node_code == 200 ]] || {
        echo "restore-drill: solution $sid ($street $board) node 0 failed HTTP $node_code: $(head -c 200 "$WORK/node0.json")" >&2
        exit 1
    }
    "$NODE" - "$WORK/node0.json" "$sid" <<'EOF'
const fs = require('node:fs');
const body = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const actions = body.node?.actions ?? body.actions;
if (!Array.isArray(actions) || actions.length === 0) {
    console.error('invalid root node actions for', process.argv[3]);
    process.exit(1);
}
EOF
    verified=$((verified + 1))
    echo "  verified [$verified] $sid ($street, board=$board, featured=$is_feat)"
done < "$SOLUTIONS_LIST"

(( total > 0 && verified == total )) || {
    echo "restore-drill: expected >0 verified solutions, got $verified/$total" >&2
    exit 1
}

echo "restore-drill: PASS ($verified/$total restored solutions loaded & passed structure guard on 127.0.0.1:$PORT)"
