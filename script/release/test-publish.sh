#!/usr/bin/env bash
# Runs script/release/publish.sh against a stand-in for GitHub: a rehearsal
# never makes anything public and leaves nothing behind, a wrong file stops
# it, and a version becomes public only with all its files.
# Keep this test compatible with macOS's Bash 3.2.
set -euo pipefail

real=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/script/release" "$work/.cortexkit/release-notes" "$work/dist" "$work/releases"
cp "$real/publish.sh" "$real/check-finished.sh" "$work/script/release/"
echo 'What it brings. See https://docs.cortexkit.io/alfonso' > "$work/.cortexkit/release-notes/v9.9.9.md"
cd "$work/dist"
for platform in darwin-arm64 linux-x64 linux-arm64 windows-x64 windows-arm64; do
    for product in alfonso-desktop alfonso-setup; do
        echo "$product $platform" > "$product-$platform.zip"
        shasum -a 256 "$product-$platform.zip" > "$product-$platform.zip.sha256"
    done
    echo 1.2.3 > "setup-ck-$platform.txt"
done
intel=alfonso-desktop-darwin-x64.zip
intel_setup=alfonso-setup-darwin-x64.zip
decision=setup-availability-darwin-x64.txt
echo 'Intel update' > "$intel"
shasum -a 256 "$intel" > "$intel.sha256"
echo false > "$decision"
echo 2.34 > glibc-linux-x64.txt
echo 2.35 > glibc-linux-arm64.txt

# Releases are folders, with a file `draft` in each that isn't public.
cat > "$work/bin/gh" <<'END'
#!/usr/bin/env bash
set -euo pipefail
if [[ "$1" == api ]]; then
    case "$*" in
        *'release.yml/runs?head_sha=0123456789abcdef&event=push&status=success'*'release/v9.9.9'*) echo 17 ;;
        *'runs/17/jobs?'*'Start the finished Intel Mac package'*'conclusion == "success"'*)
            if [[ "${INTEL_START:-green}" == green ]]; then echo 18; fi ;;
        *'runs/17/jobs?'*'Check the finished packages together'*'conclusion == "success"'*)
            if [[ "${CANDIDATE:-green}" == green ]]; then echo 19; fi ;;
        *) echo "unexpected API call: $*" >&2; exit 1 ;;
    esac
    exit 0
fi
echo "$*" >> "$RELEASES.log"
action=$2 name=$3
shift 3
case "$action" in
    create)
        mkdir "$RELEASES/$name"
        for one in "$@"; do case "$one" in alfonso-*) cp "$one" "$RELEASES/$name/" ;; esac; done
        case " $* " in *" --draft "*) touch "$RELEASES/$name.draft" ;; esac
        [ -z "${SPOIL:-}" ] || echo spoilt > "$RELEASES/$name/$SPOIL" ;;
    view) test -d "$RELEASES/$name"; if [ -e "$RELEASES/$name.draft" ]; then echo true; else echo false; fi ;;
    download) for last; do :; done; cp "$RELEASES/$name/"* "$last/" ;;
    upload) for one in "$@"; do case "$one" in alfonso-*) cp "$one" "$RELEASES/$name/" ;; esac; done ;;
    edit) case " $* " in *" --draft=false "*) rm "$RELEASES/$name.draft" ;; esac ;;
    delete) rm -r "$RELEASES/$name" "$RELEASES/$name.draft" ;;
esac
END
printf '#!/usr/bin/env bash\necho "${PAGE:-200}"\n' > "$work/bin/curl"
chmod +x "$work/bin/gh" "$work/bin/curl"
export RELEASES="$work/releases" PATH="$work/bin:$PATH" GITHUB_REPOSITORY=example/app GITHUB_SHA=0123456789abcdef
publish() { bash "$work/script/release/publish.sh" "$@" > "$work/out" 2>&1; }
fail() { echo "$1" >&2; cat "$work/out" >&2; exit 1; }

# Even a green workflow is not enough without the jobs that checked its ZIPs.
export GITHUB_OUTPUT="$work/outputs" GITHUB_STEP_SUMMARY="$work/summary"
candidate() { bash "$real/find-candidate.sh" v9.9.9 > "$work/out" 2>&1; }
if INTEL_START=skipped candidate; then fail 'selected a run without the Intel start'; fi
if CANDIDATE=failed candidate; then fail 'selected a run without the archive license check'; fi
[[ ! -e "$GITHUB_OUTPUT" ]] || fail 'an unchecked run was offered for download'
candidate || fail 'a run with checked packages did not pass'
[[ $(<"$GITHUB_OUTPUT") == run=17 ]] || fail 'publication did not select the checked run'

