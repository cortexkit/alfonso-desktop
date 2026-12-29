#!/usr/bin/env python3
"""Tests of script/check-public-tree.py and script/public-exceptions.py, each in a repository of its own.

The check and most of these tests are copied from Agent Coordination, another CortexKit product, which keeps
its own copy. The values that must be found are put together from parts, so that this file holds none of them itself.
"""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPTS = Path(__file__).resolve().parent
GATE = SCRIPTS / "check-public-tree.py"
TOOL = "script/public-exceptions.py"
POLICY = "script/check-public-tree"
ADVICE = "Each line names a kind of private value"
IGNORE = "/reports/\n/plans/\n/.cortexkit/internal-docs/\n/.cortexkit/scripts/\n"


class PublicTreeTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="public-tree-control-")
        self.addCleanup(temp.cleanup)
        self.repo = Path(temp.name)
        self.env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
        self.env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        self.git("init", "-q", "--template=")
        self.git("config", "user.name", "Robin Example")
        self.git("config", "user.email", "robin@example.com")
        for suffix in ("hosts.json", "synthetic.json", "exceptions.json", "iana-tlds.txt"):
            self.put(POLICY + "." + suffix, (SCRIPTS / f"check-public-tree.{suffix}").read_bytes())
        self.put(".gitignore", IGNORE)
        self.commit()

    def git(self, *args, data=None):
        return subprocess.run(
            ["git", *args], cwd=self.repo, env=self.env, input=data, check=True, capture_output=True,
        ).stdout

    def put(self, path, data):
        dest = self.repo / path
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data.encode() if isinstance(data, str) else data)

    def commit(self):
        self.git("add", "-f", "-A")
        self.git("commit", "-qm", "Control snapshot")

    def gate(self, *args, error=None, hits=None, forbidden=()):
        result = subprocess.run(
            [sys.executable, str(GATE), *args], cwd=self.repo, env=self.env,
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, int(bool(error or hits)), result.stdout + result.stderr)
        if hits:
            # The findings end with what to do about them.
            self.assertIn(ADVICE, result.stderr)
        else:
            self.assertEqual(result.stderr, "")
        if error:
            self.assertEqual(result.stdout, f"{error} <snapshot>:1\n")
        else:
            def location(hit):
                category_path, number = hit.rsplit(":", 1)
                return category_path, int(number)

            self.assertEqual(result.stdout.splitlines(), sorted(hits or [], key=location))
        for value in forbidden:
            self.assertNotIn(value, result.stdout + result.stderr)

    def test_lf_and_nul_delimited_paths_do_not_forge_diagnostics(self):
        secret = "bg_" + "badcafe0" + "85eb332d"
        path = "test-vectors/" + secret + "-capture\nname"
        self.put(path, secret + "\n")
        self.commit()
        self.gate(hits=["execution-id test-vectors/[redacted]:1"], forbidden=[secret])

    def test_content_only_context_redacts_a_value_in_the_filename(self):
        opaque = "invented" + "Opaque42"
        self.put(opaque + ".json", json.dumps({"account_id": opaque}))
        self.commit()
        self.gate(hits=["account-id [redacted]:1"], forbidden=[opaque])

    def test_home_paths_with_shell_json_and_uri_escaping(self):
        user = "invented" + "Home"
        self.put("accept", "/Users/example/project /home/example/work C:\\Users\\example\\project\n"
                 "/Users/example%2Fproject\n"
                 "/users/tester /users/another /fixture/home/.git ../home/home-only.md\n"
                 "/Users/tester /home/user /home/me /home/agent /home/fixture\n")
        self.put("reject", "\n".join([
            "/home/" + user + "/docs",
            json.dumps(r"C:\Users" + "\\" + user + r"\repo"),
            r"\/Users\/" + user + r"\/src",
            "%2FUsers%2F" + user + "%2Frepo",
            "file://" + "/Users/" + user + "/repo",
        ]))
        self.commit()
        self.gate(hits=[f"home-path reject:{n}" for n in (1, 2, 3, 4, 5)],
                  forbidden=[user])

    def test_checkout_folders_are_checked_only_from_the_deny_list(self):
        roots = [
            "/" + "srv" + "/build/" + "src",
            "/" + "srv" + "/build/" + "mirrors",
            "/" + "private" + "/checkout",
            "/" + "private" + "/worktrees",
        ]
        body = "\n".join(root + "/repo" for root in roots) + "\n"
        self.put("ordinary", body)
        self.commit()
        self.gate()
        self.git("rm", "-q", "ordinary")
        self.put("named", body)
        self.commit()
        self.put("deny.txt", "# private build folders\n" + "\n".join(roots) + "\n")
        self.gate("--deny-list", "deny.txt",
                  hits=[f"deny-list named:{n}" for n in range(1, 5)],
                  forbidden=roots)

    def test_paths_can_be_matched_across_components_or_in_percent_encoding(self):
        secret = "invented" + "Home"
        self.put("Users/" + secret + "/readme", "")
        self.put("%2Fhome%2F" + secret + "%2Fnotes.md", "")
        self.put("nested/%2Fhome%2F" + secret + "%2Fnotes.md", "")
        self.commit()
        self.gate(hits=["home-path Users/[redacted]/readme:1", "home-path [redacted]:1",
                        "home-path nested/[redacted]:1"], forbidden=[secret])

    def test_ipv4_ipv6_reserved_addresses_and_versions(self):
        self.put("accept", "version=1.39.211 v0.4.7+abi.9 Cargo.toml main.rs\n"
                 '"1:2:3:4" "c::c2" attempt:item:stage:-1::' + '1:0\n'
                 'RFC 8785 §3.2.2.3; 256.2.3.4; 1.2.3.4.5; version = "1.2.3.4"\n'
                 'com.example.Bundle (1.0 - 250.0.0.3)\n' + " ".join((
            "127.0.0.42", "0.0.0.0", "192.0.2.7", "198.51.100.7", "203.0.113.7", "::1", "::", "2001:db8::9",
        )))
        raw = ["8." * 3 + "8", "2001:4860:" + ":1", "10." + "2.3.4", "fe80:" + ":51%eth0", "c:" + ":c2"]
        self.put("reject", "\n".join([*raw[:4], f'https://[{raw[4]}]:443/', f'address = "{raw[4]}"',
                                     f"HostName {raw[4]}", f"ssh root@[{raw[4]}]"]))
        self.commit()
        self.gate(hits=[f"ip reject:{i}" for i in range(1, 9)], forbidden=raw)

    def test_url_email_ssh_config_and_bare_host_rules(self):
        listed = json.loads((SCRIPTS / "check-public-tree.hosts.json").read_text())["emails"]
        listed = next(iter(listed))
        self.put("accept", "\n".join([
            "Cargo.toml main.rs lib.sh config.yaml",
            "https://child.example.com/root https://example.net/ https://child.example.org/"
            " https://docs.invalid/ https://db.test/ https://a.localhost/x https://sample.example/",
            "https://crates.io/ https://[2001:db8::1]/",
            "robin@example.com robin@sub.example.com " + listed,
            "Host *.example.com localhost\nHostName=box.test\nssh robin@localhost",
            "icon@2x.png a@1.0.0 uses: actions/checkout@a37bf064309db94b8a7db09a37ae074ca68b64ab",
        ]))
        bad = "internal-runner" + ".net"
        evil = "localhost." + "misleading" + ".net"
        country = "internal-runner" + ".rs"
        self.put("reject", "\n".join([
            "ssh://root@" + evil + ":22/repo", "person@" + bad, "ssh person@" + bad,
            "HostName = " + bad, "Host independent" + "-alias", json.dumps(bad),
            "https://" + "forbidden-host" + "/path", "person@" + "github" + ".com",
            "person@internal-runner" + ".museum", "person@" + country, "https://" + country + "/path",
            "ssh person@" + country,
        ]))
        self.commit()
        self.gate(hits=[*[f"email reject:{i}" for i in (2, 8, 9, 10)],
                        *[f"host reject:{i}" for i in (1, 3, 4, 5, 6, 7, 11, 12)]],
                  forbidden=[bad, evil, country])

    def test_prose_and_comments_can_leak_hosts_but_code_paths_are_not_hosts(self):
        bad = "build.corp-internal" + ".net"
        self.put("Cargo.toml", "[profile.dev]\n")
        self.put("types.rs", "\n".join([
            "    host: bool,",
            "let path = foo.local; self.host = profile.dev;",
            'let filename = "tools.rs";',
            'let text = "not prose // profile.dev";',
            f"let timeout = 3; // Send jobs to {bad}.",
            f"/// Send jobs to {bad}.",
            'const OP_READ: &str = "page.read"; // The client retries route.open refusals.',
        ]))
        self.put("fields.json", '{"profile.dev": quota.account_ref, "foo.local": false, "op": "config.show"}')
        self.put("guide.md", "\n".join([
            f"Jobs run on {bad}.",
            "The files config.sh, guide.md and tools.rs are examples.",
            "In code, set `profile.dev`.",
            "```toml",
            "[profile.dev]",
            "```",
        ]))
        self.commit()
        self.gate(hits=["host guide.md:1", "host types.rs:5", "host types.rs:6"], forbidden=[bad])

    def test_locator_and_revision_prose_is_not_a_network_host(self):
        bad = "private" + "-runner.net"
        self.put("guide.md", "\n".join([
            "Host homes and a loopback test fixture",
            "Open issue://N or pr://N, or read `repo@commit:path`.",
            'The lockfile contains "package@file:local" and "member@workspace:members/project".',
            f"Host {bad}",
            f"Connect via ssh://robin@{bad}/project or `git@{bad}:repo`.",
        ]))
        self.commit()
        self.gate(hits=["host guide.md:4", "host guide.md:5"], forbidden=[bad])

    def test_cortexkit_urls_check_exact_repository_name(self):
        origin = "github" + ".com"
        org = "cortexkit/"
        self.put("accept", "https://" + origin + "/" + org + "commons.git\n" + "git@" + origin + ":" + org + "broca")
        name = "unreleased" + "-module"
        self.put("reject", "https://" + origin + ":443/" + org + name + ".git\n" + "git@" + origin + ":" + org + name
                 + "\nhttps:" + "//api." + origin + "/repos/" + org + name)
        self.commit()
        self.gate(hits=[f"private-repo reject:{line}" for line in (1, 2, 3)], forbidden=[name])

    def test_public_chat_rules_do_not_cover_a_sibling_repository(self):
        origin = "github" + ".com"
        root = "git+https://" + origin + "/cortexkit/alfonso-rules"
        rev = "?rev=" + "a" * 40
        self.put("Cargo.lock", root + rev + "\n" + root + "-private" + rev)
        self.commit()
        self.gate(hits=["private-repo Cargo.lock:2"])

    def test_unmarked_random_ids_fail_but_short_marked_or_patterned_fixtures_pass(self):
        self.put("accept.txt", "\n".join([
            "ses_abc", "bg_" + "000000" + "a" * 10, "bg_dispatch_" + "000000" + "b" * 18,
            "ses_" + "Example" + "7" * 19, "toolu_" + "Example" + "7" * 17, "bg_" + "f" * 17,
            "agent_0123456789abcdef", "ct_01234567-89ab-4cde-8f01-23456789abcd",
            "agent_fedcba9876543210", "agent_" + "c" * 16, "agent_" + "a10b" * 4,
            "bg_" + "badcafe0" * 2, "bg_" + "deadbeef" * 2, "bg_dispatch_" + "b" * 24,
            "toolu_" + "0" * 24,
        ]))
        values = [
            "bg_" + "0000" + "a" * 12, "bg_dispatch_" + "ea8fe6b7d53d5d6ff1f229eb",
            "ses_" + "Invented" + "5" * 18, "run-sid-" + "Invented" + "7" * 14,
            "toolu_" + "m8T6GSZt0Jqa67rj3sSNvyG1", "sk_worker_" + "a" * 8 + "-" + "0" * 4 + "-4000-8000-" + "f" * 12,
            "agent_" + "47120287c700722b",
        ]
        self.put("reject.txt", "\n".join(values))
        self.commit()
        self.gate(hits=[f"execution-id reject.txt:{i}" for i in range(1, 8)], forbidden=values)

    def test_ids_checked_only_in_captured_data_but_deny_list_applies_to_source(self):
        value = "agent_" + "47120287c700722b"
        account = "invented" + "Opaque42"
        content = json.dumps({"agent_id": value, "account_id": account})
        captures = ["test-vectors/capture.json", "crates/x/fixtures/capture.rs",
                    "crates/x/examples/capture.rs", "tests/capture.sql"]
        for path in captures:
            self.put(path, content)
        self.put("tests/control.rs", f'const CAPTURE: &str = r#"{content}"#;')
        self.put("docs/guide.md", content)
        self.commit()
        self.gate(hits=[f"{category} {path}:1" for path in captures
                        for category in ("account-id", "execution-id")], forbidden=[account, value])
        self.put("deny.txt", account + "\n")
        self.gate("--path", "tests/control.rs", "--deny-list", "deny.txt",
                  hits=["deny-list tests/control.rs:1"], forbidden=[account])

    def test_opaque_account_fields_and_selectors(self):
        self.put("accept.txt", "\n".join([
            json.dumps({"account_ref": "acct-example-0001", "accountId": "ExampleAccount"}),
            json.dumps({"machine_fingerprint": "000000" + "7" * 26, "account_id": "tiny"}),
            'account_ref: self.account_ref.clone(); "account_ref":quota.account_ref',
            'account_ref: input_value; let account_id = "account-1"; account_ref: "oauth-account"',
            "oauth:provider:example",
        ]))
        fields = ("account_ref", "account_id", "accountId", "machine_fingerprint", "userId")
        self.put("reject.txt", "\n".join(
            [json.dumps({field: "invented" + "Opaque42"}) for field in fields]
            + ["oauth:provider:" + "unmarked", "acct-" + "unmarked",
               'account_ref: "' + 'inventedOpaque42' + '".into()',
               r'\"account_id\":\"' + 'inventedOpaque42' + r'\"'],
        ))
        self.commit()
        self.gate(hits=[f"account-id reject.txt:{i}" for i in range(1, 10)])

    def test_pem_header_requires_a_base64_body_line(self):
        header = "-----BEGIN " + "PRIVATE KEY-----"
        body = "QUJD" * 8 + "QUI="
        self.put("accept", f'"{header}\\n"\n{header}\nnot base64\n{header}\n')
        self.put("reject", f'{header}\r\n{body}\r\n-----END PRIVATE KEY-----\n'
                 f'private_key = "{header}\\n{body}\\n-----END PRIVATE KEY-----"')
        self.commit()
        self.gate(hits=["pem-key reject:1", "pem-key reject:4"], forbidden=[header, body])

    def test_credentials_detect_shapes_not_token_family_labels(self):
        self.put("accept", "PRIVATE KEY----- eyJ.sample.signature ghp_abc AKIA xoxb-abc sk-short")
        secret = {
            "jwt": "eyJ" + "a" * 10 + ".eyJ" + "b" * 10 + "." + "c" * 12,
            "github-token": "ghp_" + "a" * 36,
            "aws-key": "AKIA" + "7" * 16,
            "slack-token": "xoxb-" + "1" * 17,
            "api-token": "sk-" + "x" * 30,
        }
        self.put("reject", "\n".join(secret.values()))
        self.commit()
        self.gate(hits=[f"{cat} reject:{i}" for i, cat in enumerate(secret, 1)], forbidden=secret.values())

    def test_private_layout_and_symlink_chains(self):
        for path in (".cortexkit/WORKER.md", ".cortexkit/module.jsonc", ".agents/skills/public.md", "docs/public"):
            self.put(path, "public")
        for path in (".cortexkit/internal-docs/private.md", ".cortexkit/scripts/private.py", "reports/private.md", "plans/private.md"):
            self.put(path, "not public")
        (self.repo / "okay").symlink_to("docs/public")
        (self.repo / "not-okay").symlink_to(".cortexkit/internal-docs/private.md")
        (self.repo / "chain").symlink_to("not-okay")
        (self.repo / "escape").symlink_to("../outside")
        self.commit()
        self.gate(hits=[
            "private-layout .cortexkit/internal-docs/private.md:1", "private-layout .cortexkit/scripts/private.py:1",
            "private-layout reports/private.md:1", "private-layout plans/private.md:1",
            "private-link chain:1", "private-link escape:1", "private-link not-okay:1",
        ])

    def test_snapshot_ignore_not_worktree_or_local_excludes(self):
        self.put(".gitignore", IGNORE.replace("/.cortexkit/scripts/\n", ""))
        self.put(".git/info/exclude", IGNORE)
        self.git("add", "--", ".gitignore")
        self.gate()
        self.gate("--index", hits=["ignore-layout .gitignore:1"])

    def test_head_index_worktree_and_exception_blobs_disagree(self):
        pinned = "bg_" + "deadbeef" + "85eb332d"
        path = "fixtures/capture"
        self.put(path, pinned)
        record = {"path": path, "category": "execution-id", "reason": "Exact synthetic parser control",
                  "sha256": hashlib.sha256(pinned.encode()).hexdigest()}
        policy = POLICY + ".exceptions/slice.json"
        self.put(policy, json.dumps([record]))
        self.commit()
        self.put(path, pinned + "\n")
        self.put(policy, "[]")
        self.git("add", "--", policy, path)
        self.put(path, "benign")
        self.put(policy, "malformed worktree policy")
        self.gate()
        self.gate("--index", hits=["execution-id fixtures/capture:1"], forbidden=[pinned])

    def test_stale_exception_digest_and_missing_or_unused_entries(self):
        pinned = "bg_" + "deadbeef" + "85eb332d"
        self.put("changed.txt", pinned)
        self.put("unused.txt", "benign")
        self.put(POLICY + ".exceptions.json", json.dumps([
            {"path": path, "category": "execution-id", "reason": "Exact synthetic parser control",
             "sha256": hashlib.sha256(data.encode()).hexdigest()}
            for path, data in (("changed.txt", pinned + "\n"), ("missing.txt", pinned), ("unused.txt", "benign"))
        ]))
        self.commit()
        self.gate(hits=["execution-id changed.txt:1",
                        *[f"stale-exception {p}.txt:1" for p in ("changed", "missing", "unused")]])
        self.gate("--path", "other")

    def test_scope_is_path_component_based(self):
        secret = "bg_" + "badcafe0" + "85eb332d"
        self.put("narrow/hit.txt", secret)
        self.put("narrower/hit.txt", secret)
        self.commit()
        self.gate("--path", "narrow/", hits=["execution-id narrow/hit.txt:1"])
        self.gate("--path", "narrow/hit.txt", "--path", "narrower",
                  hits=["execution-id narrow/hit.txt:1", "execution-id narrower/hit.txt:1"])

    def test_deny_list_is_opt_in_and_redacts_literal(self):
        literal = "private" + "-alias"
        self.put(literal + "/fixture", literal.upper())
        self.commit()
        self.put("deny.txt", "# comment\n" + literal + "\n")
        self.gate()
        self.gate("--deny-list", "deny.txt", hits=["deny-list [redacted]/fixture:1"], forbidden=[literal, literal.upper()])

    def test_deny_list_exception_only_for_the_root_license(self):
        holder = "private" + "-holder"
        notice = f"MIT License\n\nCopyright (c) 2026 {holder}\n"
        self.put("LICENSE", notice)
        self.put(POLICY + ".exceptions.json", json.dumps([
            {"path": "LICENSE", "category": "deny-list", "reason": "The license names its copyright holder",
             "sha256": hashlib.sha256(notice.encode()).hexdigest()},
        ]))
        self.commit()
        self.put("deny.txt", holder + "\n")
        self.gate("--deny-list", "deny.txt", forbidden=[holder])
        self.put("docs/LICENSE", notice)
        self.put(POLICY + ".exceptions.json", json.dumps([
            {"path": "docs/LICENSE", "category": "deny-list", "reason": "Not the root license",
             "sha256": hashlib.sha256(notice.encode()).hexdigest()},
        ]))
        self.commit()
        self.gate("--deny-list", "deny.txt", error="exception-policy", forbidden=[holder])

    def test_unmerged_entry_aborts_without_printing_its_name(self):
        value = "bg_" + "badcafe0" * 2
        oid = self.git("hash-object", "-w", "--stdin", data=b"a staged conflict").strip().decode()
        self.git("update-index", "--index-info", data=f"100644 {oid} 1\t{value}\n".encode())
        self.gate()
        self.gate("--index", "--path", "other", error="unmerged-index", forbidden=[value])

    def test_missing_object_and_unsafe_policy_fail_closed(self):
        missing = "a" * len(self.git("rev-parse", "HEAD").strip())
        self.git("update-index", "--add", "--cacheinfo", f"100644,{missing},fixture")
        self.gate("--index", error="blob-read")
        self.put("outside", "[]")
        exceptions = self.repo / (POLICY + ".exceptions.json")
        exceptions.unlink()
        exceptions.symlink_to("../outside")
        self.git("add", "--", POLICY + ".exceptions.json")
        self.gate("--index", error="policy-read")

    def test_drawings_digests_and_the_apps_own_addresses_are_no_hosts_or_ip_addresses(self):
        numbers = "3.1" + ".83.56"
        self.put("icons.tsv", 'hop\t<path d="M10.82 16.12c1.69.6 ' + numbers + '-1z"/>\n'
                 'escaped\t<path d=\\"M1 2 ' + numbers + '\\"/>\n')
        self.put("accept.rs", 'let pick = "vault/cache.bad' + "@sha256:" + "5b1d" * 16 + '";\n'
                 'let own = "alfonso-page://page/index.html"; let code = "otpauth://totp/Test?secret=x";\n')
        self.put("reject.html", f'<path data="{numbers}" d="M1 2"/>\n<path d="host {numbers}"/>\n')
        self.commit()
        self.gate(hits=["ip reject.html:1", "ip reject.html:2"], forbidden=[numbers])

    def test_listed_addresses_repositories_and_folders_pass_and_their_neighbours_do_not(self):
        origin = "https:" + "//github.com/cortexkit/"
        near = "192.168" + ".1.2"
        self.put("accept", "\n".join([
            "192.168.1.1 93.184.216.34", origin + "example/releases", origin + "../releases",
            "/home/./ada /home/../ada", "C:\\Users\\Ada\\notes",
        ]))
        self.put("reject", "\n".join([near, origin + "exampled/releases", "/home/" + "adalines" + "/notes"]))
        self.commit()
        self.gate(hits=["home-path reject:3", "ip reject:1", "private-repo reject:2"], forbidden=[near])

    def test_a_large_tree_is_shared_out_and_gives_every_finding_once(self):
        secret = "bg_" + "badcafe0" + "85eb332d"
        for number in range(1100):
            self.put(f"fixtures/many/{number:04}.txt", secret if number % 100 == 7 else "benign")
        self.commit()
        self.gate(hits=[f"execution-id fixtures/many/{number:04}.txt:1" for number in range(7, 1100, 100)],
                  forbidden=[secret])

    def test_open_places_pass_only_when_asked_and_must_leave_the_list_once_cleared(self):
        secret = "bg_" + "badcafe0" + "85eb332d"
        self.put("fixtures/one.txt", secret)
        self.put("fixtures/two.txt", secret)
        place = {"category": "execution-id", "reason": "A synthetic control", "cleared_by": "This test"}
        self.put(POLICY + ".open.json", json.dumps([{"path": "fixtures/one.txt", **place}]))
        self.commit()
        both = ["execution-id fixtures/one.txt:1", "execution-id fixtures/two.txt:1"]
        self.gate(hits=both, forbidden=[secret])
        self.gate("--allow-open", hits=both[1:], forbidden=[secret])
        self.put("fixtures/one.txt", "benign")
        self.put("fixtures/two.txt", "benign")
        self.commit()
        self.gate()
        self.gate("--allow-open", hits=["open-place-cleared fixtures/one.txt:1"])
        self.put(POLICY + ".open.json", json.dumps([{"path": "fixtures/one.txt", "category": "execution-id"}]))
        self.commit()
        self.gate("--allow-open", error="open-policy")

    def tool(self, *args, status=0):
        result = subprocess.run(
            [sys.executable, TOOL, *args], cwd=self.repo, env=self.env, capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        return result.stdout + result.stderr

    def test_the_tool_lists_exactly_the_samples_with_a_finding_and_drops_those_that_changed(self):
        secret = "bg_" + "badcafe0" + "85eb332d"
        for name in ("check-public-tree.py", "public-exceptions.py"):
            self.put("script/" + name, (SCRIPTS / name).read_bytes())
        self.put("fixtures/set-v1.2/a.json", secret)
        self.put("fixtures/set-v1.2/b.json", "benign")
        self.put("fixtures/set-v1.2/unpublished.json", secret + "\n")
        self.put("src/lib.rs", "benign")
        self.commit()
        self.put("unpublished.txt", "fixtures/set-v1.2/unpublished.json\n")
        self.assertIn("unpublished.json", self.tool(
            "--reason", "A synthetic control", "--not-public", "unpublished.txt", "fixtures/set-v1.2", status=1,
        ))
        self.tool("--reason", "A synthetic control", "src/lib.rs", status=2)
        (self.repo / "unpublished.txt").unlink()
        self.commit()
        self.gate(hits=["execution-id fixtures/set-v1.2/unpublished.json:1"], forbidden=[secret])
        records = json.loads((self.repo / (POLICY + ".exceptions/set-v1.2.json")).read_text())
        self.assertEqual([record["path"] for record in records], ["fixtures/set-v1.2/a.json"])
        names = [{"path": "LICENSE", "category": "deny-list", "sha256": "0" * 64, "reason": "A synthetic control"}]
        self.put(POLICY + ".exceptions/license.json", json.dumps(names))
        self.put("fixtures/set-v1.2/a.json", "benign")
        self.put("fixtures/set-v1.2/unpublished.json", "benign")
        self.commit()
        self.gate(hits=["stale-exception fixtures/set-v1.2/a.json:1"])
        self.tool("--prune")
        self.assertEqual(json.loads((self.repo / (POLICY + ".exceptions/license.json")).read_text()), names)
        self.commit()
        self.gate()


if __name__ == "__main__":
    unittest.main()
