"""Check the final Setup ZIP against the files verified by take-ck.py."""

from pathlib import Path
import sys
import zipfile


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
    # If CortexKit updates during the build, some systems may pick up a newer
    # installer. Check all five used the same version of its command line tool.
    version = (source / 'ck-version.txt').read_bytes()
    (dist / f'setup-ck-{target}.txt').write_bytes(version)
    print(f'{target}: verified the bundled ck {version.decode().strip()} and its license texts')


if __name__ == '__main__':
    check(sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]))
