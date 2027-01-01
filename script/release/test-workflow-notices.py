#!/usr/bin/env python3
"""Check how the release builds, hands off and validates its finished ZIPs."""

from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import zipfile


ROOT = Path(__file__).resolve().parents[2]
WORKFLOWS = ROOT / '.github/workflows'
READER = ROOT / 'script/release/read-archive-notices.py'


class WorkflowTest(unittest.TestCase):
    def test_checks_use_the_list_and_digest_from_this_package_run(self):
        package = (WORKFLOWS / 'package-release.yml').read_text()
        steps = re.split(r'(?m)^      - ', package)
        generate, = [step for step in steps if step.startswith('name: List the license texts ')]
        self.assertIn('id: notices\n', generate)
        self.assertIn('output: ${{ env.NOTICE_REFERENCE }}', generate)
        self.assertIn('NOTICES_DIGEST: ${{ steps.notices.outputs.sha256 }}', package)
        self.assertIn('[[ ! "$NOTICES_DIGEST" =~ ^[0-9a-f]{64}$ ]]', package)
        self.assertIn('cp "$NOTICE_REFERENCE" target/${{ inputs.target }}/release/THIRD-PARTY-NOTICES.md', package)
        self.assertEqual(package.count('cortexkit/commons/.github/actions/third-party-notices@'), 1)
        self.assertRegex(generate, r'uses: &third-party-notices cortexkit/commons/\.github/actions/third-party-notices@[0-9a-f]{40}\n')
        for product in ('desktop', 'setup'):
            archive = f'archive: dist/alfonso-{product}-${{{{ inputs.platform }}}}.zip'
            check, = [step for step in steps if archive in step]
            for entry in ('uses: *third-party-notices', 'mode: check', 'notices: ${{ env.NOTICE_REFERENCE }}',
                          'notices-sha256: ${{ steps.notices.outputs.sha256 }}'):
                self.assertIn(entry + '\n', check)
            for key in ('manifest-paths', 'target', 'program-name', 'msvc-runtime'):
                value, = re.findall(rf'(?m)^          {key}: (.+)$', generate)
                self.assertIn(f'          {key}: {value}\n', check)
            if product == 'setup':
                self.assertIn('programs-with-own-notices: ${{ inputs.ck-notices }}', check)
                self.assertIn("steps.ck.outputs.setup_available == 'true'", check)

    def test_generator_pin_supports_checking_a_precomputed_list(self):
        package = (WORKFLOWS / 'package-release.yml').read_text()
        pin, = re.findall(r'cortexkit/commons/\.github/actions/third-party-notices@([0-9a-f]{40})\n', package)
        self.assertEqual(
            pin, '19fee31f8bf3f76d205ac1f5b4c90fcfb160cf14',
            'When changing the pin, verify that it supplies sha256 and accepts notices/notices-sha256.',
        )

    def test_candidate_runs_the_shared_reader_and_publication_uses_that_candidate(self):
        release = (WORKFLOWS / 'release.yml').read_text()
        build = release.split('\n  license-reader:\n', 1)[1].split('\n  intel-start:\n', 1)[0]
        candidate, publish = release.split('\n  candidate:\n', 1)[1].split('\n  publish:\n', 1)
        self.assertIn('cargo build --locked -p alfonso-core --example licenses_file', build)
        self.assertIn('path: target/debug/examples/licenses_file\n          if-no-files-found: error', build)
        self.assertIn('name: release-license-reader', build)
        self.assertRegex(candidate, r'needs: \[[^\n]*\blicense-reader\b[^\n]*\]')
        self.assertIn('name: release-license-reader', candidate)
        self.assertIn('python3 script/release/read-archive-notices.py "$reader" dist', candidate)
        package = (WORKFLOWS / 'package-release.yml').read_text()
        self.assertNotIn('cargo run --locked -p alfonso-core --example licenses_file', package)
        self.assertRegex(publish, r'id: candidate\n(?:.*\n)*? *run: bash script/release/find-candidate.sh "\$VERSION"')
        self.assertIn('run-id: ${{ steps.candidate.outputs.run }}', publish)

    def test_only_the_collector_joins_the_intel_job_to_the_other_platforms(self):
        release = (WORKFLOWS / 'release.yml').read_text()
        parts = re.split(r'(?m)^  ([\w-]+):\n', release.split('\njobs:\n', 1)[1])
        jobs = dict(zip(parts[1::2], parts[2::2]))
        package = (WORKFLOWS / 'package-release.yml').read_text()
        self.assertIn('\non:\n  workflow_call:\n', package)
        for job in ('archives', 'intel-archive'):
            self.assertIn('uses: ./.github/workflows/package-release.yml', jobs[job])
        self.assertCountEqual(re.findall(r'- platform: (\S+)', jobs['archives']), [
            'darwin-arm64', 'linux-x64', 'linux-arm64', 'windows-x64', 'windows-arm64',
        ])
        self.assertIn('platform: darwin-x64', jobs['intel-archive'])
        self.assertIn('target: x86_64-apple-darwin', jobs['intel-archive'])
        self.assertIn('name: alfonso-desktop-${{ steps.version.outputs.label }}-${{ inputs.platform }}', package)
        for job in ('intel-start', 'first-install'):
            self.assertEqual(re.findall(r'(?m)^    needs: (.+)$', jobs[job]), ['intel-archive'])
            self.assertIn('pattern: alfonso-desktop-*-darwin-x64', jobs[job])
        self.assertIn('continue-on-error: true', jobs['first-install'])
        self.assertIn("needs.intel-archive.result == 'success'", jobs['first-install'])
        self.assertIn("github.ref_name == 'rehearse/first-install' && needs.intel-archive.result == 'skipped'", jobs['first-install'])
        self.assertIn('pattern: alfonso-desktop-*-darwin-${{ matrix.arch }}', jobs['first-install'])
        needs, = re.findall(r'(?m)^    needs: \[([^\]]+)\]$', jobs['candidate'])
        self.assertCountEqual(needs.split(', '), ['archives', 'intel-archive', 'intel-start', 'license-reader'])
        self.assertIn('pattern: alfonso-desktop-*\n', jobs['candidate'])


