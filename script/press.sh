#!/usr/bin/env bash
# Presses and types in the chat pane with no window, and draws what came of
# it, for looking at what a handler does:
#
#   script/press.sh
#
# Each run starts from a scene of one chat pane alone, plays a script of
# input (`script/input/*.json`), and writes the pane as it stands at the
# end into out/press-<name>.png.
set -uo pipefail
cd "$(dirname "$0")/.."

app() {
    cargo run --locked --quiet --bin alfonso-desktop -- "$@"
}
mkdir -p out
failed=0
# name, scene, script
run() {
    if app --sample --scene "$2" --size 838x900 --script "script/input/$3.json" \
        --settle --snap "out/press-$1.png" --crop pane-2 >"out/press-$1.log" 2>&1; then
        echo "drew out/press-$1.png"
    else
        echo "FAILED $1:"
        tail -20 "out/press-$1.log"
        failed=1
    fi
}
# A press on a stretch's line opens the stretch under it.
run stretch alone-activity open-stretch
# A press on a level's stop shows the chat at that level.
run level alone-work pick-conversation
# A press on thinking kept to three lines shows it whole.
run thinking alone-work open-thinking
# The box takes what is typed, grows with it, and Send darkens.
run typed alone-work type-words
exit "$failed"
