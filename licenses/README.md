# License texts in the downloads

Alfonso Desktop is under the MIT License. Every download also carries
`THIRD-PARTY-NOTICES.md`, the license texts of everything in it: at the root of the ZIP
on Windows and Linux, in `Alfonso.app/Contents/Resources` on macOS. Alfonso Setup's
downloads carry the same file in the same places. On Windows, Alfonso Setup is one
program, so there the texts are inside it, and its first page opens them. The release
workflow writes the file before packaging and checks it in the finished ZIPs, with
CortexKit's shared
[third-party-notices](https://github.com/cortexkit/commons/tree/master/.github/actions/third-party-notices)
action. To move to a newer version of the action, change the commit in the one place
`.github/workflows/release.yml` names it.

The action finds Rust libraries, the C libraries they bundle and the statically linked
Microsoft C runtime by itself. Everything else that is compiled in, such as icons, fonts
and data files, is listed in `components.json` here, with its text beside it.
`script/release/check-components.py` fails when such a file has no entry there; the
gate and the release workflow both run it.

To write the file on your computer, copy that action's folder from the commit the
workflow names, then run this from the repository's root with Python 3.11 or newer. This
is the macOS list; use `--target x86_64-apple-darwin` for the Intel package.
`programs` in the workflow names the manifests of the other platforms.

```sh
python3 path/to/third-party-notices/notices.py generate --program-name Alfonso \
    --target aarch64-apple-darwin \
    --manifest-paths crates/program/Cargo.toml --manifest-paths crates/pdf-renderer/Cargo.toml \
    --manifest-paths crates/drag-carrier/Cargo.toml \
    --manifest-paths crates/dock-tile/Cargo.toml \
    --output THIRD-PARTY-NOTICES.md
```

Settings' Licenses page shows this file. If a single line isn't what the action
writes, the page says only that it couldn't load the licenses. To check that
the app can read a file you wrote:

```sh
cargo run --locked -p alfonso-core --example licenses_file -- THIRD-PARTY-NOTICES.md
```

The release workflow runs the same check. A new version of the action can
change the file's form. Then change the reader in
`crates/settings/src/panes/settings/licenses/` with it, and make its sample again
as `fixtures/third-party-notices/README.md` says.
