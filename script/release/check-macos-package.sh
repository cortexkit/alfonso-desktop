# Shared checks for the finished package before running anything it contains.
check_macos_package() {
    local dist=$1 work=$2 archive=$3 name=$4 version=$5 assess=$6
    local app="$work/$name.app"
    echo "Checking $archive"
    (cd "$dist" && shasum -a 256 "$archive" | cmp - "$archive.sha256") || return
    ditto -x -k "$dist/$archive" "$work" || return
    python3 "$scripts/check-macos-binary.py" --libraries "$archive" "$app" "$version" || return
    codesign --verify --strict --deep "$app" || return
    if [[ "$assess" == true ]]; then spctl --assess --type execute -vv "$app" || return; fi
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    set -euo pipefail
    scripts=$(cd "$(dirname "$0")" && pwd)
    check_macos_package "$@"
fi
