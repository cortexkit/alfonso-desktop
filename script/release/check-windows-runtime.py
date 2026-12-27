#!/usr/bin/env python3
"""Check Windows executables' runtime imports, privileges, icon and version resources."""

import argparse
from pathlib import Path, PureWindowsPath
import re
import struct
import sys
import xml.etree.ElementTree as ET


MACHINES = {"x64": 0x8664, "arm64": 0xAA64}
BINARIES = ("alfonso-desktop.exe", "alfonso-launcher.exe", "alfonso-desktop-pdf.exe")
ROOT = Path(__file__).resolve().parent.parent.parent
MANIFESTS = {
    "alfonso-desktop.exe": ROOT / "Cargo.toml",
    "alfonso-launcher.exe": ROOT / "crates/launcher/Cargo.toml",
}
ICON = ROOT / "assets/icon/Alfonso.ico"
RT_ICON = 3
RT_GROUP_ICON = 14
RT_VERSION = 16
RT_MANIFEST = 24
RESOURCE_DIRECTORY = 2
HIGH_BIT = 0x80000000
OFFSET_MASK = 0x7FFFFFFF
RUNTIME = re.compile(
    r"^(?:vcruntime|msvcp|msvcr|msvcm|concrt|vccorlib|vcomp|ucrtbase|api-ms-win-crt-|(?:atl|mfc|mfcm)\d)"
)
IMPORT_DESCRIPTOR = struct.Struct("<5I")
DELAY_DESCRIPTOR = struct.Struct("<8I")


class ImageError(ValueError):
    pass


def require(condition, reason):
    if not condition:
        raise ImageError(reason)


def disjoint(ranges):
    ordered = sorted(ranges)
    return all(end <= start for (_, end), (start, _) in zip(ordered, ordered[1:]))


