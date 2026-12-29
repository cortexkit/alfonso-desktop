"""Check the public core archives without installing or running them."""

import hashlib
import io
import json
import pathlib
import stat
import subprocess
import sys
import tempfile
import zipfile


NOTICES = 'THIRD-PARTY-NOTICES.md'
REQUIRED_TARGETS = {'darwin-arm64', 'linux-x64', 'linux-arm64', 'windows-x64', 'windows-arm64'}


def regular_file(archive, name, limit, target):
    """One member's bytes, if it is a regular file with something in it."""
    info = archive.getinfo(name)
    if stat.S_IFMT(info.external_attr >> 16) not in (0, stat.S_IFREG):
        raise ValueError(f'{target}: {name} is not a file')
    if not 0 < info.file_size <= limit:
        raise ValueError(f'{target}: unexpected size of {name}')
    return archive.read(info)


def check(data, expected, target):
    """The program, and its license texts or None if the archive has none."""
    if len(data) != expected['bytes'] or hashlib.sha256(data).hexdigest() != expected['sha256']:
        raise ValueError(f'{target}: archive mismatch')
    name = 'ck.exe' if target.startswith('windows-') else 'ck'
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        entries = archive.namelist()
        # Compared as a list, so a name that stands in the archive twice is refused.
        if sorted(entries) not in ([name], sorted([name, NOTICES])):
            raise ValueError(f'{target}: unexpected entries: {entries}')
        binary = regular_file(archive, name, 256 * 1024**2, target)
        notices = regular_file(archive, NOTICES, 8 * 1024**2, target) if NOTICES in entries else None
    if hashlib.sha256(binary).hexdigest() != expected['executable_sha256']:
        raise ValueError(f'{target}: executable mismatch')
    return binary, notices


def download(artifact, path):
    subprocess.run(['curl', '--fail', '--silent', '--show-error', '--location',
                    '--proto', '=https', '--max-time', '90', '--max-filesize',
                    str(artifact['bytes']), '-o', str(path), artifact['url']], check=True)
    return path.read_bytes()


def main(executable, response):
    manifest = json.loads(subprocess.check_output([executable, response]))
    if not REQUIRED_TARGETS <= manifest.keys() <= REQUIRED_TARGETS | {'darwin-x64'}:
        raise ValueError('incomplete target list')
    with tempfile.TemporaryDirectory() as tmp:
        for target, artifact in manifest.items():
            path = pathlib.Path(tmp, target + '.zip')
            data = download(artifact, path)
            binary, notices = check(data, artifact, target)
            for label, sample, spec in [
                ('archive', data[:-1] + bytes([data[-1] ^ 1]), artifact),
                ('executable', data, {**artifact, 'executable_sha256': artifact['sha256']}),
            ]:
                try:
                    check(sample, spec, target)
                except ValueError as exc:
                    if str(exc) != f'{target}: {label} mismatch':
                        raise
                else:
                    raise ValueError(f'{target}: accepted changed {label}')
            texts = 'no license texts' if notices is None else f'license texts of {len(notices)} bytes'
            print(target, artifact['reports'], len(binary), f'bytes; {texts}; both controls refused', flush=True)


if __name__ == '__main__':
    main(*sys.argv[1:])
