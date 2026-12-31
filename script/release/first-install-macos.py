#!/usr/bin/env python3
"""Exercise the finished Setup archive on a disposable, uninstalled Mac."""

import json
import os
import plistlib
import pwd
import re
import selectors
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import time
from collections import deque
from contextlib import contextmanager
from pathlib import Path
from typing import Optional, TextIO


SCRIPTS = Path(__file__).resolve().parent
LABEL = 'cortexkit.subc'
DAEMONS = 'subc|subcd|subconscious|cortexkit-subc|cortexkit-daemon'
SCHEMA = 'ck.setup.event/v1'
SETUP_ARGS = ('setup', '--stream', '--bootstrap-desktop')
APP = 'alfonso-desktop'
INSTALL_LIMIT = 900
PROMPT_LIMIT = 45
STATUS_LIMIT = 120
HEALTH_LIMIT = 60


class CheckFailed(RuntimeError):
    pass


class Report:
    def __init__(self):
        self.log: Optional[TextIO] = None
        self.steps = []

    def write(self, text):
        print(text)
        if self.log is not None:
            print(text, file=self.log, flush=True)

    @contextmanager
    def step(self, name):
        start = time.monotonic()
        outcome = 'failed'
        try:
            yield lambda result: self.steps.append((name, result, time.monotonic() - start))
            outcome = 'passed'
        finally:
            if not self.steps or self.steps[-1][0] != name:
                self.steps.append((name, outcome, time.monotonic() - start))

    def table(self):
        self.write(f'\n{"Step":<22} {"Result":<12} Seconds')
        for step, result, duration in self.steps:
            self.write(f'{step:<22} {result:<12} {duration:7.1f}')


def command(*argv, timeout: float = 30):
    return subprocess.run(argv, stdin=subprocess.DEVNULL, capture_output=True,
                          text=True, errors='replace', timeout=timeout)


def homes_and_roots(home):
    homes = {home, Path(pwd.getpwuid(os.getuid()).pw_dir)}
    roots = set()
    for folder in ('.config', '.cache', '.local/share', '.local/state'):
        roots.update(path / folder / 'cortexkit' for path in homes)
    for name in ('XDG_CONFIG_HOME', 'XDG_CACHE_HOME', 'XDG_DATA_HOME', 'XDG_STATE_HOME'):
        if os.environ.get(name):
            roots.add(Path(os.environ[name]) / 'cortexkit')
    for folder in ('.cortexkit', 'Library/Application Support/CortexKit', 'Library/Logs/CortexKit',
                   'Library/Caches/CortexKit'):
        roots.update(path / folder for path in homes)
    return homes, roots


def existing_install(home):
    homes, roots = homes_and_roots(home)
    paths = roots | {
        Path('/Applications/Alfonso.app'), Path('/Library/Application Support/CortexKit'),
        Path('/Library/LaunchAgents') / (LABEL + '.plist'),
        Path('/Library/LaunchDaemons') / (LABEL + '.plist'),
    }
    for path in homes:
        paths.update((path / 'Applications/Alfonso.app', path / 'Library/LaunchAgents' / (LABEL + '.plist'),
                      path / '.local/bin/ck'))
    for path in sorted(paths):
        try:
            path.lstat()  # A broken symlink still belongs to somebody.
        except FileNotFoundError:
            continue
        return str(path)
    if ck := shutil.which('ck'):
        return ck
    return active_service()


def active_service():
    for domain in (f'gui/{os.getuid()}', f'user/{os.getuid()}', 'system'):
        service = f'{domain}/{LABEL}'
        result = command('launchctl', 'print', service)
        if result.returncode == 0:
            return service
        if not re.search(r'could not find (service|domain)', result.stderr, re.IGNORECASE):
            raise CheckFailed(f'Cannot establish whether launchd has {service}.')
    result = command('pgrep', '-x', DAEMONS)
    if result.returncode == 0:
        return 'a running CortexKit daemon'
    if result.returncode != 1:
        raise CheckFailed('Cannot establish whether a CortexKit daemon is already running.')
    return None


