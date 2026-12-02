#!/usr/bin/env bash
# Put FeltPrep's Stripe settings into the server's api.env and restart feltprep-api.
# Run from the repo root on the Mac:
#   deploy/set-stripe-keys.sh            # production (root@ubuntu-vm)
#   deploy/set-stripe-keys.sh --remove   # take the Stripe lines out again (billing off)
#
# Asks, hidden, for the server key (restricted rk_ preferred: Checkout Sessions, Customers and
# Customer portal, all write) and the signing secret of the Dashboard webhook endpoint for
# https://feltprep.com/api/v1/billing/webhook; then, in the clear, for the monthly and annual
# price ids (not secrets). Replaces the STRIPE_* lines in /etc/web-apps/feltprep/api.env, keeping
# a dated backup beside it, under with-deploy-lock. Keys never appear in a command line.
set -Eeuo pipefail
cd "$(dirname "$0")/.."

host=${DEPLOY_HOST:-root@ubuntu-vm}

if [[ "${1:-}" == --remove ]]; then
	lines=''
else
	read -rsp 'Stripe server key (rk_live_… or sk_live_…; test keys work too): ' key; echo
	[[ "$key" =~ ^(rk|sk)_(live|test)_[0-9A-Za-z]+$ ]] || { echo 'That does not look like a Stripe server key.' >&2; exit 1; }
	read -rsp 'Webhook signing secret (whsec_…): ' whsec; echo
	[[ "$whsec" =~ ^whsec_[0-9A-Za-z]+$ ]] || { echo 'That does not look like a webhook signing secret.' >&2; exit 1; }
	read -rp 'Monthly price id (price_…): ' monthly
	[[ "$monthly" =~ ^price_[0-9A-Za-z]+$ ]] || { echo 'That does not look like a price id.' >&2; exit 1; }
	read -rp 'Annual price id (price_…): ' annual
	[[ "$annual" =~ ^price_[0-9A-Za-z]+$ ]] || { echo 'That does not look like a price id.' >&2; exit 1; }
	lines=$(printf 'STRIPE_SECRET_KEY=%s\nSTRIPE_WEBHOOK_SECRET=%s\nSTRIPE_PRICE_ID_MONTHLY=%s\nSTRIPE_PRICE_ID_ANNUAL=%s\n' \
		"$key" "$whsec" "$monthly" "$annual")
	unset key whsec
fi

printf '%s\n' "$lines" | ssh "$host" '/usr/local/sbin/with-deploy-lock bash -c '\''set -Eeuo pipefail
umask 077
env=/etc/web-apps/feltprep/api.env
[[ -f "$env" ]] || { echo "missing $env" >&2; exit 1; }
cp -p "$env" "$env.bak-$(date -u +%Y%m%dT%H%M%SZ)"
tmp=$(mktemp)
trap "rm -f \"\$tmp\"" EXIT
rc=0
grep -v -E "^(STRIPE_SECRET_KEY|STRIPE_WEBHOOK_SECRET|STRIPE_PRICE_ID_MONTHLY|STRIPE_PRICE_ID_ANNUAL)=" "$env" > "$tmp" || rc=$?
(( rc <= 1 )) || exit "$rc"
rc=0
grep -v "^$" >> "$tmp" || rc=$?
(( rc <= 1 )) || exit "$rc"
chown --reference="$env" "$tmp"
chmod --reference="$env" "$tmp"
mv "$tmp" "$env"
systemctl restart feltprep-api
systemctl is-active --quiet feltprep-api
echo "Stripe settings updated; feltprep-api restarted"'\'''
echo 'Send a test event from the Dashboard webhook page, then check https://feltprep.com/pricing.'
