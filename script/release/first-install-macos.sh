#!/usr/bin/env bash
# Use Python for the bidirectional JSON stream and its deadlines.
set -euo pipefail
scripts=$(cd "$(dirname "$0")" && pwd)
exec python3 -Bu "$scripts/first-install-macos.py" "$@"
