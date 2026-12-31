#!/usr/bin/env python3
"""Check that the Alfonso executable stays alive and owns a visible window."""

import os
import subprocess
import sys
import time
from pathlib import Path


# Use the window server's owner PID and window layer rather than an app name.
# This doesn't need permission to read the window's pixels.
WINDOW_CHECK = '''\
import CoreGraphics
import Foundation

let pid = Int(CommandLine.arguments[1])!
func windows(_ options: CGWindowListOption) -> [[String: Any]] {
    CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] ?? []
}
let shown = windows([.optionOnScreenOnly, .excludeDesktopElements])
let visible = shown.contains {
    $0[kCGWindowOwnerPID as String] as? Int == pid && $0[kCGWindowLayer as String] as? Int == 0
}
if !visible {
    let own = windows([.optionAll]).filter { $0[kCGWindowOwnerPID as String] as? Int == pid }
    print("Its windows, shown or not: \(own.count)")
    for window in own {
        print("  layer \(window[kCGWindowLayer as String] ?? "?"), size \(window[kCGWindowBounds as String] ?? "?")")
    }
    let others = Set(shown.compactMap { $0[kCGWindowOwnerName as String] as? String })
    print("Programs with something on the screen: \(others.sorted().joined(separator: ", "))")
}
exit(visible ? 0 : 1)
'''


def check_window(binary, work, home, *, app_output=None):
    source = work / 'window.swift'
    probe = work / 'has-window'
    source.write_text(WINDOW_CHECK)
    subprocess.run(['swiftc', source, '-o', probe], check=True, timeout=60)
    app = subprocess.Popen([binary], env={**os.environ, 'HOME': str(home)},
                           stdout=app_output, stderr=app_output)
    try:
        print(f'Started Alfonso as PID {app.pid}; waiting up to a minute for its window.')
        started = time.monotonic()
        while (seen := subprocess.run([probe, str(app.pid)], capture_output=True, text=True, timeout=10)).returncode:
            if app.poll() is not None:
                raise RuntimeError(f'Alfonso exited with status {app.returncode} before it had a window')
            if time.monotonic() - started > 60:
                print(seen.stdout, end='')
                raise RuntimeError('Alfonso has no visible window after a minute')
            time.sleep(1)
        print(f'Its window was there after {time.monotonic() - started:.0f} seconds.')
        # It has to stay, too.
        try:
            status = app.wait(timeout=20)
        except subprocess.TimeoutExpired:
            if subprocess.run([probe, str(app.pid)], timeout=10).returncode:
                raise RuntimeError('Alfonso lost its window within 20 seconds')
            print(f'Alfonso PID {app.pid} is alive and has a visible window.')
        else:
            raise RuntimeError(f'Alfonso exited with status {status} within 20 seconds')
    finally:
        if app.poll() is None:
            app.terminate()
            try:
                app.wait(timeout=5)
            except subprocess.TimeoutExpired:
                app.kill()
                app.wait()


if __name__ == '__main__':
    try:
        args = sys.argv[1:]
        quiet = bool(args and args[0] == '--quiet-app')
        check_window(*(Path(value) for value in args[1 if quiet else 0:]),
                     app_output=subprocess.DEVNULL if quiet else None)
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
