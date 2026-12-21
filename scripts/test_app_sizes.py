import hashlib
import io
import json
import os
import pathlib
import sys
import tempfile
import unittest
import urllib.error
from contextlib import redirect_stdout
from unittest import mock


ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts/ci'))
import app_sizes  # noqa: E402
import release_build  # noqa: E402

# Stands in for `java -jar bundletool.jar ...`, answering like bundletool 1.18.
FAKE_JAVA = r'''#!/usr/bin/env python3
import pathlib, sys
args = sys.argv[3:]
opts = dict(a.split('=', 1) for a in args if a.startswith('--') and '=' in a)
pathlib.Path(sys.argv[0] + '.log').open('a').write(' '.join(args) + '\n')
if args[0] == 'build-apks':
    pathlib.Path(opts['--output']).write_bytes(b'apks')
elif args[:2] == ['get-size', 'total']:
    print('MIN,MAX')
    print('3000000,3000000' if '--device-spec' in opts else '2000000,4000000')
elif args[0] == 'extract-apks':
    out = pathlib.Path(opts['--output-dir'])
    out.mkdir()
    (out / 'base-master.apk').write_bytes(b'x' * 5000000)
    (out / 'base-arm64_v8a.apk').write_bytes(b'x' * 1000000)
'''


def args(tmp, **extra):
    values = dict(platform='android-aarch64', profile='fat-1', source_sha='a' * 40,
                  out=str(pathlib.Path(tmp, 'out', 'sizes.json')))
    values.update(extra)
    return [f'--{key.replace("_", "-")}={value}' for key, value in values.items()]


class AndroidSizeTests(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__('shutil').rmtree(self.tmp))
        bin_dir = self.tmp / 'bin'
        bin_dir.mkdir()
        self.java = bin_dir / 'java'
        self.java.write_text(FAKE_JAVA)
        self.java.chmod(0o755)
        self.jar = self.tmp / 'bundletool.jar'
        self.jar.write_bytes(b'pretend bundletool')
        (self.tmp / 'app.aab').write_bytes(b'aab')
        self.summary = self.tmp / 'summary.md'
        env = {'PATH': f'{bin_dir}{os.pathsep}{os.environ["PATH"]}',
               'GITHUB_STEP_SUMMARY': str(self.summary), 'GITHUB_RUN_ID': '7'}
        for patch in (mock.patch.dict(os.environ, env),
                      mock.patch.object(app_sizes, 'BUNDLETOOL_URL', self.jar.as_uri()),
                      mock.patch.object(app_sizes, 'BUNDLETOOL_SHA256',
                                        hashlib.sha256(self.jar.read_bytes()).hexdigest())):
            patch.start()
            self.addCleanup(patch.stop)

    def run_android(self, profile='fat-1'):
        argv = ['android'] + args(self.tmp, profile=profile, aab=str(self.tmp / '*.aab'),
                                  device_specs=str(ROOT / 'scripts/ci/android-device-specs.json'),
                                  work_dir=str(self.tmp / 'work'))
        stdout = io.StringIO()
        with redirect_stdout(stdout):
            self.assertEqual(app_sizes.main(argv), 0)
        return json.loads((self.tmp / 'out/sizes.json').read_text()), stdout.getvalue()

    def test_reports_bundletool_estimates_per_device_from_scratch_space(self):
        report, stdout = self.run_android()
        self.assertEqual((report['status'], report['basis']), ('ok', 'estimate'))
        self.assertEqual(report['source'], f'bundletool {app_sizes.BUNDLETOOL_VERSION}')
        self.assertEqual(report['range']['download_min_bytes'], 2000000)
        self.assertIsNone(report['range']['install_min_bytes'])
        specs = json.loads((ROOT / 'scripts/ci/android-device-specs.json').read_text())
        self.assertEqual([d['device'] for d in report['devices']], [s['name'] for s in specs])
        for device in report['devices']:
            self.assertEqual(device['download_bytes'], 3000000)
            self.assertEqual(device['apk_files_bytes'], 6000000)
            # Only Apple reports a true install size; APK files are a lower bound.
            self.assertIsNone(device['install_bytes'])
        # Nothing is left beside the build outputs.
        self.assertEqual(sorted(p.name for p in self.tmp.iterdir()),
                         ['app.aab', 'bin', 'bundletool.jar', 'out', 'summary.md', 'work'])
        self.assertEqual(list((self.tmp / 'work').iterdir()), [])
        calls = pathlib.Path(str(self.java) + '.log').read_text()
        self.assertIn(f'build-apks --bundle={self.tmp / "app.aab"}', calls)
        self.assertNotIn('--ks', calls)
        summary = self.summary.read_text()
        self.assertIn('Source: bundletool', summary)
        self.assertIn('(estimate)', summary)
        self.assertIn('≥ 5.7 MiB (APK files)', summary)
        self.assertNotIn('not release sizes', summary)
        self.assertIn('::notice title=android-aarch64 per-device sizes::', stdout)

    def test_benchmark_profiles_say_they_are_not_release_sizes(self):
        self.run_android(profile='thin-8')
        self.assertIn('Built with thin-8, not the fat-1 profile', self.summary.read_text())

    def test_checksum_mismatch_refuses_to_run_bundletool(self):
        with mock.patch.object(app_sizes, 'BUNDLETOOL_SHA256', '0' * 64):
            report, stdout = self.run_android()
        self.assertEqual(report['status'], 'unavailable')
        self.assertIn('checksum mismatch', report['reason'])
        self.assertEqual((report['range'], report['devices']), (None, []))
        self.assertFalse(pathlib.Path(str(self.java) + '.log').exists())
        self.assertIn('::warning title=android-aarch64 per-device sizes::', stdout)
        self.assertIn('Not available: bundletool', self.summary.read_text())

    def test_missing_bundle_or_failing_tool_is_reported_not_raised(self):
        (self.tmp / 'app.aab').unlink()
        report, _ = self.run_android()
        self.assertEqual(report['reason'], 'no App Bundle (.aab) was produced')
        (self.tmp / 'app.aab').write_bytes(b'aab')
        self.java.write_text('#!/bin/sh\necho "boom" >&2\nexit 3\n')
        report, _ = self.run_android()
        self.assertEqual(report['reason'], 'bundletool build-apks failed: boom')

    def test_parses_only_the_expected_csv(self):
        self.assertEqual(app_sizes.parse_size_csv('MIN,MAX\n1,2\n'), (1, 2))
        with self.assertRaises(app_sizes.Unavailable):
            app_sizes.parse_size_csv('SDK,MIN,MAX\n28,1,2\n29,3,4\n')


