"""Exercise the negative cases of the finished-archive check."""

from pathlib import Path
import runpy
import tempfile
import unittest
import zipfile


CHECK = runpy.run_path(str(Path(__file__).with_name('check-setup-archives.py')))['check']
TEXT = 'License texts: caf\u00e9\r\n'.encode()
EXE = b'PE fixture\0' + TEXT + b'\0'


class FinishedSetup(unittest.TestCase):
    def setUp(self):
        self.dist = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.notices = self.dist / 'notices.md'
        self.notices.write_bytes(TEXT)
        self.write_zip('desktop', {'Alfonso.exe': EXE})
        self.write_zip('setup', {'Alfonso Setup.exe': EXE})

    def write_zip(self, product, members):
        with zipfile.ZipFile(self.dist / f'alfonso-{product}-windows-arm64.zip', 'w') as archive:
            for name, contents in members.items():
                archive.writestr(name, contents)

    def check(self):
        CHECK('windows-arm64', self.dist, self.dist, self.notices)

    def test_exact_license_text_in_the_shared_program_passes(self):
        self.check()

    def test_rejects_ck_in_either_product_even_under_a_folder(self):
        for product, executable, forbidden in (
            ('desktop', 'Alfonso.exe', 'helpers/ck'),
            ('setup', 'Alfonso Setup.exe', 'CK.EXE'),
        ):
            with self.subTest(product=product):
                self.write_zip(product, {executable: EXE, forbidden: b'bootstrap'})
                with self.assertRaisesRegex(ValueError, 'forbidden member'):
                    self.check()
                self.write_zip(product, {executable: EXE})

    def test_rejects_second_windows_setup_zip_member(self):
        self.write_zip('setup', {'Alfonso Setup.exe': EXE, 'README.md': b'not part of Setup'})
        with self.assertRaisesRegex(ValueError, 'expected only Alfonso Setup.exe'):
            self.check()

    def test_rejects_a_different_setup_executable(self):
        self.write_zip('setup', {'Alfonso Setup.exe': EXE + b'changed'})
        with self.assertRaisesRegex(ValueError, 'Setup program differs from the app archive'):
            self.check()

    def test_rejects_license_text_that_differs_by_one_byte(self):
        self.notices.write_bytes(TEXT.replace(b'\r', b''))
        with self.assertRaisesRegex(ValueError, 'exact generated license texts'):
            self.check()


if __name__ == '__main__':
    unittest.main()
