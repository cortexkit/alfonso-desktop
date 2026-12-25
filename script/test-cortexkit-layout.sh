#!/bin/bash
# Put the rule in place after tracking the file to catch index-dependent checks.
set -euo pipefail
# A gate invoked from a hook must not pass the outer index into the fixture.
variables=$(git rev-parse --local-env-vars)
for variable in $variables; do unset "$variable"; done
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
mkdir "$dir/script"
cp "$(dirname "$0")/cortexkit-layout" "$dir/script/"
cd "$dir"
git init -q
bash script/cortexkit-layout
mkdir -p .agents/skills/x
touch .agents/skills/x/SKILL.md
git add .agents/skills/x/SKILL.md
bash script/cortexkit-layout
refuses() {
    local status=0 message
    message=$(bash script/cortexkit-layout 2>&1) || status=$?
    if [[ $status != 1 || $message != *"$1"* ]]; then
        echo "Expected $1 to fail the check, got $status: $message" >&2
        exit 1
    fi
}
echo '/.agents/' >.gitignore
refuses .agents/skills/x/SKILL.md
rm .gitignore
mkdir -p .cortexkit/skills/x
touch .cortexkit/skills/x/SKILL.md
git add .cortexkit/skills/x/SKILL.md
refuses .cortexkit/skills/x/SKILL.md