class Image:
    def __init__(self, data, arch):
        self.data = data
        require(len(data) >= 64 and data[:2] == b"MZ", "invalid DOS header")
        pe, = struct.unpack_from("<I", data, 0x3C)
        require(64 <= pe <= len(data) - 24 and data[pe:pe + 4] == b"PE\0\0", "invalid PE header")
        machine, count, _, _, _, optional_size, flags = struct.unpack_from("<HHIIIHH", data, pe + 4)
        require(machine == MACHINES[arch], f"wrong machine 0x{machine:04x} (expected {arch})")
        require(flags & 0x0002 and not flags & 0x2000, "not an executable program image")
        require(1 <= count <= 96, "invalid section count")

        optional = pe + 24
        sections = optional + optional_size
        require(optional_size >= 112 and sections + 40 * count <= len(data), "truncated PE headers")
        magic, = struct.unpack_from("<H", data, optional)
        require(magic == 0x20B, "expected a PE32+ optional header")
        entry, = struct.unpack_from("<I", data, optional + 16)
        image_size, header_size = struct.unpack_from("<II", data, optional + 56)
        require(sections + 40 * count <= header_size <= len(data) and header_size < image_size,
                "invalid header or image size")
        self.directory_count, = struct.unpack_from("<I", data, optional + 108)
        require(112 + 8 * self.directory_count <= optional_size, "truncated data directory array")
        self.directories = optional + 112

        self.sections = []
        virtual_ranges = []
        raw_ranges = []
        for offset in range(sections, sections + 40 * count, 40):
            virtual_size, rva, raw_size, raw = struct.unpack_from("<IIII", data, offset + 8)
            section_flags, = struct.unpack_from("<I", data, offset + 36)
            size = max(virtual_size, raw_size)
            if size:
                require(header_size <= rva and rva + size <= image_size, "invalid section RVA range")
                virtual_ranges.append((rva, rva + size))
            if raw_size:
                require(header_size <= raw and raw + raw_size <= len(data), "invalid section file range")
                raw_ranges.append((raw, raw + raw_size))
                backed = min(virtual_size or raw_size, raw_size)
                self.sections.append((rva, raw, backed, section_flags))
        require(disjoint(virtual_ranges) and disjoint(raw_ranges), "overlapping sections")
        require(any(rva <= entry < rva + size and flags & 0x20000000
                    for rva, _, size, flags in self.sections), "invalid executable entry point")

    def file_range(self, rva, size, what):
        # A section may end in zero-filled memory with no bytes in the file.
        for base, offset, backed, _ in self.sections:
            if base <= rva and rva + size <= base + backed:
                return offset + rva - base, offset + backed
        raise ImageError(f"{what} is not in a file-backed section")

    def dll_name(self, rva, what):
        start, limit = self.file_range(rva, 1, f"{what} DLL name")
        end = self.data.find(b"\0", start, limit)
        require(end > start, f"empty or unterminated {what} DLL name")
        name = self.data[start:end]
        require(all(0x20 <= byte < 0x7F for byte in name), f"invalid {what} DLL name")
        return name.decode("ascii")

    def imports(self, index, descriptor, what):
        if index >= self.directory_count:
            return
        rva, size = struct.unpack_from("<II", self.data, self.directories + 8 * index)
        if rva == size == 0:
            return
        require(rva and size >= descriptor.size, f"invalid {what} directory")
        start, _ = self.file_range(rva, size, f"{what} directory")
        for offset in range(start, start + size - descriptor.size + 1, descriptor.size):
            fields = descriptor.unpack_from(self.data, offset)
            if not any(fields):
                return
            if descriptor is DELAY_DESCRIPTOR:
                attributes, name, _, address_table, lookup_table, _, _, _ = fields
                # The delay descriptor has 32-bit fields even in PE32+. Modern
                # MSVC stores RVAs; reject older VA-based descriptors rather than
                # treating their addresses as RVAs and missing an import.
                require(attributes == 1, "unsupported delay import descriptor attributes")
                self.file_range(lookup_table, 8, f"{what} lookup table")
            else:
                lookup_table, _, _, name, address_table = fields
                if lookup_table:
                    self.file_range(lookup_table, 8, f"{what} lookup table")
            self.file_range(address_table, 8, f"{what} address table")
            yield self.dll_name(name, what)
        raise ImageError(f"unterminated {what} directory")

    def resource_root(self):
        if self.directory_count <= RESOURCE_DIRECTORY:
            raise ImageError("missing group icon resource 1")
        rva, size = struct.unpack_from("<II", self.data, self.directories + 8 * RESOURCE_DIRECTORY)
        require(rva and size >= 16, "missing group icon resource 1")
        self.file_range(rva, size, "resource directory")
        return rva

    def resource_entries(self, base, offset):
        """Numeric resource names, with named entries represented by None."""
        rva = base + offset
        start, _ = self.file_range(rva, 16, "resource directory")
        _, _, _, _, named, numbered = struct.unpack_from("<IIHHHH", self.data, start)
        count = named + numbered
        size = 16 + count * 8
        self.file_range(rva, size, "resource directory entries")
        for index in range(count):
            name, target = struct.unpack_from("<II", self.data, start + 16 + index * 8)
            yield (None if name & HIGH_BIT else name), target

    def resource_type(self, base, resource_type, what):
        entries = list(self.resource_entries(base, 0))
        matches = [target for name, target in entries if name == resource_type]
        require(len(matches) == 1, f"missing {what}")
        require(matches[0] & HIGH_BIT, f"invalid {what} type directory")
        return list(self.resource_entries(base, matches[0] & OFFSET_MASK))

    def resource_data(self, base, resource_type, name, what):
        names = self.resource_type(base, resource_type, what)
        if resource_type == RT_GROUP_ICON:
            # Explorer chooses the first application icon. Ours must be numeric
            # ID 1, the same resource the UI framework loads into each window.
            require(names and names[0][0] == 1, "first group icon resource must have ID 1")
        matches = [target for key, target in names if key == name]
        require(len(matches) == 1, f"missing {what}")
        require(matches[0] & HIGH_BIT, f"invalid {what} name directory")
        languages = list(self.resource_entries(base, matches[0] & OFFSET_MASK))
        require(languages, f"missing {what} language resource")
        target = languages[0][1]
        require(not target & HIGH_BIT, f"invalid {what} data entry")
        start, _ = self.file_range(base + target, 16, f"{what} data entry")
        rva, size, _, _ = struct.unpack_from("<IIII", self.data, start)
        start, _ = self.file_range(rva, size, what)
        return self.data[start:start + size]


