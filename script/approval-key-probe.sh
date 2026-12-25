#!/usr/bin/env bash
# Wrap an already built approval-key probe with the macOS development profile.
# This script signs a temporary copy, runs it, and removes the bundle afterward.
set -euo pipefail

if [[ $# != 2 || "$2" != 'Apple Development: '* ]]; then
    echo 'Usage: bash script/approval-key-probe.sh DEVELOPMENT_PROFILE "Apple Development: NAME (TEAM)"' >&2
    exit 2
fi

root=$(cd "$(dirname "$0")/.." && pwd)
probe="$root/target/debug/examples/probe"
if [[ ! -x "$probe" ]]; then
    echo 'Build first: cargo build --locked -p alfonso-approval-key --example probe' >&2
    exit 2
fi

work=$(mktemp -d "$root/target/approval-key-probe.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
app="$work/Approval Key Probe.app"
mkdir -p "$app/Contents/MacOS"
cp -- "$1" "$app/Contents/embedded.provisionprofile"
security cms -D -i "$app/Contents/embedded.provisionprofile" > "$work/profile.plist"

# Use the existing development application identifier: a provisioning profile
# cannot grant another identifier. The probe asks for only its own access group.
group=$(python3 - "$work/profile.plist" "$work/entitlements.plist" "$app/Contents/Info.plist" <<'PY'
import fnmatch
import plistlib
import sys

profile_path, entitlements_path, info_path = sys.argv[1:]
bundle_id = "dev.cortexkit.alfonso"
app_id_key = "com.apple.application-identifier"
team_key = "com.apple.developer.team-identifier"
group_key = "keychain-access-groups"

try:
    with open(profile_path, "rb") as source:
        profile = plistlib.load(source)
    grants = profile["Entitlements"]
    app_id = grants[app_id_key]
    team = grants[team_key]
    prefix, _, suffix = app_id.partition(".")
    if (grants.get("com.apple.security.get-task-allow") is not True
            or not profile.get("ProvisionedDevices")
            or not prefix.isalnum() or suffix != bundle_id or not team.isalnum()):
        raise ValueError("not an Alfonso development profile")
    group = app_id + ".approval-key-probe"
    if not any(fnmatch.fnmatchcase(group, permitted) for permitted in grants[group_key]):
        raise ValueError(f"missing keychain access group {group}")
except (KeyError, AttributeError, OSError, TypeError, ValueError) as error:
    sys.exit(f"Cannot use the development profile: {error}")

with open(entitlements_path, "wb") as destination:
    plistlib.dump({app_id_key: app_id, team_key: team, group_key: [group]}, destination)
with open(info_path, "wb") as destination:
    plistlib.dump({
        "CFBundleIdentifier": bundle_id,
        "CFBundleName": "Approval Key Probe",
        "CFBundleExecutable": "probe",
        "CFBundlePackageType": "APPL",
    }, destination)
print(group)
PY
)

cp -- "$probe" "$app/Contents/MacOS/probe"
codesign --force --options runtime --sign "$2" --entitlements "$work/entitlements.plist" "$app"
codesign --verify --strict "$app"
ALFONSO_APPROVAL_KEY_PROBE_GROUP="$group" "$app/Contents/MacOS/probe"
