"""Exercise the PowerShell packager with small files on either host system."""

import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import zipfile


SCRIPTS = Path(__file__).resolve().parent
NOTICES = 'THIRD-PARTY-NOTICES.md'
TEXT = 'License texts fixture: caf\u00e9\n'.encode()
APP = b'fake PE app\0' + TEXT


class WindowsPackaging(unittest.TestCase):
    def setUp(self):
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.source = self.work / 'build output'
        self.dist = self.work / 'dist'
        self.source.mkdir()
        self.files = {
            'Alfonso.exe': APP,
            'alfonso-desktop-pdf.exe': b'fake PE PDF reader\n',
            'alfonso-launcher.exe': b'fake PE launcher\n',
            NOTICES: TEXT,
        }
        for name, contents in self.files.items():
            (self.source / ('alfonso-desktop.exe' if name == 'Alfonso.exe' else name)).write_bytes(contents)
        self.files['Alfonso.ico'] = (SCRIPTS / '../../assets/icon/Alfonso.ico').read_bytes()

    def package(self, arch, *args, error=None):
        result = subprocess.run([
            'pwsh', '-NoProfile', '-File', str(SCRIPTS / 'package-windows-archives.ps1'),
            '-SourceDirectory', str(self.source), '-DistDirectory', str(self.dist), '-Arch', arch, *args,
        ], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors='replace')
        if error is None:
            self.assertEqual(result.returncode, 0, result.stdout)
        else:
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn(error, result.stdout)
            self.assertFalse(self.dist.exists())

    def archive(self, name, files):
        archive = self.dist / name
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        self.assertEqual((self.dist / (name + '.sha256')).read_bytes(), f'{digest}  {name}\n'.encode())
        with zipfile.ZipFile(archive) as zipped:
            self.assertCountEqual(zipped.namelist(), files)
            for entry, content in files.items():
                self.assertEqual(zipped.read(entry), content)

    def test_packs_desktop_and_single_member_setup_zips_for_both_architectures(self):
        for arch in ('x64', 'arm64'):
            with self.subTest(arch=arch):
                self.package(arch)
                self.package(arch, '-Setup', 'zip')
                self.archive(f'alfonso-desktop-windows-{arch}.zip', self.files)
                self.archive(f'alfonso-setup-windows-{arch}.zip', {'Alfonso Setup.exe': APP})
                self.assertFalse((self.dist / f'alfonso-setup-windows-{arch}.exe').exists())
                subprocess.run([
                    sys.executable, SCRIPTS / 'check-setup-archives.py', f'windows-{arch}',
                    self.dist, self.source, self.source / NOTICES,
                ], check=True)

    def test_setup_zip_and_bare_executable_need_no_neighbors(self):
        for name in (NOTICES, 'alfonso-desktop-pdf.exe', 'alfonso-launcher.exe'):
            (self.source / name).unlink()
        for arch in ('x64', 'arm64'):
            with self.subTest(arch=arch):
                self.package(arch, '-Setup', 'exe')
                self.assertFalse((self.dist / f'alfonso-setup-windows-{arch}.zip').exists())
                self.assertEqual((self.dist / f'alfonso-setup-windows-{arch}.exe').read_bytes(), APP)
                self.package(arch, '-Setup', 'zip')
                self.archive(f'alfonso-setup-windows-{arch}.zip', {'Alfonso Setup.exe': APP})

    def test_update_refuses_missing_pdf_reader(self):
        (self.source / 'alfonso-desktop-pdf.exe').unlink()
        self.package('arm64', error='Missing release binary:')

    def test_update_refuses_missing_notices(self):
        (self.source / NOTICES).unlink()
        self.package('arm64', error='Missing license texts:')


if __name__ == '__main__':
    unittest.main()
