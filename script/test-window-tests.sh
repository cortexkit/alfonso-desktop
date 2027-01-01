#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/lists" "$work/mac"
export WINDOW_TEST_LOG="$work/cargo.log"
export PATH="$work/bin:$PATH"
cat >"$work/bin/cargo" <<'EOF'
#!/bin/bash
printf '%s\n' "$*" >>"$WINDOW_TEST_LOG"
if [[ " $* " == *' --list '* ]]; then
    case " $* " in
        *' -p alfonso-program '*) echo 'program_test: test' ;;
        *' -p alfonso-ui-'*) echo 'area_test: test' ;;
        *) echo 'window_test: test' ;;
    esac
fi
EOF
chmod +x "$work/bin/cargo"

# A line that starts with `!` never ends the script, so this is a function.
no_window_tests() {
    if grep -- '-p alfonso-desktop' "$WINDOW_TEST_LOG"; then
        echo 'the program part builds the window tests' >&2
        exit 1
    fi
}

script/window-tests --part 6
[[ $(wc -l <"$WINDOW_TEST_LOG") -eq 1 ]]
grep -q -- '-p alfonso-program' "$WINDOW_TEST_LOG"
no_window_tests

: >"$WINDOW_TEST_LOG"
script/window-tests --list 6 "$work/lists"
grep -qx 'alfonso-program program_test: test' "$work/lists/6.chosen"
no_window_tests

# Part 5 must still run the remaining window tests, not an empty filter.
: >"$WINDOW_TEST_LOG"
script/window-tests --list 5 "$work/lists"
grep -q -- '--skip screen_tests::' "$WINDOW_TEST_LOG"
grep -qx 'window_test: test' "$work/lists/5.chosen"

ALFONSO_TESTS=none script/window-tests --list 2-5 "$work/mac"
grep -qx 'alfonso-program: left out' "$work/mac/2-5.built"
ALFONSO_TESTS=none script/window-tests --list 1-5 "$work/mac"
grep -qx 'alfonso-program: left out' "$work/mac/1-5.built"

# The split Intel parts still mark the separately compiled page and program
# crates as left out, since those tests don't fit on the Mac runners.
ALFONSO_TESTS=none script/window-tests --list 2-3 "$work/mac"
ALFONSO_TESTS=none script/window-tests --list 1-3 "$work/mac"
ALFONSO_TESTS=none script/window-tests --list 4-5 "$work/mac"
grep -qx 'alfonso-program: left out' "$work/mac/2-3.built"
grep -qx 'alfonso-program: left out' "$work/mac/1-3.built"
if grep -q 'left out' "$work/mac/4-5.built"; then
    echo 'Intel parts did not leave out the above-window crates exactly once' >&2
    exit 1
fi

for folder in crates/ui-*/; do
    crate="alfonso-${folder#crates/}"
    crate=${crate%/}
    echo "$crate area_test: test" | tee -a "$work/lists/3.built" >>"$work/lists/3.chosen"
done
script/window-tests --check "$work/lists"
mv "$work/lists/6.built" "$work/6.built"
mv "$work/lists/6.chosen" "$work/6.chosen"
if script/window-tests --check "$work/lists" >"$work/check.log" 2>&1; then
    echo 'coverage check accepted a missing program part' >&2
    exit 1
fi
grep -q 'no part runs the tests of alfonso-program' "$work/check.log"
mv "$work/6.built" "$work/lists/6.built"
mv "$work/6.chosen" "$work/lists/6.chosen"

# A built test missing from all chosen lists must fail the coverage check.
echo 'lost_test: test' >>"$work/lists/5.built"
if script/window-tests --check "$work/lists" >"$work/check.log" 2>&1; then
    echo 'coverage check accepted an unassigned test' >&2
    exit 1
fi
grep -q 'lost_test: test' "$work/check.log"
echo 'window-tests script checks passed'
