#!/usr/bin/env bash
# Provision FeltPrep's PostgreSQL 18 databases, least-privilege roles, pg_hba.conf
# rules, and root-only credential files on ubuntu-vm. Run as root inside
# with-deploy-lock; safe to rerun (existing passwords and OAuth/billing secrets
# in /etc/web-apps/feltprep/api.env are preserved):
#
#   with-deploy-lock bash /home/sawyer/github/feltprep/deploy/setup-database.sh
#
# Role model (matches ubuntu-vm-backup/docs/web-platform.md):
#   feltprep_owner      NOLOGIN; owns database `feltprep` and schema `app`
#   feltprep_migration  LOGIN NOINHERIT; member of feltprep_owner with SET TRUE
#                       (runs `feltprep-api migrate` with DB_OWNER_ROLE)
#   feltprep_api        LOGIN NOINHERIT; CRUD on schema `app` tables/sequences only
#   feltprep_test       LOGIN NOINHERIT CREATEDB; owns `feltprep_test` for CI/deploy tests
set -Eeuo pipefail

[[ $EUID -eq 0 ]] || { echo "setup-database: run as root" >&2; exit 1; }

DB=feltprep
TEST_DB=feltprep_test
OWNER=${DB}_owner
API=${DB}_api
MIGRATION=${DB}_migration
TESTER=$TEST_DB
ETC=/etc/web-apps/feltprep
HOST=127.0.0.1
PORT=5432
OWNER_EMAILS=stephenvsawyer@gmail.com

CLUSTER=$(pg_lsclusters --no-header | awk '$2 == "main" { print $1; exit }')
[[ -n $CLUSTER ]] || { echo "setup-database: no PostgreSQL main cluster" >&2; exit 1; }
HBA=/etc/postgresql/$CLUSTER/main/pg_hba.conf

install -d -m 0700 -o root -g root "$ETC"

# Reuse existing password from env file if present; otherwise generate 48 hex chars.
# Passwords are never printed or passed on a command line.
password_from() {
    local file=$1 key=$2
    if [[ -f $file ]]; then
        sed -n "s|^$key=postgresql://[^:]*:\\([^@]*\\)@.*|\\1|p" "$file"
    else
        openssl rand -hex 24
    fi
}

value_from() {
    local file=$1 key=$2
    if [[ -f $file ]]; then
        sed -n "s|^$key=||p" "$file" | head -n 1
    fi
}

API_PW=$(password_from "$ETC/api.env" DATABASE_URL)
MIGRATION_PW=$(password_from "$ETC/migration.env" DATABASE_URL)
TEST_PW=$(password_from "$ETC/test.env" FELTPREP_TEST_DATABASE_URL)

for pw in "$API_PW" "$MIGRATION_PW" "$TEST_PW"; do
    [[ $pw =~ ^[0-9a-f]{48}$ ]] || { echo "setup-database: unexpected password format in $ETC" >&2; exit 1; }
done

SESSION_SECRET=$(value_from "$ETC/api.env" FELTPREP_SESSION_SECRET)
if [[ -z $SESSION_SECRET ]]; then
    SESSION_SECRET=$(openssl rand -hex 32)
fi

export API_PW MIGRATION_PW TEST_PW
psql_admin() {
    sudo --preserve-env=API_PW,MIGRATION_PW,TEST_PW -u postgres \
        psql -X -q -v ON_ERROR_STOP=1 \
        -v db="$DB" -v test_db="$TEST_DB" -v owner="$OWNER" -v api="$API" \
        -v migration="$MIGRATION" -v tester="$TESTER" "$@"
}

psql_admin -d postgres <<'SQL'
\getenv api_pw API_PW
\getenv migration_pw MIGRATION_PW
\getenv test_pw TEST_PW
SELECT format('CREATE ROLE %I', r) FROM unnest(ARRAY[:'owner', :'api', :'migration', :'tester']) AS r
    WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = r) \gexec
ALTER ROLE :"owner" NOLOGIN;
ALTER ROLE :"api" LOGIN NOINHERIT CONNECTION LIMIT 12 PASSWORD :'api_pw';
ALTER ROLE :"migration" LOGIN NOINHERIT CONNECTION LIMIT 4 PASSWORD :'migration_pw';
ALTER ROLE :"tester" LOGIN NOINHERIT CREATEDB CONNECTION LIMIT 12 PASSWORD :'test_pw';
GRANT :"owner" TO :"migration" WITH INHERIT FALSE, SET TRUE;
SELECT format('CREATE DATABASE %I OWNER %I TEMPLATE template0 ENCODING ''UTF8''', :'db', :'owner')
    WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = :'db') \gexec
SELECT format('CREATE DATABASE %I OWNER %I TEMPLATE template0 ENCODING ''UTF8''', :'test_db', :'tester')
    WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = :'test_db') \gexec
REVOKE ALL ON DATABASE :"db" FROM PUBLIC;
GRANT CONNECT ON DATABASE :"db" TO :"api", :"migration";
REVOKE ALL ON DATABASE :"test_db" FROM PUBLIC;
GRANT CONNECT ON DATABASE :"test_db" TO :"tester";
ALTER ROLE :"api" IN DATABASE :"db" SET search_path = app, pg_catalog;
ALTER ROLE :"api" IN DATABASE :"db" SET idle_in_transaction_session_timeout = '30s';
ALTER ROLE :"api" IN DATABASE :"db" SET statement_timeout = '30s';
ALTER ROLE :"migration" IN DATABASE :"db" SET search_path = app, pg_catalog;
ALTER ROLE :"owner" IN DATABASE :"db" SET search_path = app, pg_catalog;
SQL

