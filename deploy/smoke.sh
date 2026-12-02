#!/usr/bin/env bash
# FeltPrep smoke check: /healthz, /api/v1/config, public featured examples,
# hosted zero-public-solve guard (401 on unauthenticated POST /api/v1/solves),
# and (against Caddy / public HTTPS) static pages, CSP/HSTS headers, 404s, and
# www -> apex redirect.
#
#   deploy/smoke.sh [--candidate] [--revision COMMIT] BASE_URL
#
#   BASE_URL      http://127.0.0.1:PORT (API loopback) or https://feltprep.com
#   --candidate   verify a release candidate (FELTPREP_CANDIDATE=1)
#   --revision    require /healthz revision to equal COMMIT
set -Eeuo pipefail

candidate=0
revision=
while (($#)); do
    case $1 in
        --candidate) candidate=1; shift ;;
        --revision) revision=$2; shift 2 ;;
        -*) echo "smoke: unknown option $1" >&2; exit 64 ;;
        *) break ;;
    esac
done
(($# == 1)) || { echo 'usage: smoke.sh [--candidate] [--revision COMMIT] BASE_URL' >&2; exit 64; }
base=${1%/}
public=0
[[ $base == https://* ]] && public=1

fail() { echo "smoke: $base: $*" >&2; exit 1; }
node=$(command -v node || echo /opt/node-26/bin/node)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

local_headers=()
((public)) || local_headers=(-H 'Host: feltprep.com' -H 'X-Forwarded-Proto: https')

fetch() {
    local method=GET
    if [[ ${1:-} == -X ]]; then
        method=$2
        shift 2
    fi
    local path=$1
    shift
    local code
    : > "$work/headers"
    : > "$work/body"
    code=$(curl -sS --max-time 20 -X "$method" "${local_headers[@]}" "$@" \
        -D "$work/headers" -o "$work/body" -w '%{http_code}' "$base$path") || true
    printf '%s' "${code:-000}"
}
header() { grep -i "^$1:" "$work/headers" | head -n 1 | cut -d: -f2- | tr -d '\r' | sed 's/^ *//'; }

# 1. /healthz
status=$(fetch /healthz)
[[ $status == 200 ]] || fail "/healthz answered $status: $(head -c 300 "$work/body")"
"$node" - "$work/body" "$revision" "$candidate" <<'EOF' || fail "/healthz: $(head -c 300 "$work/body")"
const [file, revision, candidate] = process.argv.slice(2);
const body = JSON.parse(require('node:fs').readFileSync(file, 'utf8'));
const fail = (message) => { console.error(message); process.exit(1); };
if (body.status !== 'ok') fail(`status is ${body.status}, not ok`);
if (revision && body.revision !== revision) fail(`revision is ${body.revision}, not ${revision}`);
if (body.database !== 'ok') fail(`database is ${body.database}, not ok`);
if (body.schema !== 'ok') fail(`schema is ${body.schema}, not ok`);
if (candidate === '1' && body.candidate !== true) fail('candidate flag is not true');
if (candidate === '0' && body.candidate !== false) fail('candidate flag is not false');
EOF

# 2. /api/v1/config (hosted mode, auth required for solve)
status=$(fetch /api/v1/config)
[[ $status == 200 ]] || fail "/api/v1/config answered $status"
"$node" - "$work/body" <<'EOF' || fail "/api/v1/config: $(head -c 300 "$work/body")"
const body = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8'));
const fail = (message) => { console.error(message); process.exit(1); };
if (body.api_version !== 'v1') fail(`api_version is ${body.api_version}`);
if (body.mode !== 'hosted') fail(`mode is ${body.mode}, expected hosted`);
if (!body.auth || body.auth.required_for_solve !== true) fail('auth.required_for_solve must be true in hosted mode');
EOF

# 3. Featured pre-solved examples load publicly (zero auth) and pass structure guard
status=$(fetch /api/v1/solutions/featured)
[[ $status == 200 ]] || fail "/api/v1/solutions/featured answered $status"
featured_id=$("$node" - "$work/body" <<'EOF'
const body = JSON.parse(require('node:fs').readFileSync(process.argv[2], 'utf8'));
if (!Array.isArray(body.items) || body.items.length === 0) {
    console.error('no featured examples returned');
    process.exit(1);
}
process.stdout.write(String(body.default?.id || body.items[0].id));
EOF
) || fail "featured examples payload invalid"

status=$(fetch "/api/v1/solutions/$featured_id/nodes/0")
[[ $status == 200 ]] || fail "featured solution $featured_id root node answered $status"
grep -q '"actions":' "$work/body" || fail "featured root node missing actions"

# 4. Hosted mode MUST refuse unauthenticated solve submission with 401 (D-14)
status=$(fetch -X POST /api/v1/solves \
    -H 'Content-Type: application/json' \
    -H 'Origin: https://feltprep.com' \
    --data '{"config":{}}')
[[ $status == 401 ]] || fail "unauthenticated POST /api/v1/solves answered $status, expected 401"

# 5. Foreign Origin on unsafe method MUST be refused with 403
status=$(fetch -X POST /api/v1/solves \
    -H 'Content-Type: application/json' \
    -H 'Origin: https://elsewhere.invalid' \
    --data '{"config":{}}')
[[ $status == 403 ]] || fail "cross-origin POST /api/v1/solves answered $status, expected 403"

# 6. Public HTTPS checks (Caddy static bundle, CSP, HSTS, 404s, www redirect)
if ((public)); then
    status=$(fetch /)
    [[ $status == 200 ]] || fail "/ answered $status"
    [[ $(header content-type) == text/html* ]] || fail "/ is not HTML"
    [[ $(header content-security-policy) == *"script-src 'self'"* ]] || fail "/ missing strict script-src CSP"
    [[ $(header content-security-policy) == *"style-src 'self'"* ]] || fail "/ missing strict style-src CSP"
    [[ $(header x-content-type-options) == nosniff ]] || fail "/ missing X-Content-Type-Options"
    [[ $(header x-frame-options) == DENY ]] || fail "/ missing X-Frame-Options"
    [[ $(header referrer-policy) == strict-origin-when-cross-origin ]] || fail "/ missing Referrer-Policy"
    [[ $(header permissions-policy) == 'camera=(), microphone=(), geolocation=()' ]] ||
        fail "/ sends unexpected Permissions-Policy: $(header permissions-policy)"
    [[ $(header strict-transport-security) == max-age=* ]] || fail "/ missing HSTS"
    grep -q 'FeltPrep' "$work/body" || fail "/ does not mention FeltPrep"

    for path in /setup /library /style; do
        status=$(fetch "$path")
        [[ $status == 200 ]] || fail "$path answered $status"
        [[ $(header content-type) == text/html* ]] || fail "$path is not HTML"
    done

    status=$(fetch "/no-such-page-$RANDOM")
    [[ $status == 404 ]] || fail "unknown page answered $status, expected 404"
    status=$(fetch /_app/immutable/missing.js)
    [[ $status == 404 ]] || fail "missing immutable asset answered $status, expected 404"

    www=$(curl -sS --max-time 20 -o /dev/null -w '%{http_code} %{redirect_url}' https://www.feltprep.com/setup || true)
    [[ $www == '301 https://feltprep.com/setup' ]] || fail "www redirect answered: $www"
fi

echo "smoke: $base ok"
