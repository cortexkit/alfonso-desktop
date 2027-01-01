# Shared checks for the finished package before running anything it contains.
check_macos_drag_carrier() {
    local app=$1 bundle_id=$2 app_details=$3 helper details directory team
    local flags=' flags=(0x[[:xdigit:]]+)\('
    helper="$app/Contents/Helpers/alfonso-desktop-drag"
    [[ -f "$helper" && -x "$helper" ]] || { echo 'The bundle lacks the drag carrier in Contents/Helpers' >&2; return 1; }
    details=$(codesign -dv --verbose=4 "$helper" 2>&1) || { echo 'Could not read the drag carrier signature' >&2; return 1; }
    directory=$(awk '/^CodeDirectory / { print; exit }' <<< "$details")
    [[ "$directory" =~ $flags ]] && (( BASH_REMATCH[1] & 0x10000 )) ||
        { echo 'The drag carrier signature does not enable hardened runtime' >&2; return 1; }
    grep -Fxq "Identifier=$bundle_id.drag-carrier" <<< "$details" ||
        { echo "The drag carrier signature must identify $bundle_id.drag-carrier" >&2; return 1; }
    team=$(awk '/^TeamIdentifier=/ { print; exit }' <<< "$app_details")
    [[ -n "$team" ]] && grep -Fxq "$team" <<< "$details" ||
        { echo 'The drag carrier is not signed for the same team as the app' >&2; return 1; }
    codesign -d --entitlements :- "$helper" 2>/dev/null | python3 -c '
import plistlib, sys
data = sys.stdin.buffer.read()
sys.exit(1 if data.strip() and plistlib.loads(data) else 0)
' || { echo 'The drag carrier must claim no entitlements' >&2; return 1; }
}

check_macos_package() {
    local dist=$1 work=$2 archive=$3 name=$4 version=$5 assess=$6
    local app="$work/$name.app"
    echo "Checking $archive"
    (cd "$dist" && shasum -a 256 "$archive" | cmp - "$archive.sha256") || return
    ditto -x -k "$dist/$archive" "$work" || return
    python3 "$scripts/check-macos-binary.py" --libraries "$archive" "$app" "$version" || return
    codesign --verify --strict --deep "$app" || return
    if [[ "$archive" == alfonso-desktop-* ]]; then
        local details
        details=$(codesign -dv --verbose=4 "$app" 2>&1) || return
        check_macos_drag_carrier "$app" io.cortexkit.alfonso.desktop "$details" || return
    fi
    if [[ "$assess" == true ]]; then spctl --assess --type execute -vv "$app" || return; fi
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    set -euo pipefail
    scripts=$(cd "$(dirname "$0")" && pwd)
    check_macos_package "$@"
fi
