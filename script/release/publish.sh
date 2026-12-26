#!/usr/bin/env bash
# Publishes the finished files in the current folder as version $1 (vX.Y.Z),
# or with --rehearse does everything a version's tag does and stops before
# anything is public: it makes the full draft, compares every file on it with
# the one here, and deletes it again.
#
#   publish.sh v0.2.2 [--rehearse]     with GITHUB_REPOSITORY and GITHUB_SHA set
set -euo pipefail

version=$1
rehearse=${2:-}
scripts=$(cd "$(dirname "$0")" && pwd)
repo=$GITHUB_REPOSITORY

checked=$(bash "$scripts/check-finished.sh" .)
assets=()
while IFS= read -r file; do assets+=("$file"); done <<< "$checked"
[[ ${#assets[@]} == 20 ]] || { echo 'Expected ten archives and their checksums' >&2; exit 1; }
floor=$(sort -V glibc-linux-x64.txt glibc-linux-arm64.txt | tail -n 1)

# What the version brings, written by hand, then what each system's files are.
# A version without its text isn't released.
text="$scripts/../../.cortexkit/release-notes/$version.md"
test -s "$text" || { echo "$version has no text in .cortexkit/release-notes" >&2; exit 1; }
# Its links lead to pages that must be online already. A rehearsal can come
# before them, so there it is only said.
grep -o 'https://docs.cortexkit.io/[^)]*' "$text" | sort -u | while read -r page; do
    code=$(curl --silent --location --output /dev/null --write-out '%{http_code}' "$page")
    [[ "$code" == 200 ]] && continue
    echo "$page answers $code" >&2
    [[ "$rehearse" == --rehearse ]] || exit 1
done
cp "$text" notes.md
cat >> notes.md <<END

## The files

- macOS: Developer ID signed, notarized and stapled.
- Linux: needs glibc $floor or newer, as in Ubuntu 22.04, Debian 12 and Red Hat Enterprise Linux 9, or later ones.
- Windows: Alfonso and Alfonso Setup are unsigned. CortexKit does not yet have a Windows code-signing certificate.
END

compare_files() (
    back=$(mktemp -d)
    trap 'rm -rf -- "$back"' EXIT
    gh release download "$1" --repo "$repo" --dir "$back"
    [[ $(find "$back" -type f | wc -l) -eq ${#assets[@]} ]] || {
        echo "The draft doesn't hold ${#assets[@]} files" >&2
        exit 1
    }
    for file in "${assets[@]}"; do cmp "$file" "$back/$file"; done
)

if [[ "$rehearse" == --rehearse ]]; then
    # Under a name of its own, so that it can never be taken for the version.
    # GitHub makes no tag for a draft.
    name="rehearsal-$version-${GITHUB_SHA:0:10}"
    trap 'gh release delete "$name" --repo "$repo" --yes' EXIT
    gh release create "$name" "${assets[@]}" --repo "$repo" --draft \
        --target "$GITHUB_SHA" --title "Rehearsal of Alfonso ${version#v}" --notes-file notes.md
    [[ $(gh release view "$name" --repo "$repo" --json isDraft --jq .isDraft) == true ]] || {
        echo "The rehearsal is no draft" >&2
        exit 1
    }
    compare_files "$name"
    echo "Rehearsed: a draft of $version with ${#assets[@]} files, each the one that was tested. It is deleted again."
    exit 0
fi

# The release stays a draft until all its files are attached.
if draft=$(gh release view "$version" --repo "$repo" --json isDraft --jq .isDraft 2>/dev/null); then
    if [[ "$draft" != true ]]; then
        echo 'Refusing to overwrite an already published release.' >&2
        exit 1
    fi
    gh release upload "$version" "${assets[@]}" --repo "$repo" --clobber
    gh release edit "$version" --repo "$repo" --notes-file notes.md
else
    gh release create "$version" "${assets[@]}" --repo "$repo" \
        --verify-tag --draft --title "Alfonso ${version#v}" --notes-file notes.md
fi
compare_files "$version"
gh release edit "$version" --repo "$repo" --draft=false