psql_admin -d "$DB" <<'SQL'
CREATE SCHEMA IF NOT EXISTS app AUTHORIZATION :"owner";
REVOKE ALL ON SCHEMA public FROM PUBLIC;
GRANT USAGE ON SCHEMA app TO :"api";
ALTER DEFAULT PRIVILEGES FOR ROLE :"owner" IN SCHEMA app
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO :"api";
ALTER DEFAULT PRIVILEGES FOR ROLE :"owner" IN SCHEMA app
    GRANT USAGE, SELECT ON SEQUENCES TO :"api";
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA app TO :"api";
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA app TO :"api";
SQL

# Insert SCRAM-SHA-256 loopback rules before the closing reject-all line.
add_hba() {
    local line="host    $1    $2    $HOST/32    scram-sha-256"
    awk -v db="$1" -v user="$2" '$1 == "host" && $2 == db && $3 == user { found = 1 } END { exit !found }' \
        "$HBA" && return
    local reject
    reject=$(grep -nE '^host[[:space:]]+all[[:space:]]+all[[:space:]]+0\.0\.0\.0/0[[:space:]]+reject' "$HBA" | head -1 | cut -d: -f1)
    if [[ -n $reject ]]; then
        sed -i "${reject}i $line" "$HBA"
    else
        echo "$line" >> "$HBA"
    fi
    HBA_CHANGED=1
}

HBA_CHANGED=0
HBA_BAK="/root/pg_hba.conf.before-feltprep-$(date -u +%Y%m%dT%H%M%SZ)"
cp -p "$HBA" "$HBA_BAK"
chmod 0600 "$HBA_BAK"
add_hba "$DB" "$API"
add_hba "$DB" "$MIGRATION"
add_hba "$TEST_DB" "$TESTER"
if (( HBA_CHANGED )); then
    errors=$(sudo -u postgres psql -X -Atc "SELECT count(*) FROM pg_hba_file_rules WHERE error IS NOT NULL")
    if [[ $errors != 0 ]]; then
        cp -p "$HBA_BAK" "$HBA"
        echo "setup-database: pg_hba.conf had errors; restored $HBA_BAK" >&2
        exit 1
    fi
    systemctl reload "postgresql@$CLUSTER-main"
else
    rm -f "$HBA_BAK"
fi

write_env() {
    local file=$1 content=$2
    umask 077
    printf '%s\n' "$content" > "$file.tmp"
    chown root:root "$file.tmp"
    chmod 0600 "$file.tmp"
    mv -f "$file.tmp" "$file"
}

# Preserve any operator-supplied OAuth/billing/extra keys already in api.env.
EXTRA_API_LINES=""
if [[ -f $ETC/api.env ]]; then
    EXTRA_API_LINES=$(grep -Ev '^(DATABASE_URL|FELTPREP_MODE|FELTPREP_OWNER_EMAILS|FELTPREP_SESSION_SECRET|#|$)' "$ETC/api.env" || true)
fi

API_CONTENT="DATABASE_URL=postgresql://$API:$API_PW@$HOST:$PORT/$DB
FELTPREP_MODE=hosted
FELTPREP_OWNER_EMAILS=$OWNER_EMAILS
FELTPREP_SESSION_SECRET=$SESSION_SECRET"
if [[ -n $EXTRA_API_LINES ]]; then
    API_CONTENT="${API_CONTENT}
${EXTRA_API_LINES}"
fi

write_env "$ETC/api.env" "$API_CONTENT"
write_env "$ETC/migration.env" "DATABASE_URL=postgresql://$MIGRATION:$MIGRATION_PW@$HOST:$PORT/$DB
DB_OWNER_ROLE=$OWNER
FELTPREP_MIGRATION_ROLE=$OWNER"
write_env "$ETC/test.env" "FELTPREP_TEST_DATABASE_URL=postgresql://$TESTER:$TEST_PW@$HOST:$PORT/$TEST_DB"

# Prove real SCRAM logins and least-privilege boundaries over 127.0.0.1.
PGPASSWORD=$API_PW psql -X -q -v ON_ERROR_STOP=1 -h "$HOST" -p "$PORT" -U "$API" -d "$DB" -c 'SELECT 1' >/dev/null
if PGPASSWORD=$API_PW psql -X -q -h "$HOST" -p "$PORT" -U "$API" -d "$DB" -c "SET ROLE $OWNER" >/dev/null 2>&1; then
    echo "setup-database: $API unexpectedly succeeded at SET ROLE $OWNER" >&2
    exit 1
fi
PGPASSWORD=$MIGRATION_PW psql -X -q -v ON_ERROR_STOP=1 -h "$HOST" -p "$PORT" -U "$MIGRATION" -d "$DB" -c "SET ROLE $OWNER; SELECT current_user" >/dev/null
PGPASSWORD=$TEST_PW psql -X -q -v ON_ERROR_STOP=1 -h "$HOST" -p "$PORT" -U "$TESTER" -d "$TEST_DB" -c 'SELECT 1' >/dev/null

echo "PostgreSQL $CLUSTER: $DB and $TEST_DB ready; credentials in $ETC (Google OAuth env vars preserved if set)"
