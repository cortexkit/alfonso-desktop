#!/usr/bin/env python3
"""Exercise the release check on synthetic PE images without Windows tools."""

from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import unittest


CHECK = Path(__file__).with_name("check-windows-runtime.py").resolve()
ROOT = CHECK.parents[2]
ICON = (ROOT / "assets/icon/Alfonso.ico").read_bytes()
MANIFEST = (ROOT / "assets/windows/Alfonso.manifest").read_bytes()
BINARIES = ("alfonso-desktop.exe", "alfonso-launcher.exe", "alfonso-desktop-pdf.exe")


def crate_version(manifest):
    """The version a program's own crate has, which its file must show."""
    return re.search(r'(?m)^version = "([^"]+)"', (ROOT / manifest).read_text(encoding="utf-8"))[1]


VERSIONS = {
    "alfonso-desktop.exe": crate_version("Cargo.toml"),
    "alfonso-launcher.exe": crate_version("crates/launcher/Cargo.toml"),
    # The check compares no version for it.
    "alfonso-desktop-pdf.exe": "0.1.0",
}
PE = 0x80
OPTIONAL = PE + 24
SECTIONS = OPTIONAL + 0xF0
IMPORT_DIRECTORY = OPTIONAL + 112 + 8
RESOURCE_DIRECTORY = OPTIONAL + 112 + 2 * 8
DELAY_DIRECTORY = OPTIONAL + 112 + 13 * 8