def clean_mac(home):
    if not home.is_absolute() or not home.is_dir():
        raise CheckFailed('HOME must be an existing absolute directory.')
    system = command('uname', '-s')
    machine = command('uname', '-m')
    arch = {'arm64': 'arm64', 'x86_64': 'x64'}.get(machine.stdout.strip())
    if system.returncode or system.stdout.strip() != 'Darwin' or machine.returncode or not arch:
        raise CheckFailed('First install needs an Intel or Apple silicon Mac.')
    if arch == 'x64' and command('sysctl', '-n', 'hw.optional.arm64').stdout.strip() == '1':
        raise CheckFailed('First install must not run under Rosetta.')
    if existing := existing_install(home):
        raise CheckFailed(f'Refusing to start: CortexKit or Alfonso already exists ({existing}).')
    return arch, machine.stdout.strip()


def identifier(value):
    # Only protocol identifiers, never JSON objects or unstructured output.
    if isinstance(value, str) and re.fullmatch(r'[a-z][a-z0-9_+-]{0,39}', value):
        return value
    return 'unknown'


def version(value):
    if isinstance(value, str) and re.fullmatch(r'\d+\.\d+\.\d+(?:[-+][\w.-]{1,24})?', value, re.ASCII):
        return value
    return 'unknown version'


def reason(value):
    # ck's display sentences are useful; command output, URLs and credential
    # fields are not safe to attach to a public Actions run.
    if not isinstance(value, str) or not value.strip():
        return 'no reason reported'
    value = ' '.join(value.split())
    if re.search(r'(?i)\b(?:authorization|bearer|password|passphrase|secret|token|key|words)\b[\s"\']*[:=]', value):
        return '[credential detail withheld]'
    value = re.sub(r'(?:[a-z][a-z0-9+.-]*://|www\.)\S+', '[URL withheld]', value, flags=re.IGNORECASE)
    value = re.sub(r'\b(?:gh[opsru]_|github_pat_|sk-)[\w-]+', '[credential withheld]', value)
    value = re.sub(r'\S*[A-Za-z0-9_+/=-]{20,}\S*', '[opaque value withheld]', value)
    return ''.join(char for char in value[:240] if char.isprintable())


def response(event, report):
    kind = event['type']
    if kind not in ('question', 'secret_needed'):
        return None
    ask_id = event.get('id')
    if type(ask_id) not in (int, str):
        raise CheckFailed('Setup asked a question without a usable id.')
    question = event.get('kind')
    if kind == 'secret_needed':
        if question != 'recovery_words':
            raise CheckFailed('Setup requested a secret with no known way to skip it.')
        report.write('Postponed recovery: Setup offers Skip instead of entering recovery words.')
        return {'type': 'secret', 'id': ask_id, 'words': None}
    answer = {'type': 'answer', 'id': ask_id}
    choices = event.get('choices')
    if not isinstance(choices, list) or not all(isinstance(choice, dict) for choice in choices):
        raise CheckFailed('Setup asked a question without a readable choice list.')
    select = event.get('select')
    if question == 'operator_prompt' and event.get('leave') == 'Not now':
        report.write('Postponed administrator approval using Setup’s Not now action.')
        answer['choice'] = None
    elif select == 'many':
        # Like Continue on an untouched checklist, send the initial ticks.
        answer['choices'] = [i for i, choice in enumerate(choices)
                             if choice.get('ticked') is True or choice.get('locked') is True]
    elif select is not None or not choices:
        answer['choice'] = None
    else:
        selected = event.get('selected')
        if selected is None:
            selected = 0
        if type(selected) is not int or selected < 0:
            raise CheckFailed('Setup sent an invalid main choice.')
        if question == 'confirm_plan' and selected >= len(choices):
            raise CheckFailed('Setup’s plan has no main button.')
        answer['choice'] = min(selected, len(choices) - 1)
    report.write(f'Answered {identifier(question)} as on the Setup window.')
    return answer


