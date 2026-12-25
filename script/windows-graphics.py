"""Check the Direct3D types shared by Rune and its allocator before a build."""

import json
import sys


def check(metadata):
    names = {package['id']: package['name'] for package in metadata['packages']}
    graph = {node['id']: node['dependencies'] for node in metadata['resolve']['nodes']}

    def dependencies(package, name):
        return {dep for dep in graph[package] if names[dep] == name}

    # wgpu-hal and gpu-allocator pass ID3D12Device directly between them,
    # so they must share the same windows crate. Other consumers need not.
    for hal in graph:
        if names[hal] != 'wgpu-hal':
            continue
        for allocator in dependencies(hal, 'gpu-allocator'):
            device = dependencies(hal, 'windows')
            heap = dependencies(allocator, 'windows')
            if device != heap:
                sys.exit(f'Direct3D types differ: wgpu-hal uses {sorted(device)}, '
                         f'gpu-allocator uses {sorted(heap)}. Align them in Cargo.lock.')


if __name__ == '__main__':
    check(json.load(sys.stdin))
