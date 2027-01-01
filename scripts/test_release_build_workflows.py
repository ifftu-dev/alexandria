import hashlib
import importlib.util
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]
WORKFLOWS = ROOT / '.github/workflows'
TOOL = ROOT / 'scripts/ci/release_build.py'
SHARED = ['desktop-shared.yml', 'mobile-shared.yml']


def load(path):
    spec = importlib.util.spec_from_file_location(path.stem, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


release_build = load(TOOL)
release_inputs = load(ROOT / 'scripts/ci/release_inputs.py')


def read(name):
    return (WORKFLOWS / name).read_text()


def jobs(name):
    header, body = read(name).split('\njobs:\n', 1)
    blocks = re.split(r'^  ([a-z0-9-]+):\n', body, flags=re.M)
    return header, dict(zip(blocks[1::2], blocks[2::2]))


def steps(job):
    return re.split(r'\n(?=      - name: )', job)


def step(job, name):
    found = [s for s in steps(job) if s.lstrip().startswith(f'- name: {name}\n')]
    if len(found) != 1:
        raise AssertionError(f'expected one "{name}" step, found {len(found)}')
    return found[0]


def script(step_text):
    """The shell script of a step with one `run: |` block."""
    body = step_text.split('        run: |\n', 1)[1]
    # A less indented line, such as a comment on the next step, ends the block.
    body = re.split(r'^(?! {10}|$)', body, maxsplit=1, flags=re.M)[0]
    return '\n'.join(line[10:] for line in body.splitlines())


def fake_command(directory, name, text):
    path = directory / name
    path.write_text(f'#!/usr/bin/env bash\n{text}\n')
    path.chmod(0o755)


def run_tool(*args, env=None):
    return subprocess.run([sys.executable, str(TOOL), *args], capture_output=True, text=True,
                          env=env)


class BuildOptionsTests(unittest.TestCase):
    def test_profiles_map_to_cargo_settings(self):
        self.assertEqual(release_build.resolve_options('validate', 'fat-1', 'warm'),
                         {'release_profile': 'fat-1', 'release_lto': 'fat', 'release_codegen_units': '1'})
        self.assertEqual(release_build.resolve_options('validate', 'fat-4', 'cold'),
                         {'release_profile': 'fat-4', 'release_lto': 'fat', 'release_codegen_units': '4'})
        self.assertEqual(release_build.resolve_options('validate', 'thin-8', 'restore-only'),
                         {'release_profile': 'thin-8', 'release_lto': 'thin',
                          'release_codegen_units': '8'})

    def test_auto_picks_each_platforms_validation_profile(self):
        self.assertEqual(release_build.VALIDATION_PROFILES,
                         {'android': 'fat-4', 'ios': 'thin-8', 'desktop': 'thin-8'})
        for platform, (profile, lto, units) in {'android': ('fat-4', 'fat', '4'),
                                                'ios': ('thin-8', 'thin', '8'),
                                                'desktop': ('thin-8', 'thin', '8')}.items():
            with self.subTest(platform=platform):
                self.assertEqual(release_build.resolve_options('validate', 'auto', 'restore-only',
                                                               platform=platform),
                                 {'release_profile': profile, 'release_lto': lto,
                                  'release_codegen_units': units})

    def test_a_named_profile_applies_to_every_platform(self):
        for profile in release_build.PROFILES:
            for platform in release_build.VALIDATION_PROFILES:
                with self.subTest(profile=profile, platform=platform):
                    self.assertEqual(release_build.resolve_options('validate', profile, 'warm',
                                                                   platform=platform)['release_profile'],
                                     profile)

    def test_releases_ship_only_the_cargo_toml_profile(self):
        cargo = (ROOT / 'Cargo.toml').read_text()
        release = cargo.split('[profile.release]\n', 1)[1].split('\n\n', 1)[0]
        self.assertIn('codegen-units = 1', release)
        self.assertIn('lto = true', release)
        self.assertEqual(release_build.resolve_options('release', 'fat-1', 'warm')['release_lto'], 'fat')
        for platform in release_build.VALIDATION_PROFILES:
            self.assertEqual(release_build.resolve_options('release', 'fat-1', 'warm',
                                                           platform=platform)['release_profile'], 'fat-1')
            for profile in ('fat-4', 'thin-8', 'auto'):
                with self.subTest(profile=profile, platform=platform), \
                        self.assertRaises(release_build.OptionError):
                    release_build.resolve_options('release', profile, 'warm', platform=platform)

    def test_rejects_unknown_values_and_misused_source_sha(self):
        bad = [('ship', 'fat-1', 'warm', ''), ('validate', 'thin-16', 'warm', ''),
               ('validate', 'fat-1', 'hot', ''), ('validate', 'fat-1', 'warm', 'main'),
               ('release', 'fat-1', 'warm', 'a' * 40), ('validate', 'auto', 'warm', '', 'windows')]
        for args in bad:
            with self.subTest(args=args), self.assertRaises(release_build.OptionError):
                release_build.resolve_options(*args)
        release_build.resolve_options('validate', 'fat-1', 'warm', 'a' * 40)

    def test_options_command_writes_step_outputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            output = pathlib.Path(tmp, 'output')
            env = dict(os.environ, GITHUB_OUTPUT=str(output))
            ok = run_tool('options', '--mode', 'validate', '--profile', 'thin-8',
                          '--rust-cache', 'cold', env=env)
            self.assertEqual(ok.returncode, 0, ok.stderr)
            self.assertEqual(output.read_text(),
                             'release_profile=thin-8\nrelease_lto=thin\nrelease_codegen_units=8\n')
            for profile in ('thin-8', 'fat-4', 'auto'):
                with self.subTest(profile=profile):
                    refused = run_tool('options', '--mode', 'release', '--profile', profile,
                                       '--rust-cache', 'warm', '--platform', 'android',
                                       '--platform', 'ios', env=env)
                    self.assertEqual(refused.returncode, 1)
                    self.assertIn('::error::', refused.stderr)

    def mobile_outputs(self, mode, profile, *platforms):
        with tempfile.TemporaryDirectory() as tmp:
            output = pathlib.Path(tmp, 'output')
            args = [arg for platform in platforms for arg in ('--platform', platform)]
            done = run_tool('options', '--mode', mode, '--profile', profile, '--rust-cache',
                            'restore-only', *args, env=dict(os.environ, GITHUB_OUTPUT=str(output)))
            self.assertEqual(done.returncode, 0, done.stderr)
            return dict(line.split('=', 1) for line in output.read_text().split())

    def test_mobile_options_resolve_each_platform(self):
        # mobile-shared.yml always asks for both, so combined runs get both.
        self.assertEqual(self.mobile_outputs('validate', 'auto', 'android', 'ios'), {
            'android_release_profile': 'fat-4', 'android_release_lto': 'fat',
            'android_release_codegen_units': '4',
            'ios_release_profile': 'thin-8', 'ios_release_lto': 'thin',
            'ios_release_codegen_units': '8'})
        for mode, profile in [('validate', 'fat-1'), ('validate', 'fat-4'),
                              ('validate', 'thin-8'), ('release', 'fat-1')]:
            with self.subTest(mode=mode, profile=profile):
                lto, units = release_build.PROFILES[profile]
                self.assertEqual(self.mobile_outputs(mode, profile, 'android', 'ios'), {
                    f'{platform}_{key}': value for platform in ('android', 'ios')
                    for key, value in (('release_profile', profile), ('release_lto', lto),
                                       ('release_codegen_units', units))})


class BuildMetricsTests(unittest.TestCase):
    def record(self, tmp, profile, seconds, size, sha='a' * 40, cache='cold'):
        artifact = pathlib.Path(tmp, f'{profile}.apk')
        artifact.write_bytes(b'x' * size)
        env = dict(os.environ, CARGO_PROFILE_RELEASE_LTO=release_build.PROFILES[profile][0],
                   CARGO_PROFILE_RELEASE_CODEGEN_UNITS=release_build.PROFILES[profile][1],
                   GITHUB_RUN_ID=profile, GITHUB_STEP_SUMMARY=str(pathlib.Path(tmp, 'summary.md')))
        done = run_tool('record', '--platform', 'android-aarch64', '--now', str(1000 + seconds),
                        '--out', str(pathlib.Path(tmp, 'metrics', f'{profile}.json')),
                        '--profile', profile, '--rust-cache', cache, '--outcome', 'success',
                        '--source-sha', sha, '--cache-hit', 'Gradle=true',
                        '--phase', 'Setup before the build=60', '--phase', 'Skipped=',
                        '--phase-since', 'Native build=1000',
                        '--artifact', f'Rust library={artifact}', '--download', f'APK={artifact}',
                        '--archive', 'AAB=/nonexistent/*.aab', '--install', f'App={tmp}',
                        env=env)
        self.assertEqual(done.returncode, 0, done.stderr)
        return done

    def test_record_writes_json_and_summary(self):
        with tempfile.TemporaryDirectory() as tmp:
            done = self.record(tmp, 'fat-1', 3099, 2 * 1048576, cache='warm')
            data = json.loads(pathlib.Path(tmp, 'metrics/fat-1.json').read_text())
            self.assertEqual(data['phases'], {'Setup before the build': 60, 'Skipped': None,
                                              'Native build': 3099})
            self.assertEqual([(a['label'], a['kind'], a['bytes']) for a in data['artifacts']],
                             [('Rust library', 'build', 2 * 1048576), ('AAB', 'archive', None),
                              ('APK', 'download', 2 * 1048576),
                              ('App', 'install', 2 * 1048576)])
            self.assertEqual(data['extra_cache_hits'], {'Gradle': 'true'})
            summary = pathlib.Path(tmp, 'summary.md').read_text()
            self.assertIn('| Native build | 51m 39s |', summary)
            self.assertIn('| Skipped | not timed |', summary)
            self.assertIn('| APK | download: the file users or the updater download | 2.0 MiB |',
                          summary)
            self.assertIn('| AAB | archive: store upload archive; devices never download it as is '
                          '| not produced |', summary)
            self.assertNotIn('not release figures', summary)
            self.assertIn('| Rust cache | warm, exact hit false |', summary)
            self.assertIn('::notice title=android-aarch64 fat-1 build::', done.stdout)

    def test_benchmark_profiles_say_their_sizes_are_not_release_figures(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.record(tmp, 'thin-8', 10, 1)
            self.assertIn('Built with thin-8, not the fat-1 profile releases ship',
                          pathlib.Path(tmp, 'summary.md').read_text())

    def test_deb_install_size_is_the_declared_installed_size(self):
        with tempfile.TemporaryDirectory() as tmp:
            deb = pathlib.Path(tmp, 'app.deb')
            deb.write_bytes(b'deb')
            fake = pathlib.Path(tmp, 'dpkg-deb')
            fake.write_text('#!/bin/sh\n[ "$3" = Installed-Size ] && echo 2048\n')
            fake.chmod(0o755)
            env = dict(os.environ, PATH=f'{tmp}:{os.environ["PATH"]}')
            done = run_tool('record', '--platform', 'linux', '--profile', 'fat-1',
                            '--rust-cache', 'warm', '--out', str(pathlib.Path(tmp, 'm.json')),
                            '--download', f'Deb={deb}', '--install', f'Deb installed={deb}', env=env)
            self.assertEqual(done.returncode, 0, done.stderr)
            data = json.loads(pathlib.Path(tmp, 'm.json').read_text())
            self.assertEqual([(a['label'], a['bytes'], a.get('note')) for a in data['artifacts']],
                             [('Deb', 3, None), ('Deb installed', 2048 * 1024, 'declared by the package')])

    def test_compare_puts_profiles_side_by_side_against_the_release_profile(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.record(tmp, 'thin-8', 3354, 3 * 1048576)
            self.record(tmp, 'fat-1', 3099, 2 * 1048576)
            table = run_tool('compare', str(pathlib.Path(tmp, 'metrics')))
            self.assertEqual(table.returncode, 0, table.stderr)
            rows = [line for line in table.stdout.splitlines() if line.startswith('| fat') or
                    line.startswith('| thin')]
            self.assertTrue(rows[0].startswith('| fat-1 |'))
            self.assertIn('| 2.0 MiB |', rows[0])
            self.assertIn('| APK [download] |', table.stdout)
            self.assertIn('55m 54s (+8%)', rows[1])
            self.assertIn('3.0 MiB (+50%)', rows[1])
            self.assertNotIn('Warning', table.stdout)

    def test_compare_warns_when_sources_differ(self):
        with tempfile.TemporaryDirectory() as tmp:
            self.record(tmp, 'thin-8', 10, 1)
            self.record(tmp, 'fat-1', 10, 1, sha='b' * 40)
            table = run_tool('compare', str(pathlib.Path(tmp, 'metrics')))
            self.assertIn('Warning: these builds come from 2 different commits', table.stdout)


class SharedWorkflowTests(unittest.TestCase):
    def test_inputs_default_to_the_release_profile_and_a_warm_cache(self):
        for name in SHARED:
            with self.subTest(workflow=name):
                header, _ = jobs(name)
                self.assertRegex(header, r'release_profile:\n(?:        .*\n)*?        default: fat-1\n')
                self.assertRegex(header, r'rust_cache:\n(?:        .*\n)*?        default: warm\n')
                self.assertNotIn('CARGO_PROFILE_RELEASE_LTO: thin', read(name))

    def test_only_default_branch_validation_builds_save_native_caches(self):
        expected = ("SAVE_NATIVE_CACHES: ${{ inputs.mode == 'validate' && inputs.rust_cache == 'warm' && "
                    "(github.event_name == 'schedule' || github.ref == format('refs/heads/{0}', "
                    "github.event.repository.default_branch)) }}")
        for name in SHARED:
            with self.subTest(workflow=name):
                header, by_name = jobs(name)
                self.assertIn(expected, header)
                caches = [s for job in by_name.values() for s in steps(job)
                          if 'swatinem/rust-cache@' in s]
                self.assertTrue(caches)
                for cache in caches:
                    self.assertIn("if: inputs.rust_cache != 'cold'", cache)
                    self.assertRegex(cache, r'key: .*-\$\{\{ (inputs\.|needs\.prepare\.outputs'
                                            r'\.(android|ios)_)release_profile \}\}\n')
                    self.assertIn("save-if: ${{ env.SAVE_NATIVE_CACHES == 'true' }}", cache)
                saves = re.findall(r'^.*save.*$', read(name), flags=re.M | re.I)
                for line in saves:
                    if 'save-if' in line or 'actions/cache/save' in line:
                        continue
                    self.assertNotRegex(line, r'save-always|lookup-only')

    def test_validation_runs_never_share_the_release_draft_lock(self):
        for name in SHARED:
            with self.subTest(workflow=name):
                header, by_name = jobs(name)
                self.assertIn('${{ inputs.release_profile }}-${{ inputs.rust_cache }}', header)
                self.assertIn("group: ${{ inputs.mode == 'release' && format('release-draft-{0}', "
                              "inputs.tag) ||", by_name['prepare'])

    def test_source_sha_replaces_the_tag_only_for_validation(self):
        for name in SHARED:
            with self.subTest(workflow=name):
                header, by_name = jobs(name)
                self.assertIn("BUILD_REF: ${{ inputs.source_sha != '' && inputs.source_sha || "
                              "format('refs/tags/{0}', inputs.tag) }}", header)
                self.assertIn("if: inputs.source_sha == ''", step(by_name['prepare'],
                                                                 'Validate tag exists on GitHub'))
                self.assertIn('--source-sha "$SOURCE_SHA"', step(by_name['prepare'],
                                                                 'Resolve build options'))

    def test_tooling_comes_from_the_workflow_commit_without_credentials(self):
        for name in SHARED:
            _, by_name = jobs(name)
            for job_name, job in by_name.items():
                if 'ci-tools/scripts/ci/release_build.py' not in job:
                    continue
                with self.subTest(workflow=name, job=job_name):
                    tools = step(job, 'Checkout release build tooling')
                    self.assertIn('ref: ${{ github.workflow_sha }}', tools)
                    self.assertIn('persist-credentials: false', tools)
                    self.assertIn('sparse-checkout: scripts/ci', tools)

    def test_metrics_never_fail_a_build(self):
        for name in SHARED:
            metric_steps = [s for job in jobs(name)[1].values() for s in steps(job)
                            if re.match(r'\s*- name: (Record|Upload) (build|size) metrics\n', s)
                            or 'app_sizes.py' in s]
            self.assertTrue(metric_steps)
            for metric in metric_steps:
                with self.subTest(workflow=name, step=metric.splitlines()[0]):
                    self.assertIn('continue-on-error: true', metric)
                    if 'app_sizes.py' in metric:
                        self.assertRegex(metric, r'timeout-minutes: \d+\n')

    def test_device_sizes_run_after_publishing_and_outside_the_outputs(self):
        _, by_name = jobs('mobile-shared.yml')
        for job_name, platform in (('build-android', 'android'), ('build-ios', 'ios')):
            with self.subTest(job=job_name):
                names = [s.lstrip().splitlines()[0] for s in steps(by_name[job_name])]
                sizes = names.index(f'- name: Record {"Android" if platform == "android" else "iOS"} '
                                    'per-device sizes')
                self.assertEqual(names[sizes + 1:], ['- name: Upload size metrics'])
                text = step(by_name[job_name], names[sizes][len('- name: '):])
                self.assertIn(f'app_sizes.py {platform} ', text)
                self.assertIn('--out "$RUNNER_TEMP/size-metrics/', text)
                self.assertNotIn('gen/apple/build/', text.split('--out', 1)[1])
                upload = step(by_name[job_name], 'Upload size metrics')
                self.assertIn(f'name: build-metrics-{"android-aarch64" if platform == "android" else "ios"}'
                              '-device-sizes\n', upload)
        android = step(by_name['build-android'], 'Record Android per-device sizes')
        for job_name in ('build-android', 'build-ios'):
            size_steps = [s for s in steps(by_name[job_name])
                          if 'app_sizes.py' in s or '- name: Upload size metrics\n' in s]
            self.assertEqual(len(size_steps), 2)
            for size_step in size_steps:
                with self.subTest(job=job_name, step=size_step.lstrip().splitlines()[0]):
                    self.assertRegex(size_step, r"\n        if: .* && \(inputs.mode == 'release' \|\| "
                                                r"inputs.upload_artifacts\)\n")
        self.assertIn('--work-dir "$TMPDIR/app-sizes"', android)
        self.assertNotRegex(android.lower(), r'keystore|\.jks|--ks|secrets\.')
        verify = step(by_name['build-ios'], 'Verify TestFlight processing')
        self.assertIn('set -euo pipefail', verify)
        self.assertIn('| tee "$RUNNER_TEMP/testflight-processing.log"', verify)

    def test_collected_installers_reach_the_release_under_friendly_names(self):
        _, by_name = jobs('desktop-shared.yml')
        mac = 'alexandria/target/aarch64-apple-darwin/release/bundle'
        linux = 'mnt/target/{}-unknown-linux-gnu/release/bundle'
        x64, arm64 = linux.format('x86_64'), linux.format('aarch64')
        for job_name, collect, label, built, expected in (
                ('build-macos', 'Collect macOS artifacts', 'macOS',
                 [f'{mac}/dmg/Alexandria_1.2.3_aarch64.dmg', f'{mac}/dmg/bundle_dmg.sh',
                  f'{mac}/macos/Alexandria.app.tar.gz', f'{mac}/macos/Alexandria.app.tar.gz.sig'],
                 ['Alexandria-1.2.3-macOS-Apple-Silicon.dmg', 'Alexandria_aarch64.app.tar.gz',
                  'Alexandria_aarch64.app.tar.gz.sig']),
                ('build-macos', 'Collect macOS artifacts', 'macOS',
                 [f'{mac}/dmg/Alexandria_1.2.3_aarch64.dmg', f'{mac}/macos/Alexandria.app.tar.gz'],
                 ['Alexandria-1.2.3-macOS-Apple-Silicon.dmg']),
                ('build-linux-x64', 'Collect and rename Linux x64 artifacts', 'Linux',
                 [f'{x64}/appimage/Alexandria_1.2.3_amd64.AppImage', f'{x64}/deb/Alexandria_1.2.3_amd64.deb'],
                 ['Alexandria-1.2.3-Linux-x86_64.AppImage', 'Alexandria-1.2.3-Linux-x86_64.deb']),
                ('build-linux-arm64', 'Collect and rename Linux ARM64 artifacts', 'Linux ARM64',
                 [f'{arm64}/appimage/Alexandria_1.2.3_aarch64.AppImage',
                  f'{arm64}/deb/Alexandria_1.2.3_arm64.deb'],
                 ['Alexandria-1.2.3-Linux-ARM64.AppImage', 'Alexandria-1.2.3-Linux-ARM64.deb'])):
            with self.subTest(job=job_name, files=len(built)), tempfile.TemporaryDirectory() as tmp:
                tmp = pathlib.Path(tmp)
                for name in built:
                    (tmp / name).parent.mkdir(parents=True, exist_ok=True)
                    (tmp / name).write_text(name)
                fake_command(tmp, 'gh', 'printf "%s\\n" "$@" > "$UPLOADS"')
                env = dict(os.environ, PATH=f'{tmp}:{os.environ["PATH"]}', RUNNER_TEMP=str(tmp),
                           GITHUB_OUTPUT=str(tmp / 'output'), UPLOADS=str(tmp / 'uploads'),
                           RELEASE_TAG='v1.2.3', GITHUB_REPOSITORY='o/r')
                body = script(step(by_name[job_name], collect)).replace('/mnt/target', 'mnt/target')
                subprocess.run(['bash', '-c', body], env=env, cwd=tmp, check=True)
                env['ARTIFACT_DIR'] = (tmp / 'output').read_text().strip().split('=', 1)[1]
                upload = step(by_name[job_name], f'Upload {label} installers to the release')
                subprocess.run(['bash', '-e', '-c', script(upload)], env=env, cwd=tmp, check=True)
                uploads = (tmp / 'uploads').read_text().splitlines()
                self.assertEqual(uploads[:3], ['release', 'upload', 'v1.2.3'])
                self.assertEqual([pathlib.Path(u).name for u in uploads[3:-3]], expected)
                self.assertEqual(uploads[-3:], ['--clobber', '--repo', 'o/r'])

    def test_mobile_jobs_take_their_own_resolved_profile(self):
        header, by_name = jobs('mobile-shared.yml')
        options = step(by_name['prepare'], 'Resolve build options')
        self.assertIn('--platform android --platform ios', options)
        for platform in ('android', 'ios'):
            for key in ('release_profile', 'release_lto', 'release_codegen_units'):
                self.assertIn(f'{platform}_{key}: ${{{{ steps.options.outputs.{platform}_{key} }}}}',
                              by_name['prepare'])
        for name, platform, other in (('build-ios', 'ios', 'android'),
                                      ('build-android', 'android', 'ios')):
            with self.subTest(job=name):
                job = by_name[name]
                self.assertIn(f'CARGO_PROFILE_RELEASE_LTO: ${{{{ needs.prepare.outputs.{platform}_release_lto }}}}',
                              job)
                self.assertIn('CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '
                              f'${{{{ needs.prepare.outputs.{platform}_release_codegen_units }}}}', job)
                self.assertIn('name: Record build metrics', job)
                # Cache key, timing record and size report all name the built profile.
                self.assertIn(f'-${{{{ needs.prepare.outputs.{platform}_release_profile }}}}\n',
                              step(job, 'Cache Rust artifacts'))
                size = 'Android' if platform == 'android' else 'iOS'
                for name_ in ('Record build metrics', f'Record {size} per-device sizes'):
                    self.assertIn(f'RELEASE_PROFILE: ${{{{ needs.prepare.outputs.{platform}_release_profile }}}}',
                                  step(job, name_))
                self.assertNotIn('inputs.release_profile', job)
                self.assertNotIn(f'outputs.{other}_', job)

    def test_gradle_cache_holds_dependencies_only_and_saves_like_rust(self):
        _, by_name = jobs('mobile-shared.yml')
        job = by_name['build-android']
        restore = step(job, 'Restore Gradle dependencies')
        save = step(job, 'Save Gradle dependencies')
        paths = re.findall(r'^            (/\S+)$', restore, flags=re.M)
        self.assertEqual(paths, ['/mnt/gradle/caches/modules-2', '/mnt/gradle/wrapper/dists'])
        self.assertEqual(re.findall(r'^            (/\S+)$', save, flags=re.M), paths)
        for text in (restore, save):
            self.assertNotRegex(text.lower(), r'keystore|\.jks|signing|google-services')
        self.assertIn("env.SAVE_NATIVE_CACHES == 'true'", save)
        self.assertIn("steps.build-android.outcome == 'success'", save)
        self.assertIn('key: ${{ steps.gradle-cache.outputs.cache-primary-key }}', save)
        self.assertLess(job.index('name: Restore Gradle dependencies'),
                        job.index('name: Decode Android keystore'))


class CallerTests(unittest.TestCase):
    def test_releases_pin_the_shipping_profile(self):
        for name in ('release-desktop.yml', 'release-mobile.yml'):
            with self.subTest(workflow=name):
                text = read(name)
                self.assertIn('      release_profile: fat-1\n', text)
                self.assertNotIn('rust_cache:', text)

    def test_validation_offers_every_profile_and_cache_mode(self):
        defaults = {'validate-desktop.yml': release_build.VALIDATION_PROFILES['desktop'],
                    'validate-mobile.yml': release_build.AUTO_PROFILE}
        for name, default in defaults.items():
            with self.subTest(workflow=name):
                text = read(name)
                profiles = re.search(r'release_profile:\n(?:        .*\n)*?        options:\n'
                                     r'((?:          - .*\n)+)', text).group(1)
                offered = list(release_build.PROFILES)
                if default == release_build.AUTO_PROFILE:
                    offered.insert(0, default)
                self.assertEqual(re.findall(r'- (\S+)', profiles), offered)
                caches = re.search(r'rust_cache:\n(?:        .*\n)*?        options:\n'
                                   r'((?:          - .*\n)+)', text).group(1)
                self.assertEqual(tuple(re.findall(r'- (\S+)', caches)), release_build.RUST_CACHE_MODES)
                self.assertIn('release_profile: ${{ inputs.release_profile }}', text)
                self.assertIn('rust_cache: ${{ inputs.rust_cache }}', text)
                # Fast by default; fat-1 stays selectable for production parity.
                self.assertRegex(text, r'release_profile:\n(?:        .*\n)*?        default: '
                                       + re.escape(default) + r'\n')
                self.assertIn('production parity', text)
                # Validation never adds cache entries unless asked to.
                self.assertRegex(text, r'rust_cache:\n(?:        .*\n)*?        default: restore-only\n')

    def test_only_manual_validation_can_choose_a_non_release_profile(self):
        for path in sorted(WORKFLOWS.glob('*.yml')):
            text = path.read_text()
            for value in re.findall(r'^\s+release_profile: (.+)$', text, flags=re.M):
                with self.subTest(workflow=path.name, value=value):
                    if path.name in ('validate-desktop.yml', 'validate-mobile.yml'):
                        self.assertEqual(value, '${{ inputs.release_profile }}')
                    elif path.name not in SHARED:
                        self.assertEqual(value, release_build.RELEASE_PROFILE)


class CacheWarmTests(unittest.TestCase):
    def setUp(self):
        self.text = read('release-cache-warm.yml')
        self.header, self.jobs = jobs('release-cache-warm.yml')

    def test_runs_without_secrets_or_write_access(self):
        self.assertNotRegex(self.text, r'secrets[.:]')
        permissions = re.search(r'^permissions:\n((?:  .*\n)+)', self.text, flags=re.M).group(1)
        self.assertEqual(sorted(re.findall(r'^  (\S+): (\S+)$', permissions, flags=re.M)),
                         [('actions', 'read'), ('contents', 'read')])
        self.assertNotIn('pull_request', self.header)
        self.assertIn('cancel-in-progress: false', self.header)

    def test_builds_the_pushed_commit_as_a_nonpublishing_release_profile_validation(self):
        for name in ('desktop', 'mobile'):
            with self.subTest(job=name):
                job = self.jobs[name]
                self.assertIn(f'uses: ./.github/workflows/{name}-shared.yml', job)
                self.assertIn('mode: validate', job)
                self.assertIn('source_sha: ${{ github.sha }}', job)
                self.assertIn('release_profile: fat-1', job)
                self.assertIn('rust_cache: warm', job)
                self.assertIn('upload_artifacts: false', job)
        self.assertIn('include_ios: false', self.jobs['mobile'])
        self.assertIn('include_windows: false', self.jobs['desktop'])

    def test_tag_gives_a_version_android_accepts(self):
        # Tauri refuses to build an Android package versioned 0.0.0.
        tags = re.findall(r'^      tag: v(\d+\.\d+\.\d+)-cache-warm$', self.text, flags=re.M)
        self.assertEqual(len(tags), 2)
        self.assertNotIn('0.0.0', tags)

    def test_failed_android_builds_never_save_an_incomplete_entry(self):
        _, mobile = jobs('mobile-shared.yml')
        self.assertIn('cache-on-failure: false', step(mobile['build-android'], 'Cache Rust artifacts'))

    def test_skips_device_size_reports_that_releases_still_make(self):
        # Size steps run when mode == 'release' || upload_artifacts. Warming
        # turns uploads off, releases never do, so releases keep the reports.
        self.assertIn('upload_artifacts: false', self.jobs['mobile'])
        self.assertIn('mode: validate', self.jobs['mobile'])
        header, _ = jobs('mobile-shared.yml')
        self.assertRegex(header, r'upload_artifacts:\n(?:        .*\n)*?        default: true\n')
        for name in ('release-mobile.yml', 'validate-mobile.yml'):
            with self.subTest(workflow=name):
                self.assertNotIn('upload_artifacts', read(name))

    def test_plan_looks_up_the_keys_the_shared_workflows_write(self):
        plan = self.jobs['plan']
        self.assertIn("github.ref == format('refs/heads/{0}', github.event.repository.default_branch)",
                      plan)
        _, desktop = jobs('desktop-shared.yml')
        _, mobile = jobs('mobile-shared.yml')
        desktop_prefix = re.search(r'DESKTOP: (\S+)', plan).group(1)
        for job, suffix in [('build-macos', 'macos-'), ('build-linux-x64', 'linux-x64-'),
                            ('build-linux-arm64', 'linux-arm64-')]:
            with self.subTest(job=job):
                key = re.search(r'key: (.+)', step(desktop[job], 'Cache Rust artifacts')).group(1)
                expected = 'v0-rust-' + key.replace('${{ inputs.release_profile }}', 'fat-1') + f'-{job}'
                self.assertEqual(f'{desktop_prefix}-{suffix}', f'{expected}-')
                self.assertIn(f'"${{DESKTOP}}-{suffix}"', plan)
        key = re.search(r'key: (.+)', step(mobile['build-android'], 'Cache Rust artifacts')).group(1)
        expected = ('v0-rust-' + key.replace('${{ needs.prepare.outputs.android_release_profile }}',
                                             release_build.resolve_options(
                                                 'validate', 'fat-1', 'warm',
                                                 platform='android')['release_profile'])
                    + '-build-android-')
        self.assertEqual(re.search(r'ANDROID: (\S+)', plan).group(1), expected)
        gradle = re.search(r'key: (gradle-android-)\$\{\{ runner.os \}\}-',
                           step(mobile['build-android'], 'Restore Gradle dependencies')).group(1)
        self.assertIn(f'{gradle}Linux-', plan)

    def test_plan_step_rebuilds_only_missing_platforms_unless_pushed_or_forced(self):
        script = step(self.jobs['plan'], 'Find platforms without warm caches')
        body = script.split('        run: |\n', 1)[1]
        body = '\n'.join(line[10:] for line in body.splitlines())
        with tempfile.TemporaryDirectory() as tmp:
            tmp = pathlib.Path(tmp)
            fake = tmp / 'gh'
            # Only the macOS and Gradle entries exist.
            fake.write_text('#!/usr/bin/env bash\ncase "$2" in\n'
                            '  *build-macos-*|*gradle-android-*) echo 1 ;;\n  *) echo 0 ;;\nesac\n')
            fake.chmod(0o755)

            def plan(event, force='false'):
                output = tmp / f'out-{event}-{force}'
                env = dict(os.environ, PATH=f'{tmp}:{os.environ["PATH"]}', GITHUB_OUTPUT=str(output),
                           GITHUB_REPOSITORY='o/r', EVENT=event, FORCE=force,
                           CACHE_REF='refs/heads/main',
                           DESKTOP=re.search(r'DESKTOP: (\S+)', script).group(1),
                           ANDROID=re.search(r'ANDROID: (\S+)', script).group(1))
                subprocess.run(['bash', '-c', body], env=env, check=True, capture_output=True)
                return dict(line.split('=', 1) for line in output.read_text().split())

            self.assertEqual(plan('schedule'), {'macos': 'false', 'linux': 'true',
                                                'android': 'true', 'desktop': 'true'})
            self.assertEqual(set(plan('push').values()), {'true'})
            self.assertEqual(set(plan('workflow_dispatch', 'true').values()), {'true'})


# Keys as they appear in `with:` blocks, and the shape of an exact version.
EXACT_VERSIONS = {'node-version': r'\d+\.\d+\.\d+', 'java-version': r'\d+\.\d+\.\d+\+\d+',
                  'toolchain': r'\d+\.\d+\.\d+', 'python-version': r'\d+\.\d+\.\d+'}
# Package managers that only serve current versions. Each checks its own
# signatures or digests, but a release cannot name exact bytes, so every
# package is listed here: adding one is a decision, not a side effect.
SYSTEM_PACKAGES = {
    'brew install': {'cmake', 'ffmpeg@9', 'libtool', 'automake', 'autoconf', 'bash'},
    'apt-get install': {
        'cmake', 'libwebkit2gtk-4.1-dev', 'libappindicator3-dev', 'librsvg2-dev', 'patchelf',
        'libasound2-dev', 'nasm', 'libclang-dev', 'pkg-config', 'libv4l-dev', 'libxcb1-dev',
        'libxcb-randr0-dev', 'libdbus-1-dev', 'libopus-dev', 'libssl-dev', 'libx264-dev',
        'libva-dev', 'libgbm-dev', 'libdrm-dev', 'libvdpau-dev', 'xdg-utils', 'clang', 'llvm'},
    'pacman -Sy': {'autoconf', 'automake', 'libtool', 'make'},
}
ANDROID_PACKAGES = {'platform-tools', "'ndk;26.3.11579264'"}
# Reads of this repository's own API and release, which nothing installs.
OWN_DOWNLOADS = (r'^curl .*"\$\{GITHUB_API_URL\}/repos/\$\{GITHUB_REPOSITORY\}/git/ref/tags/\$\{RELEASE_TAG\}"'
                 r'\s+>/dev/null',
                 r'^gh release download "\$\{RELEASE_TAG\}" --repo "\$\{GITHUB_REPOSITORY\}"\s+'
                 r'--pattern latest\.json ')


def unpinned_inputs(text):
    """Lines of a workflow or shell script that bring in bytes it does not fix."""
    text = re.sub(r'^\s*#.*$', '', text, flags=re.M)
    text = re.sub(r'\\\n\s*', ' ', text)
    found = []
    for line in text.splitlines():
        line = line.strip()
        command = re.sub(r'^(- )?(run: |if ! )', '', line)

        def need(ok):
            if not ok:
                found.append(line)

        if match := re.match(r'(?:- )?uses: (\S+)', line):
            need(match[1].startswith('./') or re.search(r'@[0-9a-f]{40}$', match[1]))
        if match := re.match(r'(?:image|container): (\S+)', line):
            need(re.search(r'@sha256:[0-9a-f]{64}$', match[1]))
        if match := re.match(r"([a-z-]+): '?([^'#]*?)'?$", line):
            need(match[1] not in EXACT_VERSIONS or re.fullmatch(EXACT_VERSIONS[match[1]], match[2]))
        if line.startswith('packages: '):
            need(line.removeprefix('packages: ') in ANDROID_PACKAGES)
        need(not re.search(r'\b(npx|pnpm|yarn|bunx?|pipx|uvx)\b|\bnpm (install|i|add|update|exec|x)\b', line))
        if re.search(r'\bpip3?\b.* install\b', line):
            need('--require-hashes' in line and '--only-binary :all:' in line)
        if re.search(r'\bcargo install\b', line):
            need('--locked' in line and '--version' in line)
        if re.search(r'\bcargo (build|run|test|rustc)\b', line):
            need('--locked' in line)
        need(not re.search(r'\b(cargo binstall|go install|gem install|choco|winget|git clone|rustup update)\b', line))
        if re.search(r'\b(curl|wget|Invoke-WebRequest|iwr|Invoke-RestMethod|irm|gh release download)\b', line,
                     flags=re.I):
            need(any(re.search(own, command) for own in OWN_DOWNLOADS))
        need(not re.search(r'releases/latest|/(master|main|latest|continuous)/', line))
        for manager, allowed in SYSTEM_PACKAGES.items():
            if manager in line:
                names = line.split(manager, 1)[1].strip('"').split()
                need({n for n in names if not n.startswith('-')} <= allowed)
        if re.search(r'\b(brew|apt-get|apt|pacman)\b.* (install|upgrade|-S\w*)\b', line):
            need(any(manager in line for manager in SYSTEM_PACKAGES))
    return found


def release_workflows():
    """The release and cache-warming workflows, and every workflow they call."""
    names = ['release-desktop.yml', 'release-mobile.yml', 'release-cache-warm.yml',
             'validate-desktop.yml', 'validate-mobile.yml']
    for name in names:
        names.extend(called for called in re.findall(r'uses: \./\.github/workflows/(\S+)', read(name))
                     if called not in names)
    return names


class PinnedInputTests(unittest.TestCase):
    def test_release_workflows_fix_every_input(self):
        names = release_workflows()
        self.assertLessEqual({*SHARED, 'plugin-screens.yml'}, set(names))
        for name in names:
            with self.subTest(workflow=name):
                self.assertEqual(unpinned_inputs(read(name)), [])

    def test_scripts_the_release_runs_fix_every_input(self):
        called = {path for name in release_workflows()
                  for path in re.findall(r'\bscripts/[\w./-]+\.sh\b', read(name))}
        self.assertIn('scripts/build-cli-sidecar.sh', called)
        for path in sorted(called):
            with self.subTest(script=path):
                self.assertEqual(unpinned_inputs((ROOT / path).read_text()), [])

    def test_unpinned_inputs_are_reported(self):
        sha = 'a' * 40
        for line in (
                'uses: actions/checkout@v5', 'uses: actions/checkout@main', 'uses: a/b@' + sha[:12],
                'image: debian:12', "node-version: '24'", "java-version: '21'", 'toolchain: stable',
                'run: npx tauri build', 'npx -y @tauri-apps/cli@2.11.4 signer sign x',
                'run: npm install --no-save @tauri-apps/cli@2.11.4',
                'python3 -m pip install --quiet pyjwt', 'pip install -r requirements.txt',
                'python3 -m pip install --require-hashes -r r.txt',
                'cargo install wasm-bindgen-cli', 'cargo install wasm-bindgen-cli --version 1.2.3',
                'cargo build --release', 'git clone https://github.com/a/b',
                'curl -fsSLO https://example.org/tool.zip', 'run: wget https://example.org/tool.zip',
                'Invoke-WebRequest -Uri $url -OutFile tool.zip',
                'gh release download "${RELEASE_TAG}" --repo "${GITHUB_REPOSITORY}" --pattern "${artifact}"',
                'gh release download \\\n  v1 --repo a/b',
                'url=https://github.com/a/b/releases/latest/download/tool',
                'url=https://raw.githubusercontent.com/a/b/master/tool.sh',
                'brew install cmake openssl', 'run: sudo apt-get install -y ffmpeg', 'brew upgrade',
                "packages: 'ndk;27.0.1'"):
            with self.subTest(line=line):
                self.assertNotEqual(unpinned_inputs(line), [])
        for line in (f'uses: actions/checkout@{sha} # v5', 'uses: ./.github/workflows/a.yml',
                     "node-version: '24.22.1'", 'run: npm ci', '# npx is not used here',
                     'python -m pip install --only-binary :all: \\\n  --require-hashes -r r.txt',
                     'cargo install a --version 1.2.3 --locked', 'run: brew install cmake'):
            with self.subTest(line=line):
                self.assertEqual(unpinned_inputs(line), [])

    def test_steps_with_secrets_install_download_and_build_nothing(self):
        fetching = re.compile(r'\b(npm (ci|install)|pip3? install|cargo (build|run|install|test)|brew|apt-get|'
                              r'pacman|curl|gh release download|release_inputs\.py|gradlew|'
                              r'tauri( \w+)? build)\b|tauri-action@|build-cli-sidecar')
        for name in SHARED:
            for job_name, job in jobs(name)[1].items():
                for text in steps(job):
                    text = re.sub(r'^\s*#.*$', '', text, flags=re.M)
                    secrets = set(re.findall(r'secrets\.(\w+)', text))
                    label = text.lstrip().splitlines()[0]
                    if not label.startswith('- name:'):
                        # The job's own settings: whether a secret is set, never its value.
                        self.assertNotRegex(text, r"secrets\.\w+\b(?! != '')")
                        continue
                    # Xcode compiles and signs the iOS archive in one command.
                    if secrets <= {'GITHUB_TOKEN'} or label == '- name: Build signed iOS artifacts':
                        continue
                    with self.subTest(workflow=name, job=job_name, step=label):
                        self.assertNotRegex(text, fetching)

    def test_installed_signing_tools_come_from_the_lockfile(self):
        desktop, mobile = read('desktop-shared.yml'), read('mobile-shared.yml')
        self.assertNotIn('TAURI_CLI_VERSION', desktop + mobile)
        for line in re.findall(r'^.*\btauri (?:build|bundle|signer|ios build|android build)\b.*$',
                               re.sub(r'^\s*#.*\n', '', desktop + mobile, flags=re.M), flags=re.M):
            with self.subTest(line=line.strip()):
                self.assertIn('./node_modules/.bin/tauri ', line)

    def test_pinned_files_have_fixed_urls_and_digests(self):
        for name, files in release_inputs.INPUTS.items():
            for file, (url, digest) in files.items():
                with self.subTest(input=name, file=file):
                    self.assertRegex(digest, r'^[0-9a-f]{64}$')
                    self.assertTrue(url.startswith('https://github.com/')
                                    or re.match(r'https://raw\.githubusercontent\.com/[^/]+/[^/]+/[0-9a-f]{40}/', url))
                    self.assertNotRegex(url, r'/(latest|continuous|master|main|nightly)/')
        for name in re.findall(r'release_inputs\.py fetch (\S+)', read('desktop-shared.yml')):
            self.assertIn(name, release_inputs.INPUTS)

    def test_pinned_files_match_the_versions_that_use_them(self):
        lock = json.loads((ROOT / 'package-lock.json').read_text())['packages']
        self.assertEqual(release_inputs.APPIMAGE_TAURI_CLI, lock['node_modules/@tauri-apps/cli']['version'],
                         'check the AppImage tools in scripts/ci/release_inputs.py against this Tauri CLI')
        crates = {c['name']: c['version']
                  for c in tomllib.loads((ROOT / 'Cargo.lock').read_text())['package']}
        self.assertEqual(release_inputs.LIBSODIUM_CRATE, crates['libsodium-sys-stable'],
                         'check the libsodium file names in scripts/ci/release_inputs.py against this crate')
        major = crates['ffmpeg-sys-next'].split('.')[0]
        self.assertTrue(release_inputs.FFMPEG_VERSION.startswith(f'n{major}.'))

    def test_python_packages_and_ffmpeg_source_are_exact(self):
        text = (ROOT / 'scripts/ci/store-requirements.txt').read_text()
        packages = [p for p in re.split(r'\n(?=\S)', text) if not p.startswith('#')]
        self.assertGreaterEqual(len(packages), 3)
        for package in packages:
            with self.subTest(package=package.splitlines()[0]):
                self.assertRegex(package, r'^[\w-]+==[\w.]+ ')
                self.assertRegex(package, r'--hash=sha256:[0-9a-f]{64}')
        build = (ROOT / 'patches/ffmpeg-sys-next/build.rs').read_text()
        self.assertRegex(build, r'const FFMPEG_COMMIT: &str = "[0-9a-f]{40}";')
        self.assertNotIn('"clone"', build)

    def test_a_download_is_kept_only_when_its_digest_matches(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = pathlib.Path(tmp, 'source')
            source.write_bytes(b'tool')
            digest = hashlib.sha256(b'tool').hexdigest()
            dest = pathlib.Path(tmp, 'dest')
            release_inputs.fetch({'tool': (source.as_uri(), digest)}, dest)
            self.assertEqual((dest / 'tool').read_bytes(), b'tool')
            other = pathlib.Path(tmp, 'other')
            with self.assertRaisesRegex(SystemExit, 'does not match its pinned SHA-256'):
                release_inputs.fetch({'tool': (source.as_uri(), 'f' * 64)}, other)
            self.assertEqual(list(other.iterdir()), [])


# Makes a minisign key pair and signs files the way Tauri does.
SIGN_JS = """
const c = require('crypto'), fs = require('fs');
const [config, ...files] = process.argv.slice(1);
const b64 = (...l) => Buffer.from(l.join('\\n') + '\\n').toString('base64');
const { publicKey, privateKey } = c.generateKeyPairSync('ed25519');
const raw = publicKey.export({ format: 'der', type: 'spki' }).subarray(-32);
const pubkey = b64('untrusted comment: key', Buffer.concat([Buffer.from('Ed12345678'), raw]).toString('base64'));
fs.writeFileSync(config, JSON.stringify({ plugins: { updater: { pubkey } } }));
for (const file of files) {
  const s = c.sign(null, c.createHash('blake2b512').update(fs.readFileSync(file)).digest(), privateKey);
  fs.writeFileSync(file + '.sig', b64('untrusted comment: sig',
    Buffer.concat([Buffer.from('ED12345678'), s]).toString('base64'), 'trusted comment: t',
    c.sign(null, Buffer.concat([s, Buffer.from('t')]), privateKey).toString('base64')));
}
"""


def has_finalize_tools():
    if not all(shutil.which(tool) for tool in ('bash', 'jq', 'node', 'sha256sum')):
        return False
    version = subprocess.check_output(['bash', '-c', 'echo "${BASH_VERSINFO[0]}"'], text=True)
    return int(version) >= 4


@unittest.skipUnless(has_finalize_tools(), 'needs bash 4, jq, node and sha256sum')
class FinalizeTests(unittest.TestCase):
    MAC = 'release-macos-arm64/Alexandria_aarch64.app.tar.gz'
    DMG = 'release-macos-arm64/Alexandria-1.2.3-macOS-Apple-Silicon.dmg'
    WINDOWS = 'release-windows-x86_64/Alexandria-1.2.3-Windows-x64-Setup.exe'
    DEB = 'release-linux-x86_64/Alexandria-1.2.3-Linux-x86_64.deb'
    APPIMAGE = 'release-linux-x86_64/Alexandria-1.2.3-Linux-x86_64.AppImage'

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.tmp = pathlib.Path(directory.name)
        self.job = jobs('desktop-shared.yml')[1]['finalize']
        (self.tmp / 'ci-tools').symlink_to(ROOT)
        (self.tmp / 'alexandria/src-tauri').mkdir(parents=True)
        (self.tmp / 'alexandria/target/release').mkdir(parents=True)
        fake_command(self.tmp / 'alexandria/target/release', 'alexandria-update-sign',
                     'echo "$*" >> "$SIGNED"\n[ "$1" != sign ] || echo signature > "$4"')
        fake_command(self.tmp, 'gh', 'case "$*" in\n  *assets*) cat "$ASSETS" ;;\n'
                     '  *"--pattern latest.json"*) cp "$PUBLISHED" published.json ;;\n'
                     '  *) exit 9 ;;\nesac')
        self.env = dict(os.environ, PATH=f'{self.tmp}:{os.environ["PATH"]}', RELEASE_TAG='v1.2.3',
                        GITHUB_REPOSITORY='o/r', RELEASE_ID='7', SIGNED=str(self.tmp / 'signed'),
                        ASSETS=str(self.tmp / 'served'), PUBLISHED=str(self.tmp / 'earlier.json'))

    def build(self, *names, unsigned=()):
        paths = [self.tmp / 'installers' / name for name in (*names, *unsigned)]
        for path in paths:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(path.name)
        subprocess.run(['node', '-e', SIGN_JS, str(self.tmp / 'alexandria/src-tauri/tauri.conf.json'),
                        *map(str, paths[:len(names)])], check=True)

    def serve(self, extra=''):
        """Put the built files on the release, as `gh api --jq` lists them."""
        listed = subprocess.check_output(['bash', '-c', 'sha256sum installers/*/*'], cwd=self.tmp, text=True)
        (self.tmp / 'served').write_text(
            re.sub(r'^(\w+) [ *]\S*/', r'sha256:\1  ', listed, flags=re.M) + extra)

    def run_step(self, name):
        return subprocess.run(['bash', '-c', script(step(self.job, name))], env=self.env, cwd=self.tmp,
                              capture_output=True, text=True)

    def finalize(self):
        verified = self.run_step('Verify installers')
        self.assertEqual(verified.returncode, 0, verified.stderr)
        done = self.run_step('Sign updater artifacts with SLH-DSA and build latest.json')
        self.assertEqual(done.returncode, 0, done.stderr)
        return json.loads((self.tmp / 'latest.json').read_text())

    def test_takes_installers_from_this_run_and_verifies_before_signing(self):
        names = [s.lstrip().splitlines()[0] for s in steps(self.job) if s.lstrip().startswith('- name:')]
        order = [names.index(f'- name: {name}') for name in (
            'Build SLH-DSA updater signer', "Download this run's installers", 'Verify installers',
            'Sign updater artifacts with SLH-DSA and build latest.json', 'Upload SLH-DSA signatures',
            'Upload latest.json', 'Publish release as latest')]
        self.assertEqual(order, sorted(order))
        download = step(self.job, "Download this run's installers")
        self.assertIn('uses: actions/download-artifact@', download)
        self.assertNotRegex(download, r'run-id|github-token|repository')
        sign = step(self.job, 'Sign updater artifacts with SLH-DSA and build latest.json')
        self.assertNotIn('GH_TOKEN', sign)
        self.assertEqual(self.job.count('secrets.ALEXANDRIA_UPDATE_SLHDSA_SECRET_KEY'), 1)

    def test_signs_each_updater_artifact_and_lists_it(self):
        self.build(self.MAC, self.WINDOWS, self.APPIMAGE, self.DEB, unsigned=[self.DMG])
        self.serve('sha256:0  plugin-index.json\n')
        manifest = self.finalize()
        self.assertEqual(manifest['version'], '1.2.3')
        self.assertEqual(set(manifest['platforms']), {'darwin-aarch64', 'windows-x86_64', 'linux-x86_64'})
        mac = manifest['platforms']['darwin-aarch64']
        self.assertEqual(mac['url'], 'https://github.com/o/r/releases/download/v1.2.3/'
                                     'Alexandria_aarch64.app.tar.gz')
        self.assertEqual(mac['signature'], (self.tmp / 'installers' / f'{self.MAC}.sig').read_text())
        self.assertEqual(sorted(p.name for p in (self.tmp / 'signatures').iterdir()),
                         sorted(f'{pathlib.Path(n).name}.slhdsa.sig'
                                for n in (self.MAC, self.WINDOWS, self.APPIMAGE)))

    def test_a_partial_run_keeps_the_entries_of_the_same_version(self):
        earlier = {'darwin-aarch64': {'signature': 'old', 'url': 'old'},
                   'windows-x86_64': {'signature': 'kept', 'url': 'kept'}}
        for version, expected in (('1.2.3', {'darwin-aarch64', 'windows-x86_64'}),
                                  ('1.2.2', {'darwin-aarch64'})):
            with self.subTest(version=version):
                (self.tmp / 'earlier.json').write_text(json.dumps({'version': version, 'platforms': earlier}))
                self.build(self.MAC)
                self.serve('sha256:0  latest.json\n')
                manifest = self.finalize()
                self.assertEqual(set(manifest['platforms']), expected)
                self.assertNotEqual(manifest['platforms']['darwin-aarch64']['signature'], 'old')

    def assert_refused(self, message):
        done = self.run_step('Verify installers')
        self.assertNotEqual(done.returncode, 0)
        self.assertIn(message, done.stderr)

    def test_refuses_a_file_its_signature_does_not_match(self):
        self.build(self.MAC)
        (self.tmp / 'installers' / self.MAC).write_text('another file')
        self.serve()
        self.assert_refused('the signature does not match the file')

    def test_refuses_a_signature_by_another_key(self):
        self.build(self.MAC)
        self.build(self.WINDOWS)  # a new key pair, now the pinned one
        self.serve()
        self.assert_refused('Alexandria_aarch64.app.tar.gz: the signature does not match the file')

    def test_refuses_a_release_that_serves_other_bytes(self):
        self.build(self.MAC)
        self.serve()
        served = self.tmp / 'served'
        served.write_text(served.read_text().replace('sha256:', 'sha256:0', 1))
        self.assert_refused('is not the file this run built')

    def test_refuses_a_platform_without_a_signed_installer(self):
        self.build(unsigned=[self.DMG])
        self.serve()
        self.assert_refused('no signed installer')


if __name__ == '__main__':
    unittest.main()