def aligned(offset):
    return (offset + 3) & ~3


def version_node(data, offset, limit):
    """One VERSIONINFO node; text value lengths count UTF-16 code units."""
    require(offset + 6 <= limit <= len(data), "truncated version resource")
    length, value_length, kind = struct.unpack_from("<HHH", data, offset)
    end = offset + length
    require(length >= 6 and end <= limit, "invalid version resource node length")
    key_start = offset + 6
    key_end = next((at for at in range(key_start, end - 1, 2) if data[at:at + 2] == b"\0\0"), None)
    require(key_end is not None, "unterminated version resource key")
    try:
        key = data[key_start:key_end].decode("utf-16-le")
    except UnicodeDecodeError as error:
        raise ImageError("invalid version resource key") from error
    value_start = aligned(key_end + 2)
    value_size = value_length * 2 if kind == 1 else value_length
    require(value_start + value_size <= end, "invalid version resource value length")
    return {
        "key": key,
        "kind": kind,
        "value": (value_start, value_size),
        "children": aligned(value_start + value_size),
        "end": end,
    }


def version_children(data, node):
    offset = node["children"]
    while offset < node["end"]:
        # Every child starts on a 32-bit boundary; up to three zero bytes of
        # padding may remain after the last one.
        if not any(data[offset:node["end"]]):
            return
        child = version_node(data, offset, node["end"])
        yield child
        offset = aligned(child["end"])


def version_resource(data):
    root = version_node(data, 0, len(data))
    require(root["key"] == "VS_VERSION_INFO", "version resource 1 has the wrong root key")
    start, size = root["value"]
    require(size == 52, "version resource 1 has no VS_FIXEDFILEINFO")
    fixed = struct.unpack_from("<13I", data, start)
    require(fixed[0] == 0xFEEF04BD, "version resource 1 has an invalid VS_FIXEDFILEINFO signature")

    properties = {}
    string_files = [node for node in version_children(data, root) if node["key"] == "StringFileInfo"]
    require(string_files, "version resource 1 has no StringFileInfo")
    for string_file in string_files:
        for table in version_children(data, string_file):
            for prop in version_children(data, table):
                require(prop["kind"] == 1, f"version property {prop['key']} is not text")
                start, size = prop["value"]
                require(size % 2 == 0, f"version property {prop['key']} has an odd byte length")
                try:
                    text = data[start:start + size].decode("utf-16-le")
                except UnicodeDecodeError as error:
                    raise ImageError(f"version property {prop['key']} is not UTF-16") from error
                require(text.endswith("\0"), f"version property {prop['key']} is not null-terminated")
                value = text[:-1]
                require("\0" not in value, f"version property {prop['key']} contains a null")
                if prop["key"] in properties:
                    require(properties[prop["key"]] == value, f"conflicting version property {prop['key']}")
                properties[prop["key"]] = value
    return fixed, properties


