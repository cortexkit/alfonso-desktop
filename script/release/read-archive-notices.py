"""Run Settings' license reader on every packaged license file."""

from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import zipfile


def member(archive, name):
    entries = [info for info in archive.infolist() if info.filename == name]
    if len(entries) != 1 or entries[0].is_dir() or stat.S_IFMT(entries[0].external_attr >> 16) not in (0, stat.S_IFREG):
        raise ValueError(f'{archive.filename}: expected one regular file at {name}')
    return entries[0]


def read_notices(reader, dist):
    programs = {
        'darwin': {'desktop': 'Alfonso.app/Contents/MacOS/alfonso-desktop',
                   'setup': 'Alfonso Setup.app/Contents/MacOS/alfonso-desktop'},
        'linux': {'desktop': 'alfonso-desktop', 'setup': 'alfonso-setup'},
        # The package job compares Setup's embedded text to the exact same
        # generated license file that it checks against the Windows update.
        'windows': {'desktop': 'Alfonso.exe'},
    }
    with tempfile.TemporaryDirectory() as work:
        file = Path(work, 'notices.md')
        for system, executables in programs.items():
            for arch in ('x64', 'arm64'):
                for product, executable in executables.items():
                    path = dist / f'alfonso-{product}-{system}-{arch}.zip'
                    name = subprocess.check_output([
                        reader, '--notice-path', system, executable,
                    ], text=True).rstrip('\n')
                    # Copy only the member the app opens, not an extracted
                    # tree that could hide a duplicate member or follow a link.
                    with zipfile.ZipFile(path) as archive:
                        member(archive, executable)
                        with archive.open(member(archive, name)) as source, file.open('wb') as output:
                            shutil.copyfileobj(source, output)
                    print(f'{path.name}: {name}', flush=True)
                    subprocess.run([reader, file], check=True)


if __name__ == '__main__':
    try:
        read_notices(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
    except (OSError, ValueError, zipfile.BadZipFile, subprocess.CalledProcessError) as error:
        sys.exit(f'Cannot verify the packaged license texts: {error}')
