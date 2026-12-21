import json
import os
import pathlib
import re
import subprocess
import tempfile
import textwrap
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]
WORKFLOW = ROOT / '.github/workflows/desktop-shared.yml'
APP_JOBS = ['build-macos', 'build-linux-x64', 'build-linux-arm64', 'build-windows']
OTHER_JOBS = ['prepare', 'plugin-screens', 'build-verify-wasm', 'finalize']
LTO = 'CARGO_PROFILE_RELEASE_LTO: ${{ needs.prepare.outputs.release_lto }}'
CODEGEN_UNITS = 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS: ${{ needs.prepare.outputs.release_codegen_units }}'


def jobs():
    source = WORKFLOW.read_text()
    header, body = source.split('\njobs:\n', 1)
    blocks = re.split(r'^  ([a-z0-9-]+):\n', body, flags=re.M)
    return header, dict(zip(blocks[1::2], blocks[2::2]))


def step_script(job, name):
    start = job.index(f'      - name: {name}\n')
    run = job.index('        run: |\n', start) + len('        run: |\n')
    end = job.index('\n\n', run)
    return textwrap.dedent(job[run:end])


class DesktopBuildProfileTests(unittest.TestCase):
    def test_only_app_and_cli_builds_take_the_resolved_release_profile(self):
        header, by_name = jobs()
        self.assertNotIn('CARGO_PROFILE_RELEASE', header)
        self.assertIn('release_lto: ${{ steps.options.outputs.release_lto }}', by_name['prepare'])
        for name in APP_JOBS:
            with self.subTest(job=name):
                self.assertIn(LTO, by_name[name])
                self.assertIn(CODEGEN_UNITS, by_name[name])
                self.assertIn('needs: prepare', by_name[name])
        for name in OTHER_JOBS:
            with self.subTest(job=name):
                self.assertNotIn('CARGO_PROFILE_RELEASE', by_name[name])

    def test_linux_app_build_shares_the_cli_sidecar_target(self):
        _, by_name = jobs()
        for name, triple in [('build-linux-x64', 'x86_64-unknown-linux-gnu'),
                             ('build-linux-arm64', 'aarch64-unknown-linux-gnu')]:
            with self.subTest(job=name):
                job = by_name[name]
                self.assertIn(f'scripts/build-cli-sidecar.sh {triple}\n', job)
                args = re.findall(r'^\s+args: (.*)$', job, flags=re.M)
                self.assertEqual(len(args), 2)
                for line in args:
                    self.assertIn(f'--target {triple} ', line)
                bundles = re.findall(r'/mnt/target/(\S*)release/bundle/', job)
                self.assertEqual(set(bundles), {f'{triple}/'})

    def test_metrics_step_records_durations_and_sizes(self):
        _, by_name = jobs()
        for name in APP_JOBS:
            with self.subTest(job=name), tempfile.TemporaryDirectory() as tmp:
                tmp = pathlib.Path(tmp)
                (tmp / 'ci-tools').symlink_to(ROOT)
                summary = tmp / 'summary.md'
                env = {k: v for k, v in os.environ.items() if not k.startswith('DESKTOP_')}
                env.update(GITHUB_STEP_SUMMARY=str(summary), RUNNER_TEMP=str(tmp),
                           RELEASE_PROFILE='fat-1', RUST_CACHE='warm', RUST_CACHE_HIT='',
                           BUILD_OUTCOME='success', CARGO_PROFILE_RELEASE_LTO='fat',
                           CARGO_PROFILE_RELEASE_CODEGEN_UNITS='1',
                           DESKTOP_CLI_BUILD_SECONDS='754')
                env['DESKTOP_APP_BUILD_STARTED_AT'] = str(int(subprocess.check_output(
                    ['date', '+%s'], text=True)) - 125)
                script = step_script(by_name[name], 'Record build metrics')
                if name == 'build-windows':
                    script = script.replace('python ci-tools', 'python3 ci-tools', 1)
                notice = subprocess.check_output(['bash', '-euo', 'pipefail', '-c', script],
                                                 env=env, cwd=tmp, text=True)
                records = list((tmp / 'build-metrics').glob('*.json'))
                self.assertEqual(len(records), 1)
                record = json.loads(records[0].read_text())
                self.assertEqual(record['phases']['CLI sidecar'], 754)
                self.assertTrue(125 <= record['phases']['App build and bundle'] <= 130)
                self.assertEqual((record['lto'], record['codegen_units']), ('fat', '1'))
                self.assertIn('Main binary', [a['label'] for a in record['artifacts']])
                text = summary.read_text()
                self.assertIn('| CLI sidecar | 12m 34s |', text)
                self.assertIn('lto=fat, codegen-units=1', text)
                self.assertIn('::notice title=', notice)
                self.assertIn(f"name: build-metrics-{record['platform']}\n", by_name[name])

    def test_validation_artifact_uploads_can_be_skipped(self):
        _, by_name = jobs()
        for name in APP_JOBS:
            with self.subTest(job=name):
                self.assertRegex(by_name[name], r"validation artifacts\n        if: inputs.mode == "
                                                r"'validate' && inputs.upload_artifacts\n")

if __name__ == '__main__':
    unittest.main()