class FinishedReaderTest(unittest.TestCase):
    NOTICE = 'THIRD-PARTY-NOTICES.md'
    LAYOUTS = {
        ('darwin', 'desktop'): ('Alfonso.app/Contents/MacOS/alfonso-desktop', 'Alfonso.app/Contents/Resources/'),
        ('darwin', 'setup'): ('Alfonso Setup.app/Contents/MacOS/alfonso-desktop', 'Alfonso Setup.app/Contents/Resources/'),
        ('linux', 'desktop'): ('alfonso-desktop', ''),
        ('linux', 'setup'): ('alfonso-setup', ''),
        ('windows', 'desktop'): ('Alfonso.exe', ''),
        ('windows', 'setup'): ('Alfonso Setup.exe', ''),
    }

    def setUp(self):
        import runpy
        self.read = runpy.run_path(str(READER))['read_notices']
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dist = Path(folder.name)
        self.decision = self.dist / 'setup-availability-darwin-x64.txt'
        self.decision.write_text('true\n')
        self.expected = []
        self.paths = {}
        for (system, product), (exe, resources) in self.LAYOUTS.items():
            name = resources + self.NOTICE
            self.paths[system, exe] = name
            for arch in ('x64', 'arm64'):
                path = self.dist / f'alfonso-{product}-{system}-{arch}.zip'
                self.expected.append(path.name.encode())
                with zipfile.ZipFile(path, 'w') as archive:
                    archive.writestr(exe, b'program')
                    archive.writestr(name, path.name.encode())

    def invoke(self):
        parsed = []

        def locate(command, *, text):
            reader, flag, system, exe = command
            self.assertEqual((reader, flag), ('reader', '--notice-path'))
            return self.paths[system, exe] + '\n'

        def parse(command, *, check):
            reader, file = command
            self.assertEqual(reader, 'reader')
            self.assertTrue(check)
            data = file.read_bytes()
            if not data or data == b'malformed':
                raise subprocess.CalledProcessError(1, command)
            parsed.append(data)

        with patch('subprocess.check_output', side_effect=locate), patch('subprocess.run', side_effect=parse), patch('builtins.print'):
            self.read('reader', self.dist)
        return parsed

    def test_parse_every_installed_notice_or_skip_only_unavailable_intel_setup(self):
        self.assertCountEqual(self.invoke(), self.expected)
        name = 'alfonso-setup-darwin-x64.zip'
        self.decision.write_text('false\n')
        with self.assertRaisesRegex(ValueError, 'unexpected Intel Setup'):
            self.invoke()
        (self.dist / name).unlink()
        self.expected.remove(name.encode())
        self.assertCountEqual(self.invoke(), self.expected)

    def test_fail_for_a_wrong_location_missing_zip_or_rejected_text(self):
        path = self.dist / 'alfonso-desktop-darwin-arm64.zip'
        exe, resources = self.LAYOUTS['darwin', 'desktop']
        for location, data, error in (
            (self.NOTICE, b'text', ValueError),
            (resources + self.NOTICE, b'', subprocess.CalledProcessError),
            (resources + self.NOTICE, b'malformed', subprocess.CalledProcessError),
        ):
            with self.subTest(location=location, data=data):
                with zipfile.ZipFile(path, 'w') as archive:
                    archive.writestr(exe, b'program')
                    archive.writestr(location, data)
                with self.assertRaises(error):
                    self.invoke()
        path.unlink()
        with self.assertRaises(FileNotFoundError):
            self.invoke()


if __name__ == '__main__':
    unittest.main()
