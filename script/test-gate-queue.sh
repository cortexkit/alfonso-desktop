#!/bin/bash
# Run the real submission loops with local stand-ins. Only a job which never
# started may be submitted again, regardless of what the test output says.
set -euo pipefail
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
mkdir -p "$dir/script/release" "$dir/bin"
cp "$(dirname "$0")"/{gate,windows-graphics.py} "$dir/script/"
release_checks=()
for tool in "$(dirname "$0")"/release/{check,test}-*.py; do
    release_checks+=("script/release/${tool##*/}")
done
cd "$dir"
export PATH="$dir/bin:$PATH" TMPDIR="$dir"
for tool in bin/{git,cargo,sleep} script/{format-check,file-sizes,source-checks,cortexkit-layout,test-cortexkit-layout.sh,test-gate-output.sh,test-gate-queue.sh} script/release/test-{entitlements,macos-sign-notarize,package-archives,version,publish}.sh; do
    printf '#!/bin/bash\nexit 0\n' > "$tool"
    chmod +x "$tool"
done
# Every Python check of the releases, so that a new one needs no line here.
for tool in script/check-public-tree.py "${release_checks[@]}"; do
    printf 'raise SystemExit(0)\n' > "$tool"
done
cat >bin/cargo <<'CARGO'
#!/bin/bash
if [[ $1 == metadata ]]; then
    echo '{"packages":[{"id":"hal","name":"wgpu-hal"},{"id":"heap","name":"gpu-allocator"},{"id":"win","name":"windows"}],"resolve":{"nodes":[{"id":"hal","dependencies":["heap","win"]},{"id":"heap","dependencies":["win"]},{"id":"win","dependencies":[]}]}}'
fi
CARGO
cat >bin/ck <<'STUB'
#!/bin/bash
[[ $1 == motor && $2 == run ]] || exit 1
if [[ $3 == --platform ]]; then
    # SECONDS may advance while the checkout revision is verified.
    if [[ $5 != --queue-wait || ! $6 =~ ^[0-9]+$ || $6 -lt 5390 || $6 -gt 5400 ]]; then
        echo "$4 must keep its place for the full 90-minute queue budget" > "$4-error"
        exit 1
    fi
    if [[ $4 == macos && ( $7 != --timeout || $8 != 7200 || $9 != -- || ${10} != *'CARGO_BUILD_JOBS=2'*'bash script/gate-tests.sh --renderer'* ) ]]; then
        echo 'macOS needs a two-hour job that includes the PDF checks' > macos-error
        exit 1
    fi
    if [[ $4 == windows && ( $7 != --memory || $8 != 12 || $9 != --timeout || ${10} != 7200 || ${11} != -- || ${12} != 'export CARGO_BUILD_JOBS=3 && cargo clippy '*" && export CARGO_BUILD_JOBS=2 && { bash script/gate-tests.sh; } && { bash script/gate-tests.sh --renderer; }" ) ]]; then
        echo 'Windows needs an 8 GiB, two-hour job with one compiler for the tests and PDF checks' > windows-error
        exit 1
    fi
fi
if [[ $3 == --platform && $4 == "$LANE" ]]; then
    printf x >> attempts
    if [[ $REPEAT == yes || $(wc -c < attempts) -eq 1 ]]; then
        printf '%s\n' "$MESSAGE" >&2
        exit "$CODE"
    fi
fi
echo 'tests: 1 passed, 0 failed'
echo 'renderer tests: 3 passed, 0 failed'
STUB
chmod +x bin/ck

# A build server copies working files, but its Git index contains the last
# commit. A successful scan of that index would not cover uncommitted edits.
cat >bin/git <<'GIT'
#!/bin/bash
case "$1" in
    rev-parse) echo test-commit ;;
    status) printf '%s' "${TEST_STATUS:-}" ;;
    *) exit 1 ;;
esac
GIT
export CK_REMOTE_SOURCE_COMMIT=test-commit
if CK_REMOTE_SOURCE_CLEAN=0 bash script/gate --fast >log 2>&1; then
    echo 'The gate accepted a remote snapshot with uncommitted files.' >&2
    exit 1
fi
grep -Fq 'Commit the files on a private branch' log || { cat log >&2; exit 1; }
export CK_REMOTE_SOURCE_CLEAN=1
if CK_REMOTE_SOURCE_COMMIT=other bash script/gate --fast >log 2>&1; then exit 1; fi
grep -Fq 'differs from its commit' log
for changed in ' M script/gate' 'M  script/gate' '?? new-file'; do
    if TEST_STATUS="$changed" bash script/gate --fast >log 2>&1; then exit 1; fi
    grep -Fq 'must match the commit' log
done
bash script/gate --fast >log 2>&1 || { cat log >&2; exit 1; }
grep -Fq 'fast checks passed' log
echo 'Remote source: rejected uncommitted changes and accepted a clean snapshot'

# These local stand-ins exercise the normal submission path.
unset CK_REMOTE_SOURCE_CLEAN CK_REMOTE_SOURCE_COMMIT

check() {
    local status=0
    : >attempts
    CODE=$1 MESSAGE=$2 REPEAT=$3 bash script/gate >log 2>&1 || status=$?
    for problem in macos-error windows-error; do
        if [[ -f $problem ]]; then
            printf '%s\n' "$(<"$problem")" >&2
            exit 1
        fi
    done
    if [[ $(wc -c < attempts) -ne $4 || $status -ne $5 ]]; then
        cat log >&2
        printf '%s: exit %s, expected %s attempts and gate exit %s, got %s attempts and %s\n' \
            "$LANE" "$1" "$4" "$5" "$(wc -c < attempts)" "$status" >&2
        exit 1
    fi
}

export LANE
refusal='ck motor run: refused before start: runner_full: hosted_capacity; queue wait expired'
for LANE in windows macos; do
    check 200 "$refusal" no 2 0
    check 200 "$refusal" yes 3 1
    check 200 'ck motor run: refused before start: queue_wait_exceeded' no 2 0
    check 200 'ck motor run: refused before start: transfer_interrupted' no 2 0
    check 200 'the test itself exited 200' no 1 1
    for code in 1 101 201 202 203 204; do
        check "$code" 'ck motor run: refused before start: queue_wait_exceeded' no 1 1
    done
done
echo 'Windows and macOS: pre-start retry, cap and execution failure checks passed'
