#!/usr/bin/env python3
"""Take the `ck` program Alfonso Setup carries for one release target.

Usage: take-ck.py <target> <destination file>

Targets are named as in the release index: darwin-arm64, linux-x64,
linux-arm64, windows-x64 and windows-arm64. The release index's signature is
verified first, by the Rust program in this folder. The archive it names is
downloaded only then, and both the archive and the program in it must have
the size and the SHA-256 the signed index gives. Nothing is written to the
destination before every check has passed.

If the archive carries the program's license texts, they are written beside the
destination as ck-THIRD-PARTY-NOTICES.md. The packing scripts look for them
there; ones that an earlier run left are removed.
"""

import hashlib
import importlib.util
import json
import pathlib
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
INDEX = 'https://cortexkit.io/releases/v1/index.json'


def archives():
    """`check-archives.py`, whose name can't be imported as it stands."""
    spec = importlib.util.spec_from_file_location('check_archives', HERE / 'check-archives.py')
    module = importlib.util.module_from_spec(spec)
    # Leave no compiled copy behind in the checkout.
    sys.dont_write_bytecode = True
    spec.loader.exec_module(module)
    return module


def signed_manifest(response):
    """The `ck` archives named by the release index, once its signature holds."""
    subprocess.run(['curl', '--fail', '--silent', '--show-error', '--location',
                    '--proto', '=https', '--max-time', '90', '--max-filesize', str(16 * 1024**2),
                    '-D', str(response / 'index.headers'), '-o', str(response / 'index.json'),
                    INDEX], check=True)
    return json.loads(subprocess.check_output(
        ['cargo', 'run', '--quiet', '--locked', '--manifest-path', str(HERE / 'Cargo.toml'),
         '--target-dir', str(HERE.parent.parent / 'target' / 'first-install'), '--', str(response)]))


def main(target, destination):
    destination = pathlib.Path(destination)
    checks = archives()
    texts = destination.with_name('ck-' + checks.NOTICES)
    version = destination.with_name('ck-version.txt')
    for old in (destination, texts, version):
        old.unlink(missing_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        tmp = pathlib.Path(tmp)
        artifact = signed_manifest(tmp)[target]
        data = checks.download(artifact, tmp / 'ck.zip')
        binary, notices = checks.check(data, artifact, target)
    destination.parent.mkdir(parents=True, exist_ok=True)
    if notices is not None:
        texts.write_bytes(notices)
    destination.write_bytes(binary)
    destination.chmod(0o755)
    version.write_bytes((artifact['reports'] + '\n').encode('ascii'))
    print(f"{hashlib.sha256(binary).hexdigest()}  {destination} (ck {artifact['reports']}, {target})")


if __name__ == '__main__':
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(*sys.argv[1:])