class SetupStream:
    def __init__(self):
        self.tail = deque(maxlen=12)
        self.log_path = None
        self.started = False
        self.plan = {}
        self.parts = {}
        self.end = None
        self.prompt_deadline = None
        self.install_conflict = False

    def accept(self, raw, report):
        try:
            event = json.loads(raw)
        except (ValueError, UnicodeError):
            self.tail.append('[non-JSON output withheld]')
            return None
        if not isinstance(event, dict) or event.get('schema') != SCHEMA:
            self.tail.append('[unrecognized output withheld]')
            return None
        kind = event.get('type')
        seq = event.get('seq')
        desc = f'{seq if type(seq) is int else "?"}: {identifier(kind)}'
        if self.end is not None:
            raise CheckFailed('Setup sent another event after its terminal event.')
        if kind in ('start', 'summary') and isinstance(event.get('log_path'), str):
            self.log_path = Path(event['log_path'])
        if kind == 'start':
            if event.get('dry_run') is not False or event.get('mode') != 'install':
                raise CheckFailed('Setup did not begin an actual install.')
            self.started = True
        elif kind == 'plan':
            self.plan.update((part['component'], part) for part in event['parts'])
        elif kind == 'part':
            self.parts[event['component']] = event
            desc += f' {identifier(event.get("component"))}: {identifier(event.get("state"))}'
        elif kind == 'error':
            if event.get('code') in ('other_ck', 'other_app', 'setup_unavailable', 'setup_running', 'plan_changed'):
                self.install_conflict = True
            desc += f' {identifier(event.get("code"))}: {reason(event.get("sentence"))}'
        elif kind == 'prompt':
            # The GUI merely shows this notification. There is no reply to
            # send to ck for a macOS password or Touch ID dialog.
            report.write('Setup reported a native prompt; no credentials or UI input will be supplied.')
            self.prompt_deadline = time.monotonic() + PROMPT_LIMIT
        elif kind == 'prompt_end':
            self.prompt_deadline = None
        elif kind == 'end':
            self.end = event
            code = event.get('exit_code')
            desc += f' exit_code={code if type(code) is int else "missing"}'
        self.tail.append(desc)
        return response(event, report)

    def check_end(self, status):
        if not self.started or self.end is None:
            raise CheckFailed(f'Setup stream ended without a complete result (process exit {status}).')
        exit_code = self.end.get('exit_code')
        if status != 0 or type(exit_code) is not int or exit_code != 0:
            raise CheckFailed(f'Setup did not succeed (process exit {status}; see stream end below).')
        if any(part.get('state') == 'failed' for part in self.parts.values()):
            raise CheckFailed('Setup ended but reported a failed part.')
        app = self.end.get('installed_app')
        if not isinstance(app, dict) or app.get('app') != APP:
            raise CheckFailed('Setup did not report installing Alfonso.')
        return version(app.get('version'))


def send(child, value):
    assert child.stdin is not None
    child.stdin.write(json.dumps(value).encode() + b'\n')
    child.stdin.flush()


def stop_setup(child):
    if child.poll() is not None:
        return
    # Give ck the same graceful stop the window sends so it can undo any
    # in-progress work before a signal ends the bootstrap and its children.
    try:
        send(child, {'type': 'stop'})
        child.communicate(timeout=8)
        return
    except (BrokenPipeError, subprocess.TimeoutExpired):
        pass
    for sig in (signal.SIGTERM, signal.SIGKILL):
        try:
            os.killpg(child.pid, sig)
            child.wait(timeout=5)
            break
        except ProcessLookupError:
            break
        except subprocess.TimeoutExpired:
            continue


def run_setup(ck, stream, report):
    deadline = time.monotonic() + INSTALL_LIMIT
    with subprocess.Popen([ck, *SETUP_ARGS], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.DEVNULL, start_new_session=True) as child:
        assert child.stdout is not None
        try:
            with selectors.DefaultSelector() as ready:
                ready.register(child.stdout, selectors.EVENT_READ)
                pending = b''
                while True:
                    left = min(deadline, stream.prompt_deadline or deadline) - time.monotonic()
                    if left <= 0 or not ready.select(left):
                        if stream.prompt_deadline is not None and time.monotonic() >= stream.prompt_deadline:
                            raise CheckFailed('Native macOS prompt did not clear without a person.')
                        raise CheckFailed('Setup stream timed out.')
                    data = os.read(child.stdout.fileno(), 65536)
                    if not data:
                        if pending:
                            raise CheckFailed('Setup left an incomplete line on its stream.')
                        break
                    *lines, pending = (pending + data).split(b'\n')
                    if len(pending) > 1024 * 1024:
                        raise CheckFailed('Setup sent an oversized stream line.')
                    for line in lines:
                        if answer := stream.accept(line, report):
                            send(child, answer)
            return stream.check_end(child.wait(timeout=max(1, deadline - time.monotonic())))
        except BaseException:
            stop_setup(child)
            raise


