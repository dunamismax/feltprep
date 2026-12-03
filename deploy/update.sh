#!/usr/bin/env bash
# Deploy feltprep.com on ubuntu-vm, fix-forward, following
# /home/sawyer/github/ubuntu-vm-backup/docs/web-platform.md. Run as root:
#
#   bash /home/sawyer/github/feltprep/deploy/update.sh
#
# Deploys origin/main. Stops at the first failure; until step 5 (`switch`),
# the serving release is untouched. A failure after `switch` is fixed forward
# in a new commit, never by pointing `current` back.
#
# Outside the lock, as sawyer:
#   1. build     git archive origin/main into /home/sawyer/web-work/feltprep.com-<commit>,
#                build the static SvelteKit studio on pinned Node 26 / pnpm 12.18.0
#                (`pnpm check && pnpm lint && pnpm test && pnpm build`), and compile
#                the native Rust `feltprep-api` release binary (`cargo build --release --locked`).
#                Set FELTPREP_DEPLOY_SUITES=always to also run full Rust workspace tests on host.
#
# Inside one with-deploy-lock process, as root:
#   2. stage     stage /srv/feltprep.com/<UTC>-<commit12>/ (root:root, u=rwX,go=rX)
#                containing bin/feltprep-api, web/, solutions/examples/, migrations/,
#                deploy/, REVISION, .node-version, and package.json
#   3. migrate   dump PostgreSQL `feltprep` to /var/backups/feltprep.com/, run
#                `feltprep-api migrate` as feltprep-api with migration.env only, and
#                verify _sqlx_migrations count
#   4. candidate start a transient read-only copy of the release's unit
#                (feltprep-api-candidate, FELTPREP_CANDIDATE=1, free port in 4400-4499),
#                run deploy/smoke.sh --candidate --revision <commit>, and stop it
#   5. switch    install feltprep-api.service if changed, atomically flip
#                /srv/feltprep.com/current, and restart feltprep-api.service ONLY when
#                bin/feltprep-api, migrations/, solutions/examples/, or the unit changed
#                (or it is not running) so UI-only deploys never interrupt active solves
#   6. verify    confirm /healthz on 127.0.0.1:4326 and run deploy/smoke.sh on loopback
#   7. caddy     caddy-apply deploy/feltprep.com.caddy if changed
#   8. record    log "feltprep.com <commit> live", smoke https://feltprep.com, and
#                keep the 5 newest releases (plus any older release still running feltprep-api)
set -Eeuo pipefail

SITE=feltprep.com
UNIT=feltprep-api
PORT=4326
DB=feltprep
REPO=/home/sawyer/github/feltprep
RELEASES=/srv/$SITE
ENV_DIR=/etc/web-apps/$DB
CARGO_CACHE=/home/sawyer/web-work/feltprep-cargo-target

step() { current_step=$*; printf '\n== %s: %s\n' "$SITE" "$*"; }
current_step="1. build"
trap 'printf "%s deploy stopped in step %s\n" "$SITE" "$current_step" >&2' ERR
die() { printf '%s deploy stopped: %s\n' "$SITE" "$*" >&2; exit 1; }

with_env_as_sawyer() {
    local file=$1; shift
    (
        set -a
        # shellcheck disable=SC1090
        . "$file"
        set +a
        vars=$(sed -n 's/^\([A-Z_][A-Z0-9_]*\)=.*/\1/p' "$file" | paste -sd, -)
        sudo -u sawyer --preserve-env="$vars" "$@"
    )
}

mode=${1:-start}
case $mode in
start)
    [[ $EUID -eq 0 ]] || die "run as root"
    sudo -u sawyer git -C "$REPO" fetch --quiet origin main
    commit=$(sudo -u sawyer git -C "$REPO" rev-parse origin/main)
    work=/home/sawyer/web-work/$SITE-$commit
    step "1. build $commit in $work"
    sudo -u sawyer bash -c 'set -e; rm -rf "$1"; mkdir -p "$1"; git -C "$2" archive "$3" | tar -x -C "$1"' \
        _ "$work" "$REPO" "$commit"
    exec bash "$work/deploy/update.sh" archived "$commit"
    ;;

archived)
    commit=$2
    work=/home/sawyer/web-work/$SITE-$commit
    [[ -f $ENV_DIR/test.env ]] || die "no $ENV_DIR/test.env: run deploy/setup-database.sh"
    with_env_as_sawyer "$ENV_DIR/test.env" bash "$work/deploy/update.sh" build "$commit"
    exec /usr/local/sbin/with-deploy-lock bash "$work/deploy/update.sh" activate "$commit"
    ;;

