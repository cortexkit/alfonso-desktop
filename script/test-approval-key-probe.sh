#!/usr/bin/env bash
# Test the wrapper without a signing identity, Secure Enclave or keychain writes.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$root/target"
fixture=$(mktemp -d "$root/target/test-approval-key-probe.XXXXXXXX")
trap 'rm -rf -- "$fixture"' EXIT
mkdir -p "$fixture/script" "$fixture/bin" "$fixture/target/debug/examples"
cp "$root/script/approval-key-probe.sh" "$fixture/script/"

python3 - "$fixture" <<'PY'
from pathlib import Path
import plistlib
import sys

directory = Path(sys.argv[1])
grants = {
    "com.apple.application-identifier": "EXAMPLETEAM.dev.cortexkit.alfonso",
    "com.apple.developer.team-identifier": "EXAMPLETEAM",
    "keychain-access-groups": ["EXAMPLETEAM.*"],
    "com.apple.security.get-task-allow": True,
    "com.apple.developer.associated-domains": ["*"],
}
profile = {"Entitlements": grants, "ProvisionedDevices": ["Example Mac"]}
(directory / "development").write_bytes(plistlib.dumps(profile))
grants["keychain-access-groups"] = ["EXAMPLETEAM.dev.cortexkit.alfonso"]
(directory / "missing-group").write_bytes(plistlib.dumps(profile))
del profile["ProvisionedDevices"]
grants["keychain-access-groups"] = ["EXAMPLETEAM.*"]
del grants["com.apple.security.get-task-allow"]
(directory / "release").write_bytes(plistlib.dumps(profile))
PY

cat > "$fixture/bin/security" <<'SH'
#!/usr/bin/env bash
set -eu
[[ "$1 $2 $3" == 'cms -D -i' ]]
test "$(basename "$4")" = embedded.provisionprofile
exec /bin/cat "$4"
SH

cat > "$fixture/bin/codesign" <<'SH'
#!/usr/bin/env bash
set -eu
if [[ "$1" == --verify ]]; then
    [[ "$2" == --strict && -f "$PROBE_FIXTURE/signed" ]]
    touch "$PROBE_FIXTURE/verified"
    exit
fi
[[ "$1 $2 $3 $4" == '--force --options runtime --sign' ]]
[[ "$5" == 'Apple Development: Example (EXAMPLETEAM)' && "$6" == --entitlements ]]
python3 - "$7" "$8" <<'PY'
from pathlib import Path
import plistlib
import sys

entitlements, bundle = map(Path, sys.argv[1:])
assert plistlib.loads(entitlements.read_bytes()) == {
    "com.apple.application-identifier": "EXAMPLETEAM.dev.cortexkit.alfonso",
    "com.apple.developer.team-identifier": "EXAMPLETEAM",
    "keychain-access-groups": ["EXAMPLETEAM.dev.cortexkit.alfonso.approval-key-probe"],
}
assert bundle.name == "Approval Key Probe.app"
assert (bundle / "Contents/embedded.provisionprofile").is_file()
info = plistlib.loads((bundle / "Contents/Info.plist").read_bytes())
assert info["CFBundleIdentifier"] == "dev.cortexkit.alfonso"
assert info["CFBundleExecutable"] == "probe"
assert not {"CFBundleURLTypes", "CFBundleDocumentTypes", "NSServices"}.intersection(info)
PY
touch "$PROBE_FIXTURE/signed"
SH

cat > "$fixture/target/debug/examples/probe" <<'SH'
#!/usr/bin/env bash
set -eu
[[ "$ALFONSO_APPROVAL_KEY_PROBE_GROUP" == EXAMPLETEAM.dev.cortexkit.alfonso.approval-key-probe ]]
test -f "$PROBE_FIXTURE/verified"
touch "$PROBE_FIXTURE/ran"
SH
chmod +x "$fixture/bin/"* "$fixture/target/debug/examples/probe"
export PROBE_FIXTURE="$fixture" PATH="$fixture/bin:$PATH"

run() { bash "$fixture/script/approval-key-probe.sh" "$fixture/$1" "$2"; }
identity='Apple Development: Example (EXAMPLETEAM)'
refuse() {
    local reason=$1 profile=$2 signer=$3 diagnostic
    if diagnostic=$(run "$profile" "$signer" 2>&1) || [[ "$diagnostic" != *"$reason"* ]]; then
        echo "Expected refusal for $profile: $reason" >&2
        exit 1
    fi
    test ! -e "$fixture/signed"
    test ! -e "$fixture/ran"
}
refuse 'not an Alfonso development profile' release "$identity"
refuse 'missing keychain access group' missing-group "$identity"
refuse 'Usage:' development 'Developer ID Application: Example (EXAMPLETEAM)'
run development "$identity"
test -e "$fixture/ran"
if compgen -G "$fixture/target/approval-key-probe.*" > /dev/null; then
    echo 'Temporary probe bundle was not removed' >&2
    exit 1
fi
echo '4 approval key probe wrapper tests passed'
