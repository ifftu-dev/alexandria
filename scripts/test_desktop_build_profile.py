import os
import pathlib
import re
import subprocess
import tempfile
import textwrap
import unittest


WORKFLOW = pathlib.Path(__file__).resolve().parents[1] / '.github/workflows/desktop-shared.yml'
APP_JOBS = ['build-macos', 'build-linux-x64', 'build-linux-arm64', 'build-windows']
OTHER_JOBS = ['prepare', 'plugin-screens', 'build-verify-wasm', 'finalize']
THIN_LTO = 'CARGO_PROFILE_RELEASE_LTO: thin'
CODEGEN_UNITS = 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS: "8"'


def jobs():
    source = WORKFLOW.read_text()
    header, body = source.split('\njobs:\n', 1)
    blocks = re.split(r'^  ([a-z0-9-]+):\n', body, flags=re.M)
    return header, dict(zip(blocks[1::2], blocks[2::2]))


def report_script(job):
    start = job.index('      - name: Report build durations')
    run = job.index('        run: |\n', start) + len('        run: |\n')
    end = job.index('\n\n', run)
    return textwrap.dedent(job[run:end])


class DesktopBuildProfileTests(unittest.TestCase):
    def test_only_app_and_cli_builds_use_the_fast_release_profile(self):
        header, by_name = jobs()
        self.assertNotIn('CARGO_PROFILE_RELEASE', header)
        for name in APP_JOBS:
            with self.subTest(job=name):
                self.assertIn(THIN_LTO, by_name[name])
                self.assertIn(CODEGEN_UNITS, by_name[name])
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

    def test_duration_report_reaches_the_step_summary(self):
        _, by_name = jobs()
        for name in APP_JOBS:
            with self.subTest(job=name), tempfile.TemporaryDirectory() as tmp:
                summary = pathlib.Path(tmp, 'summary.md')
                env = dict(os.environ, GITHUB_STEP_SUMMARY=str(summary), GITHUB_JOB=name,
                           CARGO_PROFILE_RELEASE_LTO='thin', CARGO_PROFILE_RELEASE_CODEGEN_UNITS='8',
                           DESKTOP_CLI_BUILD_SECONDS='754', RUST_CACHE_HIT='')
                env['DESKTOP_APP_BUILD_STARTED_AT'] = str(int(subprocess.check_output(
                    ['date', '+%s'], text=True)) - 125)
                notice = subprocess.check_output(['bash', '-euo', 'pipefail', '-c',
                                                  report_script(by_name[name])],
                                                 env=env, text=True)
                text = summary.read_text()
                self.assertIn(f'### {name} build durations', text)
                self.assertIn('| CLI sidecar | 12m 34s |', text)
                self.assertRegex(text, r'\| App build and bundle \| 2m 0[5-9]s \|')
                self.assertIn('lto=thin, codegen-units=8', text)
                self.assertIn('Rust cache exact hit: false', text)
                self.assertIn('::notice title=', notice)

    def test_duration_report_survives_a_build_that_never_started(self):
        _, by_name = jobs()
        with tempfile.TemporaryDirectory() as tmp:
            summary = pathlib.Path(tmp, 'summary.md')
            env = {k: v for k, v in os.environ.items() if not k.startswith('DESKTOP_')}
            env.update(GITHUB_STEP_SUMMARY=str(summary), GITHUB_JOB='build-windows',
                       CARGO_PROFILE_RELEASE_LTO='thin', CARGO_PROFILE_RELEASE_CODEGEN_UNITS='8')
            subprocess.check_call(['bash', '-euo', 'pipefail', '-c',
                                   report_script(by_name['build-windows'])],
                                  env=env, stdout=subprocess.DEVNULL)
            self.assertIn('| App build and bundle | not run |', summary.read_text())


if __name__ == '__main__':
    unittest.main()
