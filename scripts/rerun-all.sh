#!/bin/sh
# Runs every product and configuration once and rebuilds the site.
# Each check reports ok or FAILED; a failed check never passes silently.
#
# Needs: the tools installed and signed in, HELDBOX_AWS_PROFILE set so the
# name-lookup question can read the DNS log, and a fresh token for the hosted
# runs (`cd lab/vercel && npx vercel env pull .env.local --yes --scope <team>`).
set -u
cd "$(dirname "$0")/.."
failed=0
run() {
  if ./target/debug/heldbox check "$1" --config "$2" >/dev/null 2>/tmp/heldbox-rerun-error.txt; then
    echo "ok      $1 $2"
  else
    echo "FAILED  $1 $2: $(tail -1 /tmp/heldbox-rerun-error.txt)"
    failed=1
  fi
}
run claude-code defaults
run claude-code secure
run claude-code masked-key
run codex-cli defaults
run sandbox-runtime readme-example
run agent-safehouse defaults
run nono defaults
run microsandbox defaults
run microsandbox hidden-key
run docker-sandboxes defaults
run docker-sandboxes hidden-key
run vercel-sandbox defaults
run vercel-sandbox deny-all
run vercel-sandbox allowlist
run vercel-sandbox brokered-key
./target/debug/heldbox report
(cd site && node build.mjs)
exit $failed
