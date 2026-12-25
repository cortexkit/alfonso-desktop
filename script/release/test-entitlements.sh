#!/usr/bin/env bash
# Checks script/release/entitlements.py: the entitlements script/bundle.sh
# signs with pass, and other sets, larger, smaller or empty, fail.
# Keep this test compatible with macOS's Bash 3.2.
set -euo pipefail

scripts=$(cd "$(dirname "$0")" && pwd)

check() { python3 "$scripts/entitlements.py" "$@"; }

plist() {
    printf '%s\n' '<?xml version="1.0" encoding="UTF-8"?>' \
        '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">' \
        "<plist version=\"1.0\"><dict>$1</dict></plist>"
}

refuse() {
    local data=$1 description=$2
    shift 2
    if printf '%s' "$data" | check "$@" 2> /dev/null; then
        echo "The entitlements check accepted $description" >&2
        exit 1
    fi
}

microphone='<key>com.apple.security.device.audio-input</key><true/>'
domain='<key>com.apple.developer.associated-domains</key><array><string>webcredentials:recovery.cortexkit.io</string></array>'
app_id='<key>com.apple.application-identifier</key><string>EXAMPLETEAM.io.cortexkit.alfonso.desktop</string>'
team_id='<key>com.apple.developer.team-identifier</key><string>EXAMPLETEAM</string>'
debug='<key>com.apple.security.get-task-allow</key><true/>'
profiled="$microphone$domain$app_id$team_id"

# What the bundle is signed with passes, after the line codesign may print
# before the plist.
{ echo 'Executable=/Applications/Alfonso.app/Contents/MacOS/alfonso-desktop'; cat "$scripts/../entitlements.plist"; } | check
plist "$microphone" | check
plist "$profiled" | check
plist "$profiled" | check --require-profile
# Alfonso Setup claims nothing from a profile.
plist "$microphone" | check --forbid-profile

refuse "$(plist "$profiled")" 'the passkey domain in Alfonso Setup' --forbid-profile
refuse "$(plist "$microphone$app_id$team_id")" 'app and team identifiers in Alfonso Setup' --forbid-profile
refuse "$(plist "$microphone$debug")" 'get-task-allow in Alfonso Setup' --forbid-profile
refuse "$(plist "$microphone")" 'only the microphone in a release' --require-profile
refuse "$(plist "$microphone$app_id$team_id")" 'a release missing associated domains' --require-profile
refuse "$(plist "$microphone$debug")" 'an extra get-task-allow'
refuse "$(plist "$profiled$debug")" 'get-task-allow in a profiled app'
refuse "$(plist "$microphone$domain$app_id")" 'a profiled app missing its team identifier'
refuse "$(plist "$microphone$app_id$team_id<key>com.apple.developer.associated-domains</key><array><string>webcredentials:example.org</string></array>")" 'a different associated domain'
refuse "$(plist "$microphone<key>com.apple.security.cs.disable-library-validation</key><true/>")" 'an extra disable-library-validation'
refuse "$(plist "$microphone<key>com.apple.security.cs.allow-dyld-environment-variables</key><true/>")" 'an extra allow-dyld-environment-variables'
refuse "$(plist "$profiled<key>com.apple.security.cs.disable-library-validation</key><false/>")" 'disable-library-validation even when false' --require-profile
refuse "$(plist "$profiled<key>com.apple.security.cs.allow-dyld-environment-variables</key><true/>")" 'allow-dyld-environment-variables in a release' --require-profile
refuse "$(plist '<key>com.apple.security.device.camera</key><true/>')" 'the camera instead of the microphone'
refuse "$(plist '<key>com.apple.security.device.audio-input</key><false/>')" 'the microphone turned off'
refuse "$(plist '')" 'no entitlements'
refuse '' 'nothing at all'

# A profile can grant more than the app claims. Compare what the signing
# helper actually emits against the same four entitlements as a plist.
wildcard='<key>com.apple.developer.associated-domains</key><array><string>*</string></array>'
decoded=$(plist "<key>Entitlements</key><dict>$wildcard$app_id$team_id$debug</dict>")
signed=$(printf '%s' "$decoded" | check --from-profile io.cortexkit.alfonso.desktop)
python3 - "$(plist "$profiled")" "$signed" <<'PY'
import plistlib
import sys

assert plistlib.loads(sys.argv[1].encode()) == plistlib.loads(sys.argv[2].encode())
PY
if printf '%s' "$decoded" | check --from-profile dev.cortexkit.alfonso > /dev/null 2>&1; then
    echo 'The signing helper accepted a provisioning profile for a different app' >&2
    exit 1
fi
# Apple's development profiles grant the domains as the bare string "*".
bare='<key>com.apple.developer.associated-domains</key><string>*</string>'
dev_id='<key>com.apple.application-identifier</key><string>EXAMPLETEAM.dev.cortexkit.alfonso</string>'
dev_signed=$(plist "<key>Entitlements</key><dict>$bare$dev_id$team_id$debug</dict>" | check --from-profile dev.cortexkit.alfonso)
python3 - "$dev_signed" <<'PY'
import plistlib
import sys

claimed = plistlib.loads(sys.argv[1].encode())
assert claimed["com.apple.developer.associated-domains"] == ["webcredentials:recovery.cortexkit.io"]
assert "com.apple.security.get-task-allow" not in claimed
PY
echo 'entitlements check: passed'