def version_node(key, value=b"", children=(), text=False):
    """Build one VERSIONINFO node, including its required 32-bit alignment."""
    node = bytearray(6)
    node += key.encode("utf-16-le") + b"\0\0"
    while len(node) % 4:
        node.append(0)
    node += value
    while len(node) % 4:
        node.append(0)
    for child in children:
        node += child
        while len(node) % 4:
            node.append(0)
    struct.pack_into("<HHH", node, 0, len(node), len(value) // 2 if text else len(value), int(text))
    return bytes(node)


def version_bytes(version, metadata=None):
    major, minor, patch = (int(part) for part in version.split("."))
    ms, ls = major << 16 | minor, patch << 16
    fixed = struct.pack(
        "<13I", 0xFEEF04BD, 0x10000, ms, ls, ms, ls, 0x3F, 0, 0x40004, 1, 0, 0, 0,
    )
    properties = {
        "ProductName": "Alfonso",
        "FileDescription": "Alfonso",
        "CompanyName": "CortexKit",
        "FileVersion": version,
        "ProductVersion": version,
    }
    properties.update(metadata or {})
    strings = [
        version_node(key, (value + "\0").encode("utf-16-le"), text=True)
        for key, value in properties.items()
    ]
    table = version_node("000004b0", children=strings, text=True)
    string_file = version_node("StringFileInfo", children=[table], text=True)
    translation = version_node("Translation", struct.pack("<HH", 0, 1200))
    var_file = version_node("VarFileInfo", children=[translation])
    return version_node("VS_VERSION_INFO", fixed, [string_file, var_file])


def resource_section(icon, version, metadata, manifest):
    """Lay out the resource tree as it appears in a Windows executable."""
    count, = struct.unpack_from("<H", icon, 4)
    group = bytearray(icon[:6])
    images = {}
    for index in range(count):
        entry = icon[6 + 16 * index:6 + 16 * (index + 1)]
        size, offset = struct.unpack_from("<II", entry, 8)
        image_id = index + 1
        group += entry[:12] + struct.pack("<H", image_id)
        images[image_id] = {0: icon[offset:offset + size]}
    tree = {
        3: images,
        14: {1: {0: bytes(group)}},
        16: {1: {0: version_bytes(version, metadata)}},
    }
    if manifest is not None:
        tree[24] = {1: {0: manifest}}
    blob = bytearray()

    def align():
        while len(blob) % 4:
            blob.append(0)

    def directory(table, level):
        align()
        start = len(blob)
        blob.extend(struct.pack("<IIHHHH", 0, 0, 0, 0, 0, len(table)))
        blob.extend(bytes(8 * len(table)))
        for index, (name, child) in enumerate(sorted(table.items())):
            entry = start + 16 + 8 * index
            struct.pack_into("<I", blob, entry, name)
            if level < 2:
                target = directory(child, level + 1) | 0x80000000
                struct.pack_into("<I", blob, entry + 4, target)
            else:
                data_entry = len(blob)
                blob.extend(bytes(16))
                align()
                payload = len(blob)
                blob.extend(child)
                struct.pack_into("<I", blob, entry + 4, data_entry)
                struct.pack_into("<IIII", blob, data_entry, 0x3000 + payload, len(child), 0, 0)
        return start

    directory(tree, 0)
    return bytes(blob)


def executable(arch, normal=b"KERNEL32.dll", delay=b"VERSION.dll", resources=True,
               version="0.1.0", icon=None, metadata=None, manifest=MANIFEST):
    resource = resource_section(ICON if icon is None else icon, version, metadata, manifest) if resources else b""
    resource_raw = (len(resource) + 0x1FF) & ~0x1FF if resource else 0
    data = bytearray(0x800 + resource_raw)

    def pack(fmt, at, *values):
        struct.pack_into("<" + fmt, data, at, *values)

    machine, code = {"x64": (0x8664, b"\xc3"), "arm64": (0xAA64, b"\xc0\x03\x5f\xd6")}[arch]
    data[:2] = b"MZ"
    pack("I", 0x3C, PE)
    data[PE:PE + 4] = b"PE\0\0"
    pack("HHIIIHH", PE + 4, machine, 3 if resource else 2, 0, 0, 0, 0xF0, 0x22)
    image_size = 0x3000 + ((len(resource) + 0xFFF) & ~0xFFF) if resource else 0x3000
    pack("HBBIIIIIQII", OPTIONAL, 0x20B, 14, 0, 0x200, 0x400, 0, 0x1000, 0x1000,
         0x140000000, 0x1000, 0x200)
    pack("HHHHHHIIIIHH", OPTIONAL + 40, 6, 0, 0, 0, 6, 0, 0, image_size, 0x200, 0, 3, 0)
    pack("QQQQII", OPTIONAL + 72, 0x100000, 0x1000, 0x100000, 0x1000, 0, 16)
    pack("8sIIIIIIHHI", SECTIONS, b".text", 0x80, 0x1000, 0x200, 0x200, 0, 0, 0, 0, 0x60000020)
    pack("8sIIIIIIHHI", SECTIONS + 40, b".idata", 0x400, 0x2000, 0x400, 0x400, 0, 0, 0, 0, 0xC0000040)
    if resource:
        pack("8sIIIIIIHHI", SECTIONS + 80, b".rsrc", len(resource), 0x3000, resource_raw, 0x800,
             0, 0, 0, 0, 0x40000040)
        pack("II", RESOURCE_DIRECTORY, 0x3000, len(resource))
        data[0x800:0x800 + len(resource)] = resource
    data[0x200:0x200 + len(code)] = code
    marker = b"VCRUNTIME140.dll\0MSVCP140.dll\0"
    data[0x240:0x240 + len(marker)] = marker

    if normal is not None:
        pack("II", IMPORT_DIRECTORY, 0x2000, 40)
        pack("5I", 0x400, 0x2110, 0, 0, 0x2080, 0x2100)
        data[0x480:0x480 + len(normal)] = normal
        pack("Q", 0x500, 0x2180)
        pack("Q", 0x510, 0x2180)
        data[0x582:0x58F] = b"GetLastError\0"
    if delay is not None:
        pack("II", DELAY_DIRECTORY, 0x2040, 64)
        pack("8I", 0x440, 1, 0x20C0, 0x2140, 0x2120, 0x2130, 0, 0, 0)
        data[0x4C0:0x4C0 + len(delay)] = delay
        pack("Q", 0x520, 0x140001000)
        pack("Q", 0x530, 0x21A0)
        data[0x5A2:0x5B6] = b"GetFileVersionInfoW\0"
    return data



def changed(data, offset, value, fmt="I"):
    copy = bytearray(data)
    struct.pack_into("<" + fmt, copy, offset, value)
    return copy


class RuntimeCheck(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="windows-runtime-")
        self.addCleanup(scratch.cleanup)
        self.source = Path(scratch.name) / "build output"
        self.source.mkdir()
        self.write_binaries("x64")

    def write_binaries(self, arch, **imports):
        for name in BINARIES:
            (self.source / name).write_bytes(executable(arch, version=VERSIONS[name], **imports))

    def run_check(self, arch="x64"):
        return subprocess.run([sys.executable, CHECK, self.source, arch], capture_output=True, text=True, timeout=15)

    def rejects_image(self, image, message, binary=BINARIES[0]):
        (self.source / binary).write_bytes(image)
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result)
        self.assertIn(f"{self.source / binary}: {message}", result.stderr)

    def test_accepts_both_targets_and_ignores_embedded_runtime_strings(self):
        for arch in ("x64", "arm64"):
            with self.subTest(arch=arch):
                self.write_binaries(arch)
                result = self.run_check(arch)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(len(result.stdout.splitlines()), len(BINARIES))
                for binary in BINARIES:
                    self.assertIn(f"{self.source / binary}: {arch} PE", result.stdout)

    def test_accepts_absent_import_directories(self):
        self.write_binaries("x64", normal=None, delay=None)
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_setup_requires_the_signed_in_users_execution_level(self):
        for arch in ("x64", "arm64"):
            self.write_binaries(arch)
            for manifest, why in [
                (None, "missing application manifest 1"),
                (b"<", "invalid application manifest"),
                (MANIFEST.replace(b'asInvoker', b'requireAdministrator'), "must run asInvoker"),
                (MANIFEST.replace(b'false', b'true'), "must run asInvoker"),
                (MANIFEST.replace(b'asm.v3', b'asm.v1'), "must run asInvoker"),
            ]:
                with self.subTest(arch=arch, why=why):
                    app = BINARIES[0]
                    (self.source / app).write_bytes(executable(arch, version=VERSIONS[app], manifest=manifest))
                    result = self.run_check(arch)
                    self.assertEqual(result.returncode, 1, result)
                    self.assertIn(why, result.stderr)

    def test_requires_all_three_programs(self):
        for binary in BINARIES:
            with self.subTest(binary=binary):
                path = self.source / binary
                path.unlink()
                result = self.run_check()
                self.assertEqual(result.returncode, 1, result)
                self.assertIn(f"Missing release binary: {path}", result.stderr)
                path.write_bytes(executable("x64"))

    def test_rejects_input_that_cannot_be_read_as_a_file(self):
        (self.source / BINARIES[0]).unlink()
        (self.source / BINARIES[0]).mkdir()
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result)
        self.assertIn(f"{self.source / BINARIES[0]}:", result.stderr)

    def test_rejects_wrong_machine_in_one_program(self):
        self.rejects_image(executable("arm64"), "wrong machine 0xaa64 (expected x64)", BINARIES[1])

    def test_rejects_invalid_image_headers_and_sections(self):
        image = executable("x64")
        for bad, message in (
            (b"fake PE app\n", "invalid DOS header"),
            (image[:PE + 3], "invalid PE header"),
            (image[:SECTIONS + 40], "truncated PE headers"),
            (changed(image, OPTIONAL, 0x10B, "H"), "expected a PE32+ optional header"),
            (changed(image, OPTIONAL + 108, 17), "truncated data directory array"),
            (image[:-1], "invalid section file range"),
            (changed(image, SECTIONS + 40 + 20, 0x200), "overlapping sections"),
        ):
            with self.subTest(message=message):
                self.rejects_image(bad, message)

    def test_rejects_malformed_import_directories(self):
        image = executable("x64")
        for offset, value, message in (
            (IMPORT_DIRECTORY, 0, "invalid import directory"),
            (IMPORT_DIRECTORY, 0x23FF, "import directory is not in a file-backed section"),
            (IMPORT_DIRECTORY + 4, 20, "unterminated import directory"),
            (DELAY_DIRECTORY + 4, 32, "unterminated delay import directory"),
            (0x440, 2, "unsupported delay import descriptor attributes"),
            (0x40C, 0x23FF, "empty or unterminated import DLL name"),
            (0x444, 0x2400, "delay import DLL name is not in a file-backed section"),
        ):
            with self.subTest(message=message):
                self.rejects_image(changed(image, offset, value), message)

    def test_rejects_runtime_in_import_table(self):
        for name in (b"VcRuntime140.DLL", b"MSVCP140_1.dll", b"msvcr120d.dll", b"api-ms-win-crt-heap-l1-1-0.dll"):
            with self.subTest(name=name):
                self.rejects_image(executable("x64", normal=name),
                                   f"unexpected dynamic MSVC runtime dependencies: import: {name.decode()}")

    def test_rejects_runtime_in_delay_import_table(self):
        self.write_binaries("arm64")
        path = self.source / BINARIES[2]
        path.write_bytes(executable("arm64", delay=b"ucrtbased.dll"))
        result = self.run_check("arm64")
        self.assertEqual(result.returncode, 1, result)
        self.assertIn(f"{path}: unexpected dynamic MSVC runtime dependencies: delay import: ucrtbased.dll",
                      result.stderr)

    def test_rejects_app_and_launcher_without_an_icon_resource(self):
        for binary in BINARIES[:2]:
            with self.subTest(binary=binary):
                self.write_binaries("x64")
                path = self.source / binary
                path.write_bytes(executable("x64", resources=False))
                result = self.run_check()
                self.assertEqual(result.returncode, 1, result)
                self.assertIn(f"{path}: missing group icon resource 1", result.stderr)

    def test_rejects_icon_resource_bytes_that_differ_from_the_asset(self):
        changed_icon = bytearray(ICON)
        changed_icon[-1] ^= 0xFF
        path = self.source / BINARIES[0]
        path.write_bytes(executable("x64", icon=bytes(changed_icon)))
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result)
        self.assertIn(f"{path}: icon resource 1 differs from assets/icon/Alfonso.ico", result.stderr)

    def test_rejects_a_numeric_version_other_than_the_crates(self):
        for binary in BINARIES[:2]:
            with self.subTest(binary=binary):
                self.write_binaries("x64")
                path = self.source / binary
                path.write_bytes(executable("x64", version="9.8.7"))
                result = self.run_check()
                self.assertEqual(result.returncode, 1, result)
                self.assertIn(f"{path}: FILEVERSION does not match crate version {VERSIONS[binary]}", result.stderr)

    def test_rejects_wrong_properties_metadata(self):
        cases = (
            ("ProductName", "Not Alfonso"),
            ("FileDescription", "Not Alfonso"),
            ("CompanyName", "Not CortexKit"),
            ("FileVersion", "9.8.7"),
            ("ProductVersion", "9.8.7"),
        )
        for key, wrong in cases:
            with self.subTest(key=key):
                self.write_binaries("x64")
                path = self.source / BINARIES[1]
                path.write_bytes(executable("x64", version=VERSIONS[BINARIES[1]], metadata={key: wrong}))
                result = self.run_check()
                self.assertEqual(result.returncode, 1, result)
                self.assertIn(f"{path}: version property {key} is {wrong!r}", result.stderr)


if __name__ == "__main__":
    unittest.main()