def check_resources(image, expected_icon, version):
    base = image.resource_root()
    group = image.resource_data(base, RT_GROUP_ICON, 1, "group icon resource 1")
    require(len(group) >= 6, "truncated group icon resource 1")
    reserved, kind, count = struct.unpack_from("<HHH", group)
    require(
        reserved == 0 and kind == 1 and count and len(group) == 6 + 14 * count,
        "invalid group icon resource 1",
    )

    # A Windows executable stores each image under RT_ICON and its directory
    # under RT_GROUP_ICON. Recreate the ICO file's image offsets in group order;
    # equality with the finished asset then covers every image byte as well as
    # its dimensions, colour depth and order.
    rebuilt = bytearray(group[:6])
    images = bytearray()
    image_offset = 6 + 16 * count
    for index in range(count):
        entry = group[6 + 14 * index:6 + 14 * (index + 1)]
        image_id, = struct.unpack_from("<H", entry, 12)
        what = f"image {image_id} referenced by group icon resource 1"
        pixels = image.resource_data(base, RT_ICON, image_id, what)
        rebuilt += entry[:12] + struct.pack("<I", image_offset)
        images += pixels
        image_offset += len(pixels)
    rebuilt += images
    require(bytes(rebuilt) == expected_icon, "icon resource 1 differs from assets/icon/Alfonso.ico")

    version_data = image.resource_data(base, RT_VERSION, 1, "version resource 1")
    fixed, properties = version_resource(version_data)
    major, minor, patch = (int(part) for part in version.split("."))
    expected_ms = major << 16 | minor
    expected_ls = patch << 16
    for label, actual_ms, actual_ls in (
        ("FILEVERSION", fixed[2], fixed[3]),
        ("PRODUCTVERSION", fixed[4], fixed[5]),
    ):
        require(
            (actual_ms, actual_ls) == (expected_ms, expected_ls),
            f"{label} does not match crate version {version}",
        )
    for key, expected in (
        ("ProductName", "Alfonso"),
        ("FileDescription", "Alfonso"),
        ("CompanyName", "CortexKit"),
        ("FileVersion", version),
        ("ProductVersion", version),
    ):
        require(properties.get(key) == expected, f"version property {key} is {properties.get(key)!r}, expected {expected!r}")


def check_execution_level(image):
    # Windows reads the process manifest from resource 1, not from a file
    # beside the executable or from an arbitrary string in the binary.
    data = image.resource_data(image.resource_root(), RT_MANIFEST, 1, "application manifest 1")
    try:
        root = ET.fromstring(data)
    except ET.ParseError as error:
        raise ImageError(f"invalid application manifest: {error}") from error
    require(root.tag == "{urn:schemas-microsoft-com:asm.v1}assembly" and root.get("manifestVersion") == "1.0",
            "invalid application manifest root")
    levels = root.findall("trustInfo/security/requestedPrivileges/requestedExecutionLevel",
                          {"": "urn:schemas-microsoft-com:asm.v3"})
    require(len(levels) == 1 and levels[0].get("level") == "asInvoker" and levels[0].get("uiAccess") == "false",
            "Alfonso and Alfonso Setup must run asInvoker with uiAccess disabled")


def manifest_version(manifest):
    text = manifest.read_text(encoding="utf-8")
    package = re.search(r"(?ms)^\[package\][ \t]*\n(.*?)(?=^\[|\Z)", text)
    require(package, f"{manifest} has no package section")
    version = re.search(r'(?m)^version[ \t]*=[ \t]*"([^"]+)"', package[1])
    require(version, f"{manifest} has no package version")
    require(
        re.fullmatch(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)", version[1]),
        f"{manifest} package version is not stable X.Y.Z",
    )
    return version[1]


def check(path, arch, version=None):
    image = Image(path.read_bytes(), arch)
    unexpected = []
    for index, descriptor, label in ((1, IMPORT_DESCRIPTOR, "import"), (13, DELAY_DESCRIPTOR, "delay import")):
        for name in image.imports(index, descriptor, label):
            basename = PureWindowsPath(name).name.rstrip(" .").lower()
            if RUNTIME.match(basename):
                unexpected.append(f"{label}: {name}")
    if unexpected:
        raise ImageError("unexpected dynamic MSVC runtime dependencies: " + ", ".join(unexpected))
    if version is not None:
        check_resources(image, ICON.read_bytes(), version)
    if path.name == "alfonso-desktop.exe":
        check_execution_level(image)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source_directory", type=Path)
    parser.add_argument("arch", choices=MACHINES)
    args = parser.parse_args()
    failed = False
    for binary in BINARIES:
        path = args.source_directory / binary
        try:
            version = manifest_version(MANIFESTS[binary]) if binary in MANIFESTS else None
            check(path, args.arch, version)
        except FileNotFoundError:
            print(f"Missing release binary: {path}", file=sys.stderr)
            failed = True
        except (OSError, ImageError) as error:
            print(f"{path}: {error}", file=sys.stderr)
            failed = True
        else:
            resources = f", Alfonso icon and crate version {version}" if version is not None else ""
            print(f"{path}: {args.arch} PE, no dynamic MSVC runtime imports{resources}")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
