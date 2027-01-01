#!/usr/bin/env python3
"""Read a thin Mach-O's release architecture, or check a bundle against its ZIP name."""

import plistlib
import re
import struct
import subprocess
import sys
from pathlib import Path


MACHO_MAGICS = {bytes.fromhex(magic) for magic in (
    'feedface', 'cefaedfe', 'feedfacf', 'cffaedfe', 'cafebabe', 'bebafeca', 'cafebabf', 'bfbafeca',
)}


def architecture(path):
    with path.open('rb') as binary:
        header = binary.read(32)
    # mach_header_64: magic, CPU type, subtype, then the rest of the header.
    if len(header) == 32 and header[:4] == b'\xcf\xfa\xed\xfe':
        cpu, = struct.unpack_from('<I', header, 4)
        if cpu == 0x01000007:
            return 'x64'
        if cpu == 0x0100000c:
            return 'arm64'
    raise ValueError(f'{path}: expected a thin x86_64 or arm64 Mach-O')


def check_bundle(archive, app, version='', libraries=False):
    match = re.fullmatch(r'alfonso-(desktop|setup)-darwin-(arm64|x64)\.zip', archive)
    if not match:
        raise ValueError(f'not a macOS release archive name: {archive}')
    product, expected_arch = match.groups()
    name = 'Alfonso Setup' if product == 'setup' else 'Alfonso'
    contents = app / 'Contents'
    with (contents / 'Info.plist').open('rb') as file:
        info = plistlib.load(file)
    executable = info.get('CFBundleExecutable')
    if (app.name != name + '.app' or executable != 'alfonso-desktop'
            or info.get('CFBundleName') != name or info.get('CFBundleIdentifier') != f'io.cortexkit.alfonso.{product}'):
        raise ValueError(f'{archive}: bundle identity does not match {name}')
    actual_version = info.get('CFBundleShortVersionString', '')
    if (not re.fullmatch(r'\d+\.\d+\.\d+', actual_version)
            or actual_version != info.get('CFBundleVersion') or (version and version != actual_version)):
        raise ValueError(f'{archive}: bundle has a missing or different version (found {actual_version!r}, expected {version!r})')
    programs = [contents / 'MacOS' / executable]
    if product == 'setup':
        programs.append(contents / 'Helpers/ck')
    else:
        programs.extend(contents / member for member in (
            'Helpers/alfonso-desktop-pdf',
            'Helpers/alfonso-desktop-drag',
            'PlugIns/AlfonsoDockTile.docktileplugin/Contents/MacOS/AlfonsoDockTile',
        ))
    # Check bundled libraries as well as the programs every Alfonso bundle
    # must contain. A newly added library must not escape either check.
    for path in contents.rglob('*'):
        if path not in programs and path.is_file():
            with path.open('rb') as binary:
                if binary.read(4) in MACHO_MAGICS:
                    programs.append(path)
    for program in programs:
        actual_arch = architecture(program)
        if actual_arch != expected_arch:
            raise ValueError(f'{archive}: {program} is {actual_arch}, not {expected_arch}')
        if libraries:
            check_libraries(app, program)


def otool(option, program):
    return subprocess.check_output(['otool', option, str(program.resolve())], text=True)


def check_libraries(app, program):
    """Reject non-system libraries that happen to be installed on the build runner."""
    bundle = app.resolve()
    contents = app / 'Contents'
    # The Dock plug-in runs in the Dock, not in Alfonso's main program.
    relative = program.relative_to(contents)
    if relative.parts[0] == 'PlugIns':
        executable_dir = None
    elif relative.parts[0] == 'Helpers':
        executable_dir = program.parent
    else:
        executable_dir = contents / 'MacOS'

    def expand(path):
        for token, directory in (('@executable_path/', executable_dir), ('@loader_path/', program.parent)):
            if directory is not None and path.startswith(token):
                return (directory / path.removeprefix(token)).resolve()
        return None

    commands = otool('-l', program)
    references = re.findall(
        r'(?m)^[ \t]*cmd (LC_RPATH|LC_ID_DYLIB)\n[ \t]*cmdsize +\d+\n[ \t]*(?:path|name) (.+) \(offset \d+\)$',
        commands,
    )
    runpaths = [expand(value) for command, value in references if command == 'LC_RPATH']
    ids = {value for command, value in references if command == 'LC_ID_DYLIB'}
    for entry in otool('-L', program).splitlines()[1:]:
        name, separator, _ = entry.strip().partition(' (compatibility version ')
        if not separator:
            raise ValueError(f'{program}: cannot read otool dependency: {entry!r}')
        # otool lists a dylib's install name before its actual dependencies.
        if name in ids:
            ids.remove(name)
            continue
        if name.startswith(('/usr/lib/', '/System/Library/')) and '..' not in Path(name).parts:
            continue
        if name.startswith('@executable_path/'):
            path = expand(name)
            if path is not None and path.is_relative_to(bundle) and path.is_file():
                continue
        if name.startswith('@rpath/') and runpaths and all(path is not None and path.is_relative_to(bundle) for path in runpaths):
            paths = ((base / name.removeprefix('@rpath/')).resolve() for base in runpaths if base is not None)
            if any(path.is_relative_to(bundle) and path.is_file() for path in paths):
                continue
        raise ValueError(f'{program}: library is neither from macOS nor inside the bundle: {name}')


if __name__ == '__main__':
    try:
        args = sys.argv[1:]
        libraries = bool(args and args[0] == '--libraries')
        if libraries:
            args.pop(0)
        if len(args) == 1 and not libraries:
            print(architecture(Path(args[0])))
        else:
            check_bundle(args[0], Path(args[1]), *args[2:], libraries=libraries)
    except (OSError, ValueError, plistlib.InvalidFileException, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