build)
    commit=$2
    work=/home/sawyer/web-work/$SITE-$commit
    cd "$work"
    [[ $(id -un) == sawyer ]] || die "the build runs as sawyer"

    # 1a. Build static SvelteKit studio on the host's pinned Node 26 / pnpm 12.18.0
    pnpm() { /usr/local/bin/node-26 env PATH="/opt/node-26/bin:/opt/pnpm:/usr/bin:/bin" pnpm "$@"; }
    [[ $(/usr/local/bin/node-26 node --version) == "v$(cat web/.node-version)" ]] ||
        die "Node version does not match web/.node-version"
    (
        cd web
        pnpm install --frozen-lockfile
        pnpm run check
        pnpm run lint
        pnpm run test
        pnpm run build
    )
    for built in index.html 200.html setup.html library.html style.html; do
        [[ -f web/build/$built ]] || die "web/build is missing $built"
    done

    # 1b. Build native Rust feltprep-api release binary (shared cargo target cache for speed).
    # Do not bake commit SHA into the binary: feltprep-api reads ./REVISION at startup,
    # keeping bin/feltprep-api byte-identical across UI-only deploys so active solves stay up.
    mkdir -p "$CARGO_CACHE"
    export CARGO_TARGET_DIR="$CARGO_CACHE"
    PATH="$HOME/.cargo/bin:/usr/bin:/bin" cargo build --release -p feltprep-server --locked
    [[ -x $CARGO_CACHE/release/feltprep-api ]] || die "missing built feltprep-api binary"
    if [[ ${FELTPREP_DEPLOY_SUITES:-} == always ]]; then
        PATH="$HOME/.cargo/bin:/usr/bin:/bin" cargo test --release --workspace --locked
    fi

    install -d -m 0755 "$work/dist/bin"
    cp "$CARGO_CACHE/release/feltprep-api" "$work/dist/bin/feltprep-api"
    chmod 0755 "$work/dist/bin/feltprep-api"
    printf '%s\n' "$commit" > "$work/REVISION"
    echo "1. build took ${SECONDS}s"
    ;;

