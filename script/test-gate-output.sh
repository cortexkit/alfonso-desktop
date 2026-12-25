#!/bin/bash
# The runner can stop a job before Cargo exits. A completed test must already
# be in the lane's output by then, not just in a file on the build server.
set -euo pipefail
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cp "$(dirname "$0")/gate-tests.sh" "$dir/"
cd "$dir"
cat >cargo <<'TEST'
#!/bin/bash
[[ $1 == build ]] && exit 0
[[ $* == *--no-run ]] && exit "${COMPILE_STATUS:-0}"
echo 'test window ... ok' >&2
if [[ -p finish ]]; then read -r _ <finish; fi
echo "test result: ok. ${COUNT:-3} passed; 0 failed; 0 ignored"
exit "${STATUS:-0}"
TEST
chmod +x cargo
export PATH="$dir:$PATH"

mkfifo finish
# Hold the read end too, so releasing Cargo cannot hang if the lane failed
# before it invoked our stand-in.
exec 4<>finish
exec 3< <(bash gate-tests.sh && echo 'lane passed')
first=''
read -r -t 5 first <&3 || true
echo 'finish' >&4
rest=$(cat <&3)
exec 4>&-
rm finish
[[ $first == 'test window ... ok' ]] || { echo 'Test output was held until Cargo exited.' >&2; exit 1; }
[[ $rest == *'tests: 3 passed, 0 failed'*'lane passed' ]]

# A successful copy or an earlier passing binary must not hide a later error.
if STATUS=1 bash gate-tests.sh; then exit 1; fi
if COMPILE_STATUS=1 bash gate-tests.sh --without-app; then exit 1; fi
if COUNT=2 bash gate-tests.sh --renderer; then exit 1; fi
[[ $(bash gate-tests.sh --renderer) == *'renderer tests: 3 passed, 0 failed' ]]
[[ $(bash gate-tests.sh --without-app) == *'tests: 3 passed, 0 failed; app tests not run: no graphics device' ]]