def failure_tails(stream, home, report):
    report.write('\nLast Setup stream lines (diagnostic fields only):')
    for line in stream.tail or ['No Setup events were captured.']:
        report.write(line)
    report.write('\nLast CortexKit log lines (free-form payloads withheld):')
    if stream.log_path is not None:
        try:
            path = stream.log_path.resolve(strict=True)
            _, roots = homes_and_roots(home)
            if (not stat.S_ISREG(path.stat().st_mode)
                    or not any(root.resolve() in path.parents for root in roots)):
                raise OSError('Not a CortexKit log file')
            with path.open('rb') as log:
                log.seek(max(0, path.stat().st_size - 32768))
                for line in log.read(32768).decode(errors='replace').splitlines()[-12:]:
                    # Preserve time and level; the free-form payload may
                    # contain credentials even when no field identifies them.
                    when = re.match(r'^\[?(\d{4}-\d\d-\d\d[ T]\d\d:\d\d:\d\d)', line)
                    level = re.search(r'\b(TRACE|DEBUG|INFO|WARN|ERROR|FATAL)\b', line)
                    report.write(' '.join([when[1] if when else '', level[1] if level else '',
                                           '[payload withheld]']).strip())
            return
        except (OSError, ValueError, RuntimeError):
            pass
    report.write('No readable Setup log was named under the CortexKit folders.')


def data_roots(home):
    default = home / '.local/share'
    return list(dict.fromkeys(Path(path) / 'cortexkit' for path in
                              (os.environ.get('XDG_DATA_HOME') or default, default)))


def installed_ck(home):
    for root in data_roots(home):
        for folder in ('cmd', 'bin'):
            path = root / folder / 'ck'
            if path.is_file() and os.access(path, os.X_OK):
                return path
    raise CheckFailed('ck was not found in its installed command or binary directory.')


def wait_for_service(ck, report):
    deadline = time.monotonic() + STATUS_LIMIT
    state = 'no status report'
    while (left := deadline - time.monotonic()) > 0:
        try:
            status = command(ck, 'stack', 'status', '--json', timeout=min(left, 15))
            data = json.loads(status.stdout)
            if (status.returncode == 0 and isinstance(data, dict)
                    and data.get('schema') == 'ck.stack.status/v1'):
                state = f'{identifier(data.get("manager"))}, source {identifier(data.get("source"))}'
                pid = data.get('daemon_pid')
                if (data.get('manager') == 'running' and data.get('source') == 'daemon'
                        and type(pid) is int and pid > 0):
                    report.write(f'CortexKit {version(data.get("daemon_version"))} is running (PID {pid}).')
                    return data
        except (ValueError, subprocess.TimeoutExpired):
            pass
        time.sleep(max(0, min(2, deadline - time.monotonic())))
    raise CheckFailed(f'CortexKit did not report a running service within {STATUS_LIMIT} seconds ({state}).')


def settled_health(ck, name):
    # `ck stack status` calls a limited part unhealthy, too, and never says
    # why. A part may also need some seconds after its first start.
    begun = time.monotonic()
    first = None
    while True:
        try:
            answer = json.loads(command(ck, 'health', name, '--json', timeout=15).stdout)
        except (ValueError, subprocess.TimeoutExpired):
            answer = None
        if not isinstance(answer, dict):
            answer = {}
        waited = time.monotonic() - begun
        first = first or answer
        if answer.get('status') == 'ok' or waited >= HEALTH_LIMIT:
            return first, answer, waited
        time.sleep(2)


def unwell(answer):
    causes = answer.get('causes')
    codes = [identifier(cause.get('code')) for cause in causes
             if isinstance(cause, dict)] if isinstance(causes, list) else []
    said = answer.get('summary') or answer.get('detail')
    line = f'{identifier(answer.get("status"))} ({", ".join(codes) or "no cause"}) — {reason(said)}'
    return line, bool(codes or said)


