import contextlib
import io
import json
import pathlib
import re
import sys
import tempfile
import unittest
import zipfile


ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts/ci'))
import size_limits  # noqa: E402

WORKFLOWS = ROOT / '.github/workflows'
CHECK_STEP = '- name: Check size limits\n'


def workflow_steps():
    """(workflow, job's steps) for every job that records build metrics."""
    for name in ('desktop-shared.yml', 'mobile-shared.yml'):
        body = (WORKFLOWS / name).read_text(encoding='utf-8').split('\njobs:\n', 1)[1]
        for job in re.split(r'^  [a-z0-9-]+:\n', body, flags=re.M)[1:]:
            if 'release_build.py record' in job:
                yield name, re.split(r'\n(?=      - name: )', job)


def one_step(steps, text):
    found = [s for s in steps if text in s]
    if len(found) != 1:
        raise AssertionError(f'expected one step with {text!r}, found {len(found)}')
    return found[0]


class SizeLimitTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.dir = pathlib.Path(tmp.name)
        self.limits = self.dir / 'limits.json'
        self.limits.write_text(json.dumps({'linux-x86_64': {'Deb': 1000}}))

    def run_check(self, *extra, platform='linux-x86_64', label='Deb', profile='fat-1'):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = size_limits.main(['--platform', platform, '--profile', profile,
                                     '--limits', str(self.limits),
                                     '--artifact', f'{label}={self.dir}/app.bin', *extra])
        return code, out.getvalue()

    def write(self, size):
        (self.dir / 'app.bin').write_bytes(b'x' * size)

    def test_passes_at_the_limit_and_fails_one_byte_above(self):
        self.write(1000)
        self.assertEqual(self.run_check()[0], 0)
        self.write(1001)
        code, out = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn('linux-x86_64 Deb is 1,001 bytes, 1 over its limit of 1,000.', out)

    def test_an_artifact_without_a_limit_fails(self):
        self.write(1)
        for change in ({'platform': 'freebsd'}, {'label': 'RPM'}):
            with self.subTest(change):
                code, out = self.run_check(**change)
                self.assertEqual(code, 1)
                self.assertIn('has no size limit', out)

    def test_a_missing_artifact_fails_unless_the_build_may_leave_it_out(self):
        self.assertEqual(self.run_check()[0], 1)
        self.assertEqual(self.run_check('--optional', 'Deb')[0], 0)

    def test_only_release_profile_builds_are_checked(self):
        self.write(5000)
        code, out = self.run_check(profile='thin-8')
        self.assertEqual(code, 0)
        self.assertIn('Not checked', out)

    def test_lists_the_largest_entries_first(self):
        with zipfile.ZipFile(self.dir / 'app.bin', 'w') as archive:
            archive.writestr('small.txt', b'x' * 10)
            archive.writestr('lib/big.so', b'x' * 2000)
        out = self.run_check()[1]
        self.assertLess(out.index('lib/big.so'), out.index('small.txt'))

    def test_lists_another_path_for_an_artifact_that_cannot_be_opened(self):
        self.write(1001)
        app = self.dir / 'App.app/Contents'
        app.mkdir(parents=True)
        (app / 'binary').write_bytes(b'x' * 42)
        out = self.run_check('--contents', f'Deb={self.dir}/App.app')[1]
        self.assertRegex(out, r'42  Contents/binary')


class WorkflowTests(unittest.TestCase):
    def test_every_recorded_release_artifact_is_checked_against_a_limit(self):
        # Ties the three lists together: what a job records, what it checks and
        # what has a limit. A new platform or bundle has to appear in all three.
        checked = {}
        for name, steps in workflow_steps():
            check = one_step(steps, CHECK_STEP)
            record = one_step(steps, 'release_build.py record')
            platform = re.search(r'--platform (\S+)', check).group(1)
            with self.subTest(workflow=name, platform=platform):
                shipped = dict(re.findall(r'--(?:download|archive) "([^=]+)=([^"]+)"', record))
                artifacts = dict(re.findall(r'--artifact "([^=]+)=([^"]+)"', check))
                self.assertEqual(artifacts, shipped)
                checked[platform] = set(artifacts)
        limits = json.loads(size_limits.LIMITS.read_text(encoding='utf-8'))
        self.assertEqual({platform: set(items) for platform, items in limits.items()}, checked)

    def test_an_oversized_artifact_stops_the_job_before_it_is_published(self):
        for name, steps in workflow_steps():
            position = steps.index(one_step(steps, CHECK_STEP))
            with self.subTest(workflow=name, step=position):
                self.assertNotIn('continue-on-error', steps[position])
                self.assertIn('- name: Upload build metrics\n', steps[position - 1])
                self.assertFalse([s for s in steps[:position] if 'gh release upload' in s])


if __name__ == '__main__':
    unittest.main()
