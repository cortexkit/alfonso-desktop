#!/usr/bin/env python3
"""Prepare Alfonso Setup's thin Mach-O executable before signing it."""

import argparse
import os
from pathlib import Path
import stat
import struct
import tempfile
import uuid


HEADER = struct.Struct('<8I')  # mach_header_64
COMMAND = struct.Struct('<2I')  # load_command
LC_SEGMENT_64 = 0x19
LC_UUID = 0x1B
APP_MARKER = b'alfonso-program-kind:app       '
SETUP_MARKER = b'alfonso-program-kind:setup     '


def load_commands(binary):
    if len(binary) < HEADER.size:
        raise ValueError('truncated Mach-O header')
    magic, cpu, _, filetype, count, size, _, _ = HEADER.unpack_from(binary)
    if magic != 0xFEEDFACF or cpu not in (0x01000007, 0x0100000C) or filetype != 2:
        raise ValueError('expected a thin little-endian x86_64 or arm64 Mach-O executable')

    offset = HEADER.size
    end = offset + size
    if end > len(binary):
        raise ValueError('truncated Mach-O load commands')
    uuids = []
    for _ in range(count):
        if offset + COMMAND.size > end:
            raise ValueError('load command header exceeds sizeofcmds')
        command, length = COMMAND.unpack_from(binary, offset)
        if length < COMMAND.size or length % 8 or offset + length > end:
            raise ValueError('invalid Mach-O load command size')
        if command == LC_UUID:
            if length != 24:
                raise ValueError('invalid LC_UUID size')
            uuids.append(offset + COMMAND.size)
        if command == LC_SEGMENT_64:
            if length < 72:
                raise ValueError('invalid LC_SEGMENT_64 size')
            _, _, file_offset, file_size, _, _, sections, _ = struct.unpack_from('<4Q4I', binary, offset + 24)
            if length != 72 + 80 * sections:
                raise ValueError('invalid LC_SEGMENT_64 section count')
            if file_size and file_offset + file_size > len(binary):
                raise ValueError('truncated Mach-O segment')
        offset += length
    if offset != end:
        raise ValueError('load commands do not fill sizeofcmds')
    if len(uuids) != 1:
        raise ValueError('expected exactly one LC_UUID')
    return uuids[0], end


def setup_bytes(source):
    if not stat.S_ISREG(source.stat().st_mode):
        raise ValueError('source is not a regular file')

    binary = bytearray(source.read_bytes())
    uuid_offset, commands_end = load_commands(binary)
    marker = binary.find(APP_MARKER)
    if marker < commands_end or binary.find(APP_MARKER, marker + 1) != -1:
        raise ValueError('expected exactly one app marker after the Mach-O load commands')

    uuid_end = uuid_offset + 16
    old_uuid = uuid.UUID(bytes=bytes(binary[uuid_offset:uuid_end]))
    # Use the app's build UUID as the UUIDv5 namespace and the Setup bundle ID
    # as the name, so packaging the same build again gives the same identity.
    setup_uuid = uuid.uuid5(old_uuid, 'io.cortexkit.alfonso.setup')
    if setup_uuid == old_uuid:
        raise ValueError('derived Setup UUID is the same as the app UUID')
    binary[uuid_offset:uuid_end] = setup_uuid.bytes
    binary[marker:marker + len(APP_MARKER)] = SETUP_MARKER
    return binary


def copy_for_setup(source, target):
    if target.exists() and os.path.samefile(source, target):
        raise ValueError('target is the source file')
    binary = setup_bytes(source)

    # Replace the target only after all bytes and its executable mode are in place.
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as output:
            temporary = Path(output.name)
            output.write(binary)
            os.fchmod(output.fileno(), 0o755)
        os.replace(temporary, target)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='check that Setup differs only in its identity')
    parser.add_argument('source', type=Path)
    parser.add_argument('target', type=Path)
    args = parser.parse_args()
    try:
        if args.check:
            if setup_bytes(args.source) != args.target.read_bytes():
                raise ValueError('Alfonso Setup is not a copy of Alfonso with its Setup identity')
        else:
            copy_for_setup(args.source, args.target)
    except (OSError, ValueError) as error:
        parser.exit(1, f'{parser.prog}: {error}\n')


if __name__ == '__main__':
    main()
