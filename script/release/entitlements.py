#!/usr/bin/env python3
"""Check the signed entitlements printed by `codesign -d --entitlements :-`.

Every bundle needs the microphone entitlement; a provisioned bundle also
claims the recovery passkey domain and its app and team identifiers. No
other keys are allowed, in particular none of the entitlements that weaken
the hardened runtime.

With --from-profile BUNDLE_ID, read a decoded provisioning profile from
stdin and print just the entitlements the app should claim when signing.

With --forbid-profile, only the microphone is allowed: Alfonso Setup has no
provisioning profile, so it may claim no identifier and no passkey domain.
"""

import argparse
import plistlib
import sys

MICROPHONE = "com.apple.security.device.audio-input"
DOMAINS = "com.apple.developer.associated-domains"
APP_ID = "com.apple.application-identifier"
TEAM_ID = "com.apple.developer.team-identifier"
RECOVERY_DOMAIN = "webcredentials:recovery.cortexkit.io"


def identifier(value):
    return isinstance(value, str) and bool(value) and "*" not in value


def from_profile(data, bundle_id):
    try:
        granted = plistlib.loads(data)["Entitlements"]
        app_id = granted[APP_ID]
        team_id = granted[TEAM_ID]
        domains = granted[DOMAINS]
    except Exception as error:  # noqa: BLE001 - malformed or incomplete profiles fail
        sys.exit(f"The provisioning profile is unreadable or missing passkey entitlements: {error}")
    prefix, _, suffix = app_id.partition(".") if identifier(app_id) else ("", "", "")
    if not prefix or suffix != bundle_id or not identifier(team_id):
        sys.exit(f"The provisioning profile does not identify the app {bundle_id} and its team")
    # Apple's development profiles grant the domains as the string "*" (any
    # domain); a Developer ID profile lists them.
    if domains != "*" and not (
        isinstance(domains, list) and any(d in domains for d in (RECOVERY_DOMAIN, "*"))
    ):
        sys.exit(f"The provisioning profile does not grant {RECOVERY_DOMAIN}")
    # A development profile can grant get-task-allow, but claiming it would
    # let another process debug the app and make the daemon refuse to trust it.
    sys.stdout.buffer.write(plistlib.dumps({
        MICROPHONE: True,
        DOMAINS: [RECOVERY_DOMAIN],
        APP_ID: app_id,
        TEAM_ID: team_id,
    }))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--from-profile", metavar="BUNDLE_ID")
    profile = parser.add_mutually_exclusive_group()
    profile.add_argument("--require-profile", action="store_true",
                         help="require the recovery passkey domain and app and team identifiers")
    profile.add_argument("--forbid-profile", action="store_true",
                         help="refuse the recovery passkey domain and app and team identifiers")
    args = parser.parse_args()
    data = sys.stdin.buffer.read()
    if args.from_profile is not None:
        from_profile(data, args.from_profile)
        return

    start = data.find(b"<?xml")
    if start < 0:
        sys.exit("The app carries no entitlements; it needs the microphone's")
    try:
        entitlements = plistlib.loads(data[start:])
    except Exception as error:  # noqa: BLE001 - any unreadable plist fails the check
        sys.exit(f"The app's entitlements are unreadable: {error}")
    if isinstance(entitlements, dict) and entitlements.get(MICROPHONE) is True:
        if entitlements.keys() == {MICROPHONE}:
            if args.require_profile:
                sys.exit("The app lacks the associated-domains entitlement required for release")
            return
        if args.forbid_profile:
            sys.exit("Alfonso Setup must carry only the microphone entitlement")
        if (
            entitlements.keys() == {MICROPHONE, DOMAINS, APP_ID, TEAM_ID}
            and entitlements[DOMAINS] == [RECOVERY_DOMAIN]
            and identifier(entitlements[APP_ID])
            and identifier(entitlements[TEAM_ID])
        ):
            return
    sys.exit("The app must carry only the microphone entitlement, with the recovery passkey "
             "domain and app and team identifiers if provisioned")


if __name__ == "__main__":
    main()
