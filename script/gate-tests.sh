#!/bin/bash
# Runs on the build server. The gate reads the totals from the lane's output.
# --no-fail-fast: a lane can wait an hour for a server, so one run tells every
# failure, not only those of the first test program that has one.
set -uo pipefail
label=tests
log=gate-tests.log
minimum=1
note=''
case ${1:-} in
    '') run() { cargo test --locked --no-fail-fast; } ;;
    --release)
        label='release tests'
        log=gate-release.log
        # Keep the failing assertions, not only the names of failed tests.
        run() { cargo test --locked --no-fail-fast --release; } ;;
    --without-app)
        note='; app tests not run: no graphics device'
        run() { cargo test --locked --no-fail-fast --workspace --exclude alfonso-desktop --exclude alfonso-program --exclude 'alfonso-ui-*'; } ;;
    --renderer)
        label='renderer tests'
        log=gate-renderer.log
        # Require at least the long, damaged and stalled cases.
        minimum=3
        run() {
            cargo build --locked -p alfonso-pdf-renderer --bin alfonso-desktop-pdf &&
            cargo build --locked -p alfonso-pdf-client --features test-support --bin alfonso-pdf-fake-renderer &&
            cargo test --locked -p alfonso-desktop --lib -- --ignored panes::pdf::tests::real_renderer
        } ;;
    *) exit 2 ;;
esac

# Stream both channels before the runner can discard the workspace. With
# pipefail a successful tee cannot hide a build or test failure.
run 2>&1 | tee "$log"
status=$?
awk -v label="$label" -v note="$note" -v minimum="$minimum" '
    /^test result:/ { passed += $4; failed += $6 }
    END {
        printf "%s: %d passed, %d failed%s\n", label, passed, failed, note
        exit (passed < minimum || failed != 0)
    }' "$log" || exit 1
(( status == 0 )) || exit "$status"
if [[ ${1:-} == --without-app ]]; then
    cargo test --locked -p alfonso-desktop -p alfonso-program -p 'alfonso-ui-*' --no-run
fi
