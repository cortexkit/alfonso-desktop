#!/usr/bin/env bash
# Builds the app, and the PDF reader it starts, and draws pictures of it with
# no window, for looking at a change:
#
#   script/try.sh [WIDTHxHEIGHT] [scene ...]
#
# Each scene (see SCENES in src/main.rs) is drawn from the design sample into
# out/<scene>.png. With no scene named, every scene is drawn. A scene
# written `<scene>:kit` is drawn with Rune kit's own title bar and rail, into
# out/<scene>-kit.png. A scene written `<scene>:recorded` shows chat pages
# of your own, saved in out/recorded or in the folder $RECORDED names, and
# is drawn into out/<scene>-recorded.png. Keep such pages and pictures in
# a git-ignored folder such as out/.
# The context-menu scenes right-click the target in the sample window, and
# the `-hover` scenes put the pointer on it, and the `pane-cache-history-`
# scenes scroll back through a chat's requests, each by its script in
# script/input.
# Compiler output is cut down to the errors and
# warnings of this crate. The script fails if the build or any picture does.
set -uo pipefail
cd "$(dirname "$0")/.."

size="1440x900"
if [[ "${1:-}" =~ ^[0-9]+x[0-9]+$ ]]; then
    size="$1"
    shift
fi

cargo build --locked --bin alfonso-desktop --message-format=short 2>&1 | grep -vE '^\s*(Compiling|Downloaded|Downloading|Checking|Fresh|Locking|Updating) ' | tail -80
status=${PIPESTATUS[0]}
if [[ $status -eq 0 ]]; then
    # The app starts its PDF reader from beside its own executable, so a scene
    # that shows a PDF needs the reader from this checkout built there too.
    cargo build --locked -p alfonso-pdf-renderer --bin alfonso-desktop-pdf --message-format=short 2>&1 | grep -vE '^\s*(Compiling|Downloaded|Downloading|Checking|Fresh|Locking|Updating) ' | tail -80
    status=${PIPESTATUS[0]}
fi
if [[ $status -ne 0 ]]; then
    echo "BUILD FAILED ($status)"
    exit "$status"
fi

# Through Cargo, which knows where the program was built: a build server
# keeps its build output outside this folder.
app() {
    cargo run --locked --quiet --bin alfonso-desktop -- "$@"
}
mkdir -p out
scenes=("$@")
if [[ ${#scenes[@]} -eq 0 ]]; then
    while IFS= read -r scene; do scenes+=("$scene"); done < <(app --sample --list-scenes)
fi
failed=0
for named in "${scenes[@]}"; do
    scene="${named%:*}"
    flags=(--sample)
    name="$scene"
    if [[ "$named" == *:kit ]]; then
        flags+=(--frame-kit)
        name="$scene-kit"
    elif [[ "$named" == *:recorded ]]; then
        flags+=(--recorded "${RECORDED:-out/recorded}")
        name="$scene-recorded"
    fi
    if [[ "$scene" == context-corner ]]; then
        width=${size%x*}
        height=${size#*x}
        printf '[{"t":0.4,"type":"secondary-click","x":%d,"y":%d},{"t":0.8,"type":"mark","name":"end"}]\n' \
            "$((width - 15))" "$((height - 40))" >out/context-corner.json
        flags+=(--script out/context-corner.json)
    elif [[ -f "script/input/${scene%-long}.json" && ( "$scene" == context-* || "$scene" == *-hover || "$scene" == pane-cache-history-* || "$scene" == ask-file-menu ) ]]; then
        flags+=(--script "script/input/${scene%-long}.json")
    fi
    # `--settle`: a pane learns its width from its first frame and lays its
    # chat out for it on the next, so the picture waits for that.
    if app "${flags[@]}" --scene "$scene" --size "$size" --settle --snap "out/$name.png" >"out/$name.log" 2>&1; then
        echo "drew out/$name.png"
    else
        echo "FAILED $named:"
        tail -20 "out/$name.log"
        failed=1
    fi
done
exit "$failed"
