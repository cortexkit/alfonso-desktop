"""Check the final Setup ZIP against the files verified by take-ck.py."""

from pathlib import Path
import re
import stat
import sys
import zipfile


def same_program(setup, name, update, original):
    if update.namelist().count(original) != 1 or setup.namelist().count(name) != 1:
        sys.exit(f'Expected one copy of {original} in each package')
    with setup.open(name) as a, update.open(original) as b:
        while True:
            chunk = a.read(1024 * 1024)
            if chunk != b.read(1024 * 1024):
                sys.exit(f'{name} differs from the checked {original}')
            if not chunk:
                break


def check(target, source, dist):
    ck = 'ck.exe' if target.startswith('windows-') else 'ck'
    notices = 'ck-THIRD-PARTY-NOTICES.md'
    bundle = 'Alfonso Setup.app/Contents/'
    if target == 'darwin-arm64':
        program = bundle + 'MacOS/alfonso-desktop'
        files = {bundle + 'Helpers/ck': ck, bundle + 'Resources/' + notices: notices}
    else:
        program = 'Alfonso Setup.exe' if ck == 'ck.exe' else 'alfonso-setup'
        files = {ck: ck, notices: notices}
    with zipfile.ZipFile(dist / f'alfonso-setup-{target}.zip') as archive:
        for member in [program, *files]:
            if archive.namelist().count(member) != 1 or not archive.getinfo(member).file_size:
                sys.exit(f'{target}: expected exactly one nonempty {member}')
        for member, original in files.items():
            if archive.read(member) != (source / original).read_bytes():
                sys.exit(f'{target}: {member} differs from the verified download')
        if target.startswith(('windows-', 'linux-')):
            # The Windows privilege and Linux runtime checks ran on the
            # application binaries. Setup must carry those very same bytes.
            with zipfile.ZipFile(dist / f'alfonso-desktop-{target}.zip') as update:
                if target.startswith('windows-'):
                    same_program(archive, program, update, 'Alfonso.exe')
                else:
                    same_program(archive, program, update, 'alfonso-desktop')
                    helper = 'alfonso-desktop-bus'
                    same_program(archive, helper, update, helper)
                    info = archive.getinfo(helper)
                    if not info.file_size or info.external_attr >> 16 != stat.S_IFREG | 0o755:
                        sys.exit(f'{target}: expected an executable {helper}')
    # If CortexKit updates during the build, some systems may pick up a newer
    # installer. Check all five used the same version of its command line tool.
    version = (source / 'ck-version.txt').read_bytes()
    # Older versions time out after 30 seconds even if the first download
    # is still making progress on a slow connection.
    if not re.fullmatch(rb'\d+\.\d+\.\d+\n', version) or tuple(map(int, version.split(b'.'))) < (0, 25, 53):
        sys.exit(f'{target}: Alfonso Setup requires ck 0.25.53 or newer')
    (dist / f'setup-ck-{target}.txt').write_bytes(version)
    print(f'{target}: verified the bundled ck {version.decode().strip()} and its license texts')


if __name__ == '__main__':
    check(sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]))
