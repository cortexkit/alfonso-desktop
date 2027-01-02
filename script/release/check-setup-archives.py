"""Check the programs and contents of the finished app and Setup ZIPs."""

import argparse
from pathlib import Path
import stat
import zipfile


def member(archive, name, executable=False):
    entries = [info for info in archive.infolist() if info.filename == name]
    if len(entries) != 1 or entries[0].is_dir() or not entries[0].file_size:
        raise ValueError(f'{archive.filename}: expected one nonempty file named {name}')
    mode = entries[0].external_attr >> 16
    if stat.S_IFMT(mode) not in (0, stat.S_IFREG):
        raise ValueError(f'{archive.filename}: {name} is not a regular file')
    if executable and not mode & 0o111:
        raise ValueError(f'{archive.filename}: {name} is not executable')
    return archive.read(entries[0])


def check(platform, dist, source, notices):
    system, _ = platform.split('-', 1)
    desktop_path = dist / f'alfonso-desktop-{platform}.zip'
    setup_path = dist / f'alfonso-setup-{platform}.zip'
    with zipfile.ZipFile(desktop_path) as desktop, zipfile.ZipFile(setup_path) as setup:
        for archive in (desktop, setup):
            for entry in archive.infolist():
                basename = entry.filename.rstrip('/').replace('\\', '/').rsplit('/', 1)[-1].lower()
                if basename in ('ck', 'ck.exe', 'ck-third-party-notices.md'):
                    raise ValueError(f'{archive.filename}: forbidden member {entry.filename}')
        if system == 'darwin':
            # Signing changes both executables. The signing script checks that
            # before signing only the build UUID and program-kind marker differ.
            for archive, app in ((desktop, 'Alfonso.app'), (setup, 'Alfonso Setup.app')):
                executable = f'{app}/Contents/MacOS/alfonso-desktop'
                if member(archive, executable, executable=True) != (source / executable).read_bytes():
                    raise ValueError(f'{archive.filename}: {executable} is not the signed program')
            return
        if system == 'windows':
            app, installer = 'Alfonso.exe', 'Alfonso Setup.exe'
            if setup.namelist() != [installer]:
                raise ValueError(f'{setup_path}: expected only {installer}')
        else:
            app, installer = 'alfonso-desktop', 'alfonso-setup'
            bus = 'alfonso-desktop-bus'
            if sorted(setup.namelist()) != sorted((installer, bus, 'THIRD-PARTY-NOTICES.md')):
                raise ValueError(f'{setup_path}: unexpected Linux Setup members')
            if member(setup, bus, executable=True) != member(desktop, bus, executable=True):
                raise ValueError(f'{setup_path}: bus helper differs from the app archive')
        program = member(setup, installer, executable=system == 'linux')
        if program != member(desktop, app, executable=system == 'linux'):
            raise ValueError(f'{setup_path}: Setup program differs from the app archive')
        if system == 'windows':
            expected = notices.read_bytes()
            if not expected or expected not in program:
                raise ValueError(f'{setup_path}: executable does not contain the exact generated license texts')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('platform', choices=[f'{system}-{arch}' for system in ('darwin', 'linux', 'windows') for arch in ('x64', 'arm64')])
    parser.add_argument('dist', type=Path)
    parser.add_argument('source', type=Path)
    parser.add_argument('notices', type=Path)
    args = parser.parse_args()
    try:
        check(args.platform, args.dist, args.source, args.notices)
    except (OSError, ValueError, zipfile.BadZipFile) as error:
        parser.exit(1, f'{error}\n')
    print(f'{args.platform}: checked the finished app and Setup ZIPs')