activate)
    commit=$2
    work=/home/sawyer/web-work/$SITE-$commit
    [[ $EUID -eq 0 ]] || die "run as root"
    [[ $(head -n 1 "$work/REVISION") == "$commit" ]] || die "the build in $work is not $commit"
    for file in "$ENV_DIR/api.env" "$ENV_DIR/migration.env"; do
        [[ -f $file ]] || die "no $file: run deploy/setup-database.sh"
    done

    candidate_unit=$UNIT-candidate
    candidate_file=/run/systemd/system/$candidate_unit.service
    stop_candidate() {
        if [[ -e $candidate_file ]]; then
            systemctl stop "$candidate_unit.service" 2>/dev/null || true
            rm -f "$candidate_file"
            systemctl daemon-reload
        fi
    }
    trap stop_candidate EXIT

    step "2. stage the release"
    release_name=$(date -u +%Y%m%dT%H%M%SZ)-${commit:0:12}
    release=$RELEASES/$release_name
    staging=$release.staging
    install -d -m 0755 "$RELEASES"
    rm -rf "$staging"
    install -d -m 0755 "$staging" "$staging/bin" "$staging/solutions"
    cp "$work/dist/bin/feltprep-api" "$staging/bin/feltprep-api"
    cp -R "$work/web/build" "$staging/web"
    cp -R "$work/solutions/examples" "$staging/solutions/examples"
    cp -R "$work/server/migrations" "$staging/migrations"
    cp -R "$work/deploy" "$staging/deploy"
    cp "$work/REVISION" "$work/web/.node-version" "$work/web/package.json" "$staging/"
    chown -R root:root "$staging"
    chmod -R u=rwX,go=rX "$staging"
    chmod 0755 "$staging/bin/feltprep-api"
    mv -T "$staging" "$release"
    echo "staged $release"

    step "3. migrate the database"
    install -d -m 0700 "/var/backups/$SITE"
    dump=/var/backups/$SITE/pre-migrate-$commit.dump
    (umask 077 && runuser -u postgres -- pg_dump --format=custom "$DB" > "$dump")
    echo "dumped $DB to $dump ($(stat -c %s "$dump") bytes)"
    systemd-run --wait --collect --pipe --quiet --unit="$UNIT-migrate" \
        -p DynamicUser=yes -p User="$UNIT" -p Group="$UNIT" \
        -p EnvironmentFile="$ENV_DIR/migration.env" -p WorkingDirectory="$release" \
        -p NoNewPrivileges=true -p ProtectSystem=strict -p ProtectHome=true -p PrivateTmp=true \
        "$release/bin/feltprep-api" migrate || die "migration failed; the previous release is still serving"
    applied=$(runuser -u postgres -- psql -d "$DB" -Atc 'SELECT count(*) FROM app._sqlx_migrations WHERE success')
    expected=$(find "$release/migrations" -maxdepth 1 -type f -name '*.sql' | wc -l)
    (( applied >= expected )) || die "database records $applied migrations, release expects at least $expected"
    echo "migrations: $applied applied ($expected in release)"

    step "4. check the release as a candidate"
    # Ensure StateDirectory exists and examples are seeded on first bring-up before candidate check.
    first_boot=0
    if ! systemctl is-active --quiet "$UNIT.service"; then
        first_boot=1
    fi
    used=$(ss -ltnH | awk '{print $4}' | sed 's/.*://' | sort -u)
    candidate_port=
    for port in $(seq 4400 4499); do
        grep -qx "$port" <<<"$used" && continue
        grep -rqs "127.0.0.1:$port\b" /etc/caddy/sites && continue
        candidate_port=$port
        break
    done
    [[ -n $candidate_port ]] || die "no free candidate port in 4400-4499"

    # Candidate runs strictly read-only (FELTPREP_CANDIDATE=1) on an ephemeral loopback port
    # and never claims the live daemon's RuntimeDirectory or admin socket.
    sed -e "s|/srv/$SITE/current|$release|g" \
        -e "s|^Environment=FELTPREP_BIND=127.0.0.1:$PORT$|Environment=FELTPREP_BIND=127.0.0.1:$candidate_port\nEnvironment=FELTPREP_CANDIDATE=1|" \
        -e "/^RuntimeDirectory=/d" \
        -e "/^RuntimeDirectoryMode=/d" \
        -e "/^Environment=FELTPREP_ADMIN_SOCKET=/d" \
        -e "s|^SyslogIdentifier=.*|SyslogIdentifier=$candidate_unit|" \
        -e "s|^Restart=.*|Restart=no|" \
        "$release/deploy/$UNIT.service" > "$candidate_file"
    if ! (grep -q "^Environment=FELTPREP_BIND=127.0.0.1:$candidate_port$" "$candidate_file" &&
        grep -q '^Environment=FELTPREP_CANDIDATE=1$' "$candidate_file" &&
        ! grep -v '^[[:space:]]*#' "$candidate_file" | grep -q "/srv/$SITE/current\|127.0.0.1:$PORT\b"); then
        die "could not generate candidate unit from $release/deploy/$UNIT.service"
    fi
    systemctl daemon-reload
    systemctl start "$candidate_unit.service"
    healthy=
    for _ in $(seq 60); do
        if curl -fsS --max-time 5 "http://127.0.0.1:$candidate_port/healthz" 2>/dev/null | grep -q '"status":"ok"'; then
            healthy=1
            break
        fi
        systemctl is-active --quiet "$candidate_unit.service" || break
        sleep 1
    done
    if [[ -z $healthy ]]; then
        curl -sS --max-time 5 "http://127.0.0.1:$candidate_port/healthz" >&2 || true
        journalctl -u "$candidate_unit.service" -n 40 --no-pager >&2 || true
        die "candidate failed /healthz; the previous release is still serving"
    fi
    if (( !first_boot )); then
        if ! bash "$release/deploy/smoke.sh" --candidate --revision "$commit" "http://127.0.0.1:$candidate_port"; then
            journalctl -u "$candidate_unit.service" -n 40 --no-pager >&2 || true
            die "candidate failed smoke check; the previous release is still serving"
        fi
    else
        echo "first boot: candidate /healthz passed (featured examples will seed on first live start)"
    fi
    stop_candidate
    echo "candidate on port $candidate_port passed"

    step "5. switch current release (restart API only if backend changed)"
    unit_file=/etc/systemd/system/$UNIT.service
    restart_reason=
    api_pid=$(systemctl show -p MainPID --value "$UNIT.service" 2>/dev/null || echo 0)
    api_from=
    if [[ ! $api_pid =~ ^[1-9][0-9]*$ ]]; then
        restart_reason="service not running"
    else
        api_from=$(readlink "/proc/$api_pid/cwd" 2>/dev/null || true)
        if [[ -z $api_from || ! -f $api_from/bin/feltprep-api ]] ||
            ! cmp -s "$api_from/bin/feltprep-api" "$release/bin/feltprep-api"; then
            restart_reason="binary changed"
        elif ! diff -rq "$api_from/migrations" "$release/migrations" >/dev/null 2>&1; then
            restart_reason="migrations changed"
        elif ! diff -rq "$api_from/solutions/examples" "$release/solutions/examples" >/dev/null 2>&1; then
            restart_reason="featured examples changed"
        fi
    fi

    # Flip current before systemd-analyze verify so ExecStart=/srv/feltprep.com/current/bin/feltprep-api exists on first boot.
    ln -sfn "$release" "$RELEASES/current.next"
    mv -Tf "$RELEASES/current.next" "$RELEASES/current"

    if ! cmp -s "$release/deploy/$UNIT.service" "$unit_file"; then
        systemd-analyze verify "$release/deploy/$UNIT.service"
        install -m 0644 "$release/deploy/$UNIT.service" "$unit_file"
        systemctl daemon-reload
        echo "installed $unit_file"
        restart_reason=${restart_reason:-"unit changed"}
    fi
    systemctl enable --quiet "$UNIT.service"

    expected_api_rev=
    if [[ -n $restart_reason ]]; then
        echo "restarting $UNIT: $restart_reason"
        restart_started=$SECONDS
        systemctl restart "$UNIT.service"
        expected_api_rev=$commit
        api_from=$release
    else
        echo "UI-only deploy: $UNIT unchanged, left running from $api_from (active solves preserved)"
    fi

    step "6. verify live API on 127.0.0.1:$PORT"
    live=
    for _ in $(seq 60); do
        if curl -fsS --max-time 5 "http://127.0.0.1:$PORT/healthz" 2>/dev/null | grep -q '"status":"ok"'; then
            if [[ -z $expected_api_rev ]] ||
                curl -fsS --max-time 5 "http://127.0.0.1:$PORT/healthz" 2>/dev/null | grep -q "\"revision\":\"$expected_api_rev\""; then
                live=1
                break
            fi
        fi
        sleep 1
    done
    if [[ -z $live ]]; then
        journalctl -u "$UNIT.service" -n 40 --no-pager >&2 || true
        die "$UNIT is not answering healthy on 127.0.0.1:$PORT: fix forward in a new commit"
    fi
    if [[ -n $restart_reason ]]; then
        echo "restart: $UNIT answered in $((SECONDS - restart_started))s"
    fi
    if [[ -n $expected_api_rev ]]; then
        bash "$release/deploy/smoke.sh" --revision "$expected_api_rev" "http://127.0.0.1:$PORT" ||
            die "live loopback smoke failed: fix forward in a new commit"
    else
        bash "$release/deploy/smoke.sh" "http://127.0.0.1:$PORT" ||
            die "live loopback smoke failed: fix forward in a new commit"
    fi

    step "7. Caddy"
    fragment=$release/deploy/$SITE.caddy
    if cmp -s "$fragment" "/etc/caddy/sites/$SITE.caddy"; then
        echo "Caddy fragment is unchanged"
    else
        /usr/local/sbin/caddy-apply "$SITE" "$fragment"
    fi

    step "8. record and prune old releases"
    logger -t web-deploy "$SITE $commit live"
    if [[ -n $expected_api_rev ]]; then
        bash "$release/deploy/smoke.sh" --revision "$expected_api_rev" "https://$SITE"
    else
        bash "$release/deploy/smoke.sh" "https://$SITE"
    fi
    find "$RELEASES" -mindepth 1 -maxdepth 1 -type d -name '20*Z-*' -printf '%f\n' | sort -r | tail -n +6 |
        while read -r old; do
            [[ $RELEASES/$old == "$release" || $RELEASES/$old == "$api_from" ]] || rm -rf "${RELEASES:?}/$old"
        done
    systemctl --no-pager --lines=5 status "$UNIT.service" || true
    if [[ -S /run/feltprep-api/admin.sock ]]; then
        echo "== $SITE: aggregate counts"
        "$release/bin/feltprep-api" --counts --socket /run/feltprep-api/admin.sock || true
    fi
    ;;

*)
    die "usage: update.sh"
    ;;
esac
