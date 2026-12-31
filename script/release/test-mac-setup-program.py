#!/usr/bin/env python3
"""Exercise Setup's executable preparation with synthetic Mach-O files."""

from pathlib import Path
import stat
import struct
import subprocess
import sys
import tempfile
import unittest
import uuid


SCRIPT = Path(__file__).with_name('mac-setup-program.py').resolve()
ARM64 = 0x0100000C
X86_64 = 0x01000007
APP = b'alfonso-program-kind:app       '
SETUP = b'alfonso-program-kind:setup     '
BUILD_ID = uuid.UUID('4b27528e-157e-38f8-b483-06641dd1ee97')
UUID_COMMAND = struct.pack('<II', 0x1B, 24) + BUILD_ID.bytes
# Put another command before LC_UUID so assuming a fixed UUID offset fails.
SOURCE_VERSION = struct.pack('<IIQ', 0x2A, 16, 0)
PAYLOAD = b'data before ' + APP + b' and data after'


def image(cpu=ARM64, commands=(SOURCE_VERSION, UUID_COMMAND), payload=PAYLOAD):
    size = 72 + sum(map(len, commands))
    header = struct.pack('<8I', 0xFEEDFACF, cpu, 0, 2, 1 + len(commands), size, 0, 0)
    segment = struct.pack('<II16s4Q4I', 0x19, 72, b'__TEXT', 0, 4096,
                          0, len(header) + size + len(payload), 5, 5, 0, 0)
    return header + segment + b''.join(commands) + payload


class MacSetupProgram(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.source = self.root / 'alfonso-desktop'
        self.target = self.root / 'alfonso-setup'

    def prepare(self, target=None):
        return subprocess.run([sys.executable, SCRIPT, self.source, target or self.target],
                              capture_output=True, text=True, timeout=10)

    def refused(self, binary, reason):
        self.source.write_bytes(binary)
        result = self.prepare()
        self.assertEqual(result.returncode, 1, result)
        self.assertIn(reason, result.stderr)
        self.assertFalse(self.target.exists())
        self.assertEqual(self.source.read_bytes(), binary)

    def test_prepares_each_architecture_without_changing_the_source(self):
        for cpu in (ARM64, X86_64):
            with self.subTest(cpu=cpu):
                original = image(cpu)
                self.source.write_bytes(original)
                self.target.write_bytes(b'old target')
                result = self.prepare()
                self.assertEqual(result.returncode, 0, result)
                copied = self.target.read_bytes()
                expected_id = uuid.uuid5(BUILD_ID, 'io.cortexkit.alfonso.setup')
                self.assertNotEqual(expected_id, BUILD_ID)
                expected = original.replace(BUILD_ID.bytes, expected_id.bytes).replace(APP, SETUP)
                self.assertEqual(copied, expected)
                self.assertEqual(self.source.read_bytes(), original)
                self.assertEqual(stat.S_IMODE(self.target.stat().st_mode), 0o755)
                result = self.prepare()
                self.assertEqual(result.returncode, 0, result)
                self.assertEqual(self.target.read_bytes(), copied)

    def test_refuses_universal_wrong_endian_32_bit_and_unsupported_cpu(self):
        for magic in ('cafebabe', 'bebafeca', 'cafebabf', 'bfbafeca', 'feedfacf', 'cefaedfe'):
            with self.subTest(magic=magic):
                self.refused(bytes.fromhex(magic) + image()[4:], 'expected a thin')
        self.refused(image(cpu=7), 'expected a thin')

    def test_refuses_truncated_header_commands_and_segment(self):
        binary = image()
        self.refused(binary[:31], 'truncated Mach-O header')
        self.refused(binary[:32 + 72 + 16 + 23], 'truncated Mach-O load commands')
        self.refused(binary[:-1], 'truncated Mach-O segment')

    def test_refuses_load_commands_outside_sizeofcmds(self):
        binary = bytearray(image())
        struct.pack_into('<I', binary, 16, 4)  # One more command than fits.
        self.refused(binary, 'load command header exceeds sizeofcmds')
        struct.pack_into('<I', binary, 16, 2)  # Leaves the UUID command unread.
        self.refused(binary, 'load commands do not fill sizeofcmds')
        struct.pack_into('<I', binary, 16, 3)
        for size in (0, 7, 17, 256):
            with self.subTest(size=size):
                struct.pack_into('<I', binary, 32 + 72 + 4, size)
                self.refused(binary, 'invalid Mach-O load command size')

    def test_refuses_missing_duplicate_or_malformed_uuid_command(self):
        self.refused(image(commands=(SOURCE_VERSION,)), 'exactly one LC_UUID')
        self.refused(image(commands=(UUID_COMMAND, UUID_COMMAND)), 'exactly one LC_UUID')
        malformed = struct.pack('<II', 0x1B, 16) + BUILD_ID.bytes[:8]
        self.refused(image(commands=(malformed,)), 'invalid LC_UUID size')

    def test_refuses_missing_duplicate_or_misplaced_app_marker(self):
        self.refused(image(payload=SETUP), 'exactly one app marker')
        self.refused(image(payload=APP + APP), 'exactly one app marker')
        other = struct.pack('<II', 0x2A, 40) + APP + b'\0'
        self.refused(image(commands=(UUID_COMMAND, other), payload=b''), 'exactly one app marker')

    def test_refuses_source_as_target_including_aliases(self):
        original = image()
        self.source.write_bytes(original)
        symlink = self.root / 'symlink'
        symlink.symlink_to(self.source)
        hardlink = self.root / 'hardlink'
        hardlink.hardlink_to(self.source)
        for path in (self.source, symlink, hardlink):
            with self.subTest(path=path.name):
                result = self.prepare(path)
                self.assertEqual(result.returncode, 1, result)
                self.assertIn('target is the source file', result.stderr)
                self.assertEqual(path.read_bytes(), original)
                self.assertEqual(path.stat().st_ino, self.source.stat().st_ino)
        self.assertTrue(symlink.is_symlink())

    def test_failed_validation_keeps_old_target(self):
        self.source.write_bytes(image(payload=b'no marker'))
        old = b'previous executable'
        self.target.write_bytes(old)
        result = self.prepare()
        self.assertEqual(result.returncode, 1, result)
        self.assertIn('exactly one app marker', result.stderr)
        self.assertEqual(self.target.read_bytes(), old)

    def test_failed_install_cleans_up_temporary_copy(self):
        self.source.write_bytes(image())
        self.target.mkdir()
        before = set(self.root.iterdir())
        result = self.prepare()
        self.assertEqual(result.returncode, 1, result)
        self.assertTrue(self.target.is_dir())
        self.assertEqual(set(self.root.iterdir()), before)


if __name__ == '__main__':
    unittest.main()
