#!/usr/bin/env python3
"""Exercise the release entry point without invoking a real installer."""

import hashlib
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).with_name('first-install-macos.sh').resolve()

MOCK_CK = '''\
import json
import os
import signal
import sys
from pathlib import Path

assert sys.argv[1:] == ['setup', '--stream', '--bootstrap-desktop'], sys.argv
signal.alarm(5)
case = os.environ['SMOKE_CASE']
root = Path.home() / '.local/state/cortexkit'
root.mkdir(parents=True)
log = root / 'setup.log'
log.write_text('2026-03-01 10:11:12 ERROR token=fixture-token-nobody-should-see\\n')
seq = 0

def emit(event_type, **fields):
    global seq
    seq += 1
    print(json.dumps(dict(schema='ck.setup.event/v1', type=event_type, seq=seq, **fields)), flush=True)

def request(event_type, expected, **fields):
    emit(event_type, **fields)
    assert json.loads(sys.stdin.readline()) == expected

emit('start', mode='install', dry_run=False, log_path=str(log))
if case == 'answers':
    request('question', {'type': 'answer', 'id': 42, 'choice': 1},
            id=42, kind='confirm_plan', selected=1, choices=[{}, {}])
    request('question', {'type': 'answer', 'id': 'parts', 'choices': [0, 1]},
            id='parts', kind='components', select='many', choices=[{'locked': True}, {'ticked': True}, {}])
    request('question', {'type': 'answer', 'id': 5, 'choice': None},
            id=5, kind='operator_prompt', leave='Not now', selected=0, choices=[{}])
    request('secret_needed', {'type': 'secret', 'id': 6, 'words': None}, id=6, kind='recovery_words')
    Path(os.environ['ANSWERED']).touch()
if case == 'missing_end':
    sys.exit(0)
emit('error', code='download_failed', sentence='CortexKit could not be downloaded.',
     detail='fixture-secret-nobody-should-see')
# The stream exit code, not just the process exit code, determines success.
emit('end', exit_code=7)
'''


class FirstInstallTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.home = self.root / 'home'
        self.home.mkdir()
        self.bin = self.root / 'bin'
        self.bin.mkdir()
        self.dist = self.root / 'dist'
        self.dist.mkdir()
        self.log = self.root / 'table.log'
        self.unpack = self.root / 'did-unpack'
        self.answered = self.root / 'answered'
        self.ck = self.root / 'mock-ck'
        self.program(self.ck, f'#!{sys.executable}\n{MOCK_CK}')
        archive = self.dist / 'alfonso-setup-darwin-x64.zip'
        archive.write_bytes(b'fake package')
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        self.checksum = archive.with_suffix('.zip.sha256')
        self.checksum.write_text(f'{digest}  {archive.name}\n')

        self.stub('uname', '''case "$1" in -s) echo Darwin;; -m) echo x86_64;; *) exit 2;; esac''')
        self.stub('sysctl', 'echo 0')
        self.stub('launchctl', '''
            test "$1" = print
            case "$SMOKE_CASE" in existing_service) exit 0;; esac
            echo 'Could not find service' >&2
            exit 113
        ''')
        self.stub('pgrep', '''
            test "$1" = -x
            case "$SMOKE_CASE" in existing_daemon) echo 1234; exit 0;; esac
            exit 1
        ''')
        self.stub('ditto', '''
            test "$1 $2" = '-x -k'
            test "${3##*/}" = alfonso-setup-darwin-x64.zip
            touch "$UNPACK"
            helpers="$4/Alfonso Setup.app/Contents/Helpers"
            mkdir -p "$helpers"
            cp "$MOCK_CK" "$helpers/ck"
        ''')
        self.stub('python3', '''
            case "$1" in
                */check-macos-binary.py) exit 0;;
            esac
            exec "$PYTHON" "$@"
        ''')
        self.stub('codesign', '''test "$1 $2 $3" = '--verify --strict --deep' ''')
        self.stub('spctl', '''test "$1 $2 $3 $4" = '--assess --type execute -vv' ''')

    def program(self, path, text):
        path.write_text(text)
        path.chmod(0o755)

    def stub(self, name, text):
        self.program(self.bin / name, f'#!/bin/sh\nset -eu\n{text}\n')

    def first_install(self, case):
        env = {key: value for key, value in os.environ.items()
               if not key.startswith(('XDG_', 'GITHUB_'))}
        env.update(HOME=str(self.home), PATH=f'{self.bin}{os.pathsep}{os.environ["PATH"]}',
                   UNPACK=str(self.unpack), MOCK_CK=str(self.ck), ANSWERED=str(self.answered),
                   PYTHON=sys.executable, SMOKE_CASE=case)
        result = subprocess.run(['bash', SCRIPT, self.dist, self.log], env=env,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=15)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        return result.stdout

    def test_existing_folder_is_not_touched(self):
        existing = self.home / '.local/share/cortexkit'
        existing.mkdir(parents=True)
        sentinel = existing / 'keep'
        sentinel.write_text('existing CortexKit')
        self.log.write_text('existing log')
        out = self.first_install('existing_folder')
        self.assertIn('Refusing to start', out)
        self.assertIn(str(existing), out)
        self.assertEqual(list(existing.iterdir()), [sentinel])
        self.assertEqual(sentinel.read_text(), 'existing CortexKit')
        self.assertEqual(self.log.read_text(), 'existing log')
        self.assertFalse(self.unpack.exists())

    def test_existing_service_or_daemon_is_enough_to_refuse(self):
        for case in ('existing_service', 'existing_daemon'):
            with self.subTest(case=case):
                self.assertIn('Refusing to start', self.first_install(case))
                self.assertFalse(self.unpack.exists())
                self.assertFalse(self.log.exists())

    def test_checksum_failure_never_unpacks_or_installs(self):
        self.checksum.write_text('incorrect checksum\n')
        out = self.first_install('bad_checksum')
        self.assertIn('Setup archive verification exited', out)
        self.assertFalse(self.unpack.exists())
        self.assertEqual(list(self.home.iterdir()), [])

    def test_nonzero_stream_end_is_failure_even_if_process_exits_zero(self):
        out = self.first_install('bad_end')
        self.assertIn('Setup did not succeed (process exit 0', out)
        self.assertIn('exit_code=7', out)
        self.assertIn('download_failed: CortexKit could not be downloaded.', out)
        self.assertIn('2026-03-01 10:11:12 ERROR [payload withheld]', out)
        self.assertNotIn('nobody-should-see', out)
        self.assertEqual(self.log.read_text(), out)
        self.assertRegex(out, r'(?m)^Step\s+Result\s+Seconds$')
        self.assertRegex(out, r'(?m)^Check finished Setup\s+passed\s+\d+\.\d$')
        self.assertRegex(out, r'(?m)^Run Setup stream\s+failed\s+\d+\.\d$')

    def test_clean_process_exit_without_terminal_event_is_failure(self):
        self.assertIn('without a complete result (process exit 0)', self.first_install('missing_end'))

    def test_answers_match_main_button_and_the_offered_deferrals(self):
        out = self.first_install('answers')
        self.assertTrue(self.answered.exists(), out)
        self.assertIn('Postponed administrator approval', out)
        self.assertIn('Postponed recovery', out)
        self.assertIn('process exit 0', out)


if __name__ == '__main__':
    unittest.main(verbosity=2)
