#!/usr/bin/env bash
# Builds the release program, its PDF reader (and the page view and desktop
# bus helpers on Linux, the drag carrier and Dock plug-in on macOS) and copies them to out/, for running them
# from there:
#
#   script/binary.sh
#
# They go beside the program: it looks for the PDF reader there, and
# script/bundle.sh takes the PDF reader, drag carrier and Dock plug-in from there.
# A build server keeps its build output outside this folder, so the program
# is looked up where Cargo says it put it.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --locked --release --bin alfonso-desktop --message-format=short 2>&1 |
    grep -vE '^\s*(Compiling|Downloaded|Downloading|Checking|Fresh|Locking|Updating) ' | tail -60
target=$(cargo metadata --locked --format-version 1 --no-deps |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')
mkdir -p out
cp "$target/release/alfonso-desktop" out/alfonso-desktop
ls -l out/alfonso-desktop
cargo build --locked --release -p alfonso-pdf-renderer --bin alfonso-desktop-pdf
cp "$target/release/alfonso-desktop-pdf" out/alfonso-desktop-pdf
ls -l out/alfonso-desktop-pdf
if [ "$(uname -s)" = Linux ]; then
    cargo build --locked --release -p alfonso-page-view --bin alfonso-desktop-page-view
    cp "$target/release/alfonso-desktop-page-view" out/alfonso-desktop-page-view
    ls -l out/alfonso-desktop-page-view
    cargo build --locked --release -p alfonso-bus-helper --bin alfonso-desktop-bus
    cp "$target/release/alfonso-desktop-bus" out/alfonso-desktop-bus
    ls -l out/alfonso-desktop-bus
elif [ "$(uname -s)" = Darwin ]; then
    cargo build --locked --release -p alfonso-drag-carrier --bin alfonso-desktop-drag
    cp "$target/release/alfonso-desktop-drag" out/alfonso-desktop-drag
    ls -l out/alfonso-desktop-drag
    cargo build --locked --release -p alfonso-dock-tile
    cp "$target/release/libalfonso_dock_tile.dylib" out/libalfonso_dock_tile.dylib
    ls -l out/libalfonso_dock_tile.dylib
fi
