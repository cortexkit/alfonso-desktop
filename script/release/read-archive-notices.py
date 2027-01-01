"""Run Settings' license reader on the notice shipped in every package."""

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
    intel = (dist / 'setup-availability-darwin-x64.txt').read_text(encoding='ascii').strip()
    if intel not in ('true', 'false'):
        raise ValueError('Missing or invalid Intel Setup availability decision')
    programs = {
        'darwin': ('Alfonso.app/Contents/MacOS/alfonso-desktop', 'Alfonso Setup.app/Contents/MacOS/alfonso-desktop'),
        'linux': ('alfonso-desktop', 'alfonso-setup'),
        'windows': ('Alfonso.exe', 'Alfonso Setup.exe'),
    }
    with tempfile.TemporaryDirectory() as work:
        file = Path(work, 'notices.md')
        for system, executables in programs.items():
            for arch in ('x64', 'arm64'):
                for product, executable in zip(('desktop', 'setup'), executables):
                    path = dist / f'alfonso-{product}-{system}-{arch}.zip'
                    if (system, arch, product, intel) == ('darwin', 'x64', 'setup', 'false'):
                        if path.exists():
                            raise ValueError(f'{path}: unexpected Intel Setup archive')
                        continue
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