def report_health(ck, status, stream, report):
    modules = status.get('modules')
    if not isinstance(modules, list):
        raise CheckFailed('Stack status did not include per-module health.')
    missing = []
    seen = set()
    for module in modules:
        name = module.get('name')
        if not isinstance(name, str) or not name:
            raise CheckFailed('Stack status included a module without a name.')
        seen.add(name)
        health = identifier(module.get('health'))
        text = f'{identifier(name)}: {health}'
        if health != 'healthy' and module.get('state') in ('running', None):
            first, answer, waited = settled_health(ck, name)
            line, explained = unwell(answer)
            if answer.get('status') == 'ok':
                text = f'{identifier(name)}: healthy after {waited:.0f} s'
                if first.get('status') != 'ok':
                    text += f'; at first {unwell(first)[0]}'
            else:
                text = f'{identifier(name)}: after {waited:.0f} s {line}'
                if not explained:
                    missing.append(identifier(name))
        elif health != 'healthy':
            text += f' ({identifier(module.get("state"))}) — {reason(module.get("detail"))}'
        report.write(text)
    for component in sorted(stream.plan.keys() | stream.parts.keys()):
        part = stream.parts.get(component, {})
        planned = stream.plan.get(component, {})
        module = planned.get('module_id')
        state = identifier(part.get('state'))
        if state != 'done' or module not in seen:
            suffix = ' (no module health reported)' if module and module not in seen else ''
            report.write(f'{identifier(component)} (Setup): {state} — {reason(part.get("text"))}{suffix}')
        if module not in seen and state not in ('done', 'skipped', 'not_now', 'limited'):
            missing.append(identifier(component))
    for unfinished in status.get('unfinished') or []:
        report.write(f'{identifier(unfinished.get("component"))} (pending): {reason(unfinished.get("text"))}')
    if missing:
        raise CheckFailed('Missing health or a Setup result for: ' + ', '.join(sorted(set(missing))))


def installed_app(home, stream_version, report):
    # An account that may not write to /Applications has the app in its own folder.
    places = (Path('/Applications/Alfonso.app'), home / 'Applications/Alfonso.app')
    app = next((place for place in places if place.exists()), places[0])
    with (app / 'Contents/Info.plist').open('rb') as file:
        info = plistlib.load(file)
    if (info.get('CFBundleIdentifier') != 'io.cortexkit.alfonso.desktop'
            or info.get('CFBundleExecutable') != APP):
        raise CheckFailed('The installed app does not identify itself as Alfonso.')
    actual = version(info.get('CFBundleShortVersionString'))
    if actual == 'unknown version' or stream_version not in (actual, 'unknown version'):
        raise CheckFailed('The installed Alfonso version is missing or differs from the stream.')
    report.write(f'Alfonso installed from the public release list: {actual}.')
    return app


MACHO_MAGICS = {bytes.fromhex(magic) for magic in (
    'feedface', 'cefaedfe', 'feedfacf', 'cffaedfe', 'cafebabe', 'bebafeca', 'cafebabf', 'bfbafeca',
)}


def architectures(ck, app, home, arch, report):
    required = {ck.resolve(strict=True), app / 'Contents/MacOS' / APP}
    programs = set(required)
    for folder in [*data_roots(home), app]:
        for path in folder.rglob('*'):
            if path.is_symlink() or not path.is_file():
                continue
            with path.open('rb') as file:
                if file.read(4) in MACHO_MAGICS:
                    programs.add(path)
    wrong = []
    for program in sorted(programs):
        result = command('lipo', '-archs', program)
        slices = result.stdout.split()
        if result.returncode or arch not in slices:
            wrong.append(str(program))
        report.write(f'{program}: {" ".join(slices) if not result.returncode else "not a Mach-O program"}')
    if wrong:
        raise CheckFailed(f'Installed files without a native {arch} slice: ' + ', '.join(wrong))


def uninstall(home, stream, report):
    if stream.install_conflict:
        report.write('No uninstall attempted: Setup reported a conflict with files or another install.')
        return 'not attempted'
    try:
        ck = installed_ck(home)
    except CheckFailed:
        report.write('No installed ck to uninstall with; any partial files were left untouched.')
        return 'no ck'
    help_result = command(ck, 'setup', '--help')
    if '--uninstall' not in help_result.stdout + help_result.stderr:
        report.write('Installed ck does not advertise setup --uninstall; leaving its files untouched.')
        return 'not available'
    result = command(ck, 'setup', '--uninstall', timeout=120)
    if result.returncode:
        raise CheckFailed(f'ck setup --uninstall exited {result.returncode}; install remnants may remain.')
    _, roots = homes_and_roots(home)
    paths = roots | {Path('/Applications/Alfonso.app'), home / 'Applications/Alfonso.app', home / 'Library/LaunchAgents' / (LABEL + '.plist')}
    # Respect ck's decision about what to keep; the runner is disposable.
    left = [str(path) for path in sorted(paths) if os.path.lexists(path)]
    if left:
        report.write('ck setup --uninstall finished; these paths remain: ' + ', '.join(left))
    if active := active_service():
        raise CheckFailed(f'ck setup --uninstall finished but left {active}.')
    if left:
        return 'left files'
    report.write('ck setup --uninstall finished; none of the checked paths remain.')
    return 'passed'