# No draft for a missing installer, changed checksum or different versions of
# the CortexKit command line tool in the installers.
setup=alfonso-setup-darwin-arm64.zip
mv "$setup" aside
if publish v9.9.9; then fail 'a missing installer passed'; fi
mv aside "$setup"
mv "$setup.sha256" aside
echo bad > "$setup.sha256"
if publish v9.9.9; then fail 'a changed installer checksum passed'; fi
mv aside "$setup.sha256"
echo 1.2.4 > setup-ck-linux-arm64.txt
if publish v9.9.9; then fail 'different bootstrap versions passed'; fi
echo 1.2.3 > setup-ck-linux-arm64.txt
mv "$intel" aside
if publish v9.9.9; then fail 'the missing Intel update passed'; fi
mv aside "$intel"
rm "$decision"
if publish v9.9.9; then fail 'the missing Intel Setup decision passed'; fi
echo true > "$decision"
if publish v9.9.9; then fail 'the missing Intel installer passed when required'; fi
echo 'Intel installer' > "$intel_setup"
shasum -a 256 "$intel_setup" > "$intel_setup.sha256"
echo 1.2.4 > setup-ck-darwin-x64.txt
if publish v9.9.9; then fail 'the different Intel bootstrap version passed'; fi
echo 1.2.3 > setup-ck-darwin-x64.txt
echo false > "$decision"
if publish v9.9.9; then fail 'an unexpected Intel installer passed'; fi
[[ ! -e "$RELEASES.log" ]] || fail 'an incomplete set reached GitHub'

# When the signed index has an Intel ck, both Intel products go in the draft.
echo true > "$decision"
publish v9.9.9 --rehearse || fail 'the rehearsal with Intel Setup failed'
grep -q 'with 24 files' "$work/out" || fail 'the rehearsal omitted Intel Setup'
[ -z "$(ls "$RELEASES")" ] || fail 'the rehearsal with Intel Setup left something behind'
echo false > "$decision"
rm "$intel_setup" "$intel_setup.sha256" setup-ck-darwin-x64.txt

# A rehearsal, also before the docs are online: nothing is left, nothing was public.
PAGE=404 publish v9.9.9 --rehearse || fail 'the rehearsal failed'
grep -q 'https://docs.cortexkit.io/alfonso answers 404' "$work/out" || fail 'it did not name the missing page'
[ -z "$(ls "$RELEASES")" ] || fail 'the rehearsal left something behind'
! grep -q -- '--draft=false' "$RELEASES.log" || fail 'the rehearsal published'

# A file that arrives changed stops it, and the draft goes all the same.
if SPOIL=alfonso-desktop-linux-x64.zip publish v9.9.9 --rehearse; then fail 'a changed file passed'; fi
[ -z "$(ls "$RELEASES")" ] || fail 'the failed rehearsal left something behind'

# The version itself waits for its docs and a comparison of both products.
if PAGE=404 publish v9.9.9; then fail 'it published before its docs were online'; fi
[ -z "$(ls "$RELEASES")" ] || fail 'a refused version left something behind'
if SPOIL="$setup" publish v9.9.9; then fail 'a changed installer was published'; fi
[[ -f "$RELEASES/v9.9.9.draft" ]] || fail 'the damaged version was not kept private'
publish v9.9.9 || fail 'publishing failed'
[ "$(ls "$RELEASES/v9.9.9" | wc -l | tr -d ' ')" = 22 ] && [ ! -e "$RELEASES/v9.9.9.draft" ] || fail 'the version is not whole and public'
for file in alfonso-*.zip alfonso-*.zip.sha256; do cmp "$file" "$RELEASES/v9.9.9/$file"; done
grep -q 'needs glibc 2.35 or newer' notes.md || fail 'the text names the wrong glibc'
if publish v9.9.9; then fail 'it overwrote a published version'; fi
if publish v9.9.8; then fail 'a version without its text passed'; fi
echo 'publish.sh: ok'