class IosSizeTests(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(lambda: __import__('shutil').rmtree(self.tmp))
        self.log = self.tmp / 'testflight.log'
        self.summary = self.tmp / 'summary.md'
        patch = mock.patch.dict(os.environ, {'GITHUB_STEP_SUMMARY': str(self.summary)})
        patch.start()
        self.addCleanup(patch.stop)

    def run_ios(self, responses=None):
        argv = ['ios'] + args(self.tmp, platform='ios-aarch64-app-store-connect',
                              testflight_log=str(self.log), wait_seconds=5, poll_seconds=0)
        calls = []

        def get(resource, params=None):
            calls.append(resource)
            answer = responses.pop(0)
            if isinstance(answer, Exception):
                raise answer
            return answer
        with mock.patch.object(app_sizes, 'asc_client', return_value=get), \
                redirect_stdout(io.StringIO()):
            self.assertEqual(app_sizes.main(argv), 0)
        return json.loads((self.tmp / 'out/sizes.json').read_text()), calls

    def build(self):
        return {'included': [
            {'type': 'buildBundles', 'id': 'clip', 'attributes': {'bundleType': 'APP_CLIP'}},
            {'type': 'buildBundles', 'id': 'main', 'attributes': {'bundleType': 'APP'}}]}

    def test_runs_without_a_processed_upload_say_why(self):
        report, calls = self.run_ios()
        self.assertEqual(report['status'], 'unavailable')
        self.assertIn('no TestFlight processing record', report['reason'])
        self.assertEqual(calls, [])
        self.log.write_text('Apple processing: VALID\n')
        report, _ = self.run_ios()
        self.assertIn('did not report an App Store Connect build id', report['reason'])

    def test_reads_apple_sizes_for_the_processed_app_bundle_after_waiting(self):
        self.log.write_text('Apple processing: VALID\n'
                            '{"app_store_connect_build_id": "b1", "processing_state": "VALID"}\n')
        sizes = {'data': [
            {'attributes': {'deviceModel': 'iPhone12,1', 'osVersion': '17.0',
                            'downloadBytes': 40000000, 'installBytes': 90000000}},
            {'attributes': {'deviceModel': 'Universal', 'downloadBytes': 60000000,
                            'installBytes': 120000000}}],
            'links': {'next': 'https://api.appstoreconnect.apple.com/v1/next'}}
        more = {'data': [{'attributes': {'deviceModel': 'iPad13,1', 'osVersion': '18.0',
                                         'downloadBytes': 45000000, 'installBytes': 95000000}}]}
        report, calls = self.run_ios([
            urllib.error.URLError('down'), self.build(), {'data': []}, self.build(), sizes, more])
        self.assertEqual(calls, ['builds/b1', 'builds/b1', 'buildBundles/main/buildBundleFileSizes',
                                 'builds/b1', 'buildBundles/main/buildBundleFileSizes',
                                 'https://api.appstoreconnect.apple.com/v1/next'])
        self.assertEqual((report['status'], report['basis']), ('ok', 'Apple-reported'))
        self.assertEqual([d['device'] for d in report['devices']],
                         ['Universal', 'iPad13,1 (iOS 18.0)', 'iPhone12,1 (iOS 17.0)'])
        self.assertEqual(report['range'], {'download_min_bytes': 40000000,
                                           'download_max_bytes': 60000000,
                                           'install_min_bytes': 90000000,
                                           'install_max_bytes': 120000000})
        summary = self.summary.read_text()
        self.assertIn('Source: App Store Connect (Apple-reported).', summary)
        self.assertIn('| iPhone12,1 (iOS 17.0) | 38.1 MiB | 85.8 MiB |', summary)

    def test_refusals_and_timeouts_are_reported_not_raised(self):
        self.log.write_text('{"app_store_connect_build_id": "b1"}\n')
        refused = urllib.error.HTTPError('u', 403, 'Forbidden', {}, io.BytesIO())
        self.addCleanup(refused.close)
        report, _ = self.run_ios([refused])
        self.assertEqual(report['reason'], 'App Store Connect refused the size request (HTTP 403)')
        with mock.patch.object(app_sizes.time, 'monotonic', side_effect=[0, 0, 10]):
            report, _ = self.run_ios([self.build(), {'data': []}, self.build(), {'data': []}])
        self.assertIn('published no file sizes within 5s', report['reason'])


class CompareSizeReportTests(unittest.TestCase):
    def test_compare_lists_device_size_reports_by_profile(self):
        with tempfile.TemporaryDirectory() as tmp:
            for profile, low in (('thin-8', 3), ('fat-1', 2)):
                report = {'schema': release_build.SIZE_REPORT_SCHEMA, 'platform': 'android-aarch64',
                          'profile': profile, 'run_id': profile, 'run_attempt': '1', 'status': 'ok',
                          'source': 'bundletool 1.18.3', 'basis': 'estimate',
                          'range': {'download_min_bytes': low * 1048576,
                                    'download_max_bytes': 4 * 1048576,
                                    'install_min_bytes': None, 'install_max_bytes': None}}
                pathlib.Path(tmp, f'{profile}.json').write_text(json.dumps(report))
            stdout = io.StringIO()
            with redirect_stdout(stdout):
                self.assertEqual(release_build.main(['compare', tmp]), 0)
            rows = [line for line in stdout.getvalue().splitlines() if line.startswith('| fat')
                    or line.startswith('| thin')]
            self.assertEqual(rows[0], '| fat-1 | bundletool 1.18.3 (estimate) | 2.0 MiB – 4.0 MiB '
                                      '| not reported | fat-1/1 |')
            self.assertTrue(rows[1].startswith('| thin-8 |'))


if __name__ == '__main__':
    unittest.main()