def alfonso_log(home, report):
    """What Alfonso wrote on this empty computer, where nobody has anything to hide."""
    log = home / 'Library/Logs/Alfonso/io.cortexkit.alfonso.desktop.log'
    report.write(f'\nLast lines of {log}:')
    try:
        for line in log.read_text(errors='replace').splitlines()[-80:]:
            report.write(line)
    except OSError as error:
        report.write(type(error).__name__)


def checked(result, operation, report):
    for line in result.stdout.splitlines():
        report.write(line)
    if result.returncode:
        # Only the package/window checks use this; never raw ck output.
        for line in result.stderr.splitlines():
            report.write(line)
        raise CheckFailed(f'{operation} exited {result.returncode}.')


def check_install(dist, home, work, arch, cpu, report):
    stream = SetupStream()
    install_attempted = False
    failed = False
    try:
        with report.step('Check finished Setup'):
            ref = os.environ.get('GITHUB_REF_NAME', '')
            expected = ref.removeprefix('release/v') if ref.startswith('release/v') else ''
            checked(command('bash', SCRIPTS / 'check-macos-package.sh', dist, work,
                            f'alfonso-setup-darwin-{arch}.zip', 'Alfonso Setup', expected, 'true', timeout=180),
                    'Setup archive verification', report)
        with report.step('Run Setup stream'):
            # Unpacking may take a while. Check again immediately before ck
            # starts so a newly arrived installation is not ours to remove.
            clean_mac(home)
            install_attempted = True
            ck = work / 'Alfonso Setup.app/Contents/Helpers/ck'
            stream_version = run_setup(ck, stream, report)
        with report.step('Installed ck version'):
            ck = installed_ck(home)
            result = command(ck, '--version')
            number = re.search(r'\b\d+\.\d+\.\d+(?:[-+][\w.-]{1,24})?\b', result.stdout, re.ASCII)
            if result.returncode or not number:
                raise CheckFailed('Installed ck did not answer with a version.')
            report.write(f'{ck}: {number[0]}')
        with report.step('Service running'):
            status = wait_for_service(ck, report)
        with report.step('Part health'):
            report_health(ck, status, stream, report)
        with report.step('Installed architecture'):
            app = installed_app(home, stream_version, report)
            architectures(ck, app, home, cpu, report)
        with report.step('Alfonso window'):
            result = command(sys.executable, '-Bu', SCRIPTS / 'check-macos-window.py', '--quiet-app',
                             app / 'Contents/MacOS' / APP, work, home, timeout=170)
            if result.returncode:
                alfonso_log(home, report)
            checked(result, 'Alfonso window check', report)
    except (CheckFailed, OSError, ValueError, KeyError, TypeError, plistlib.InvalidFileException,
            subprocess.SubprocessError) as error:
        failed = True
        report.write(f'Failed: {error if isinstance(error, CheckFailed) else type(error).__name__}')
        if install_attempted:
            failure_tails(stream, home, report)
    finally:
        if install_attempted:
            try:
                with report.step('Uninstall') as finish:
                    finish(uninstall(home, stream, report))
            except (CheckFailed, OSError, subprocess.SubprocessError) as error:
                failed = True
                report.write(f'Uninstall failed: {error if isinstance(error, CheckFailed) else type(error).__name__}')
                report.write('Any remaining files were left for the runner to discard.')
    return 1 if failed else 0


def main(argv):
    if len(argv) != 2:
        print('Usage: first-install-macos.sh ARCHIVE_DIRECTORY LOG_FILE', file=sys.stderr)
        return 2
    home = Path(os.environ.get('HOME', ''))
    report = Report()
    try:
        with report.step('Clean Mac preflight'):
            arch, cpu = clean_mac(home)
    except (CheckFailed, OSError, subprocess.SubprocessError) as error:
        report.write(f'{error}\nNo files were changed, not even the requested log.')
        report.table()
        return 1
    try:
        # Never overwrite an existing log, including a symlink.
        with Path(argv[1]).open('x') as log:
            report.log = log
            try:
                with tempfile.TemporaryDirectory(prefix='alfonso-first-install-') as work:
                    return check_install(Path(argv[0]).resolve(strict=True), home, Path(work), arch, cpu, report)
            finally:
                report.table()
                report.log = None
    except OSError as error:
        print(f'Could not prepare the first-install check: {error}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
