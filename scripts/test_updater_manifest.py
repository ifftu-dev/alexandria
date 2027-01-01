"""The finalize job of the desktop release, run step by step on local files."""

import io
import json
import os
import pathlib
import plistlib
import re
import shutil
import subprocess
import tarfile
import tempfile
import unittest

from test_release_inputs import ROOT, workflow


# Makes a minisign key pair and signs files the way Tauri does. An argument is
# a file, or FILE=NAME to sign it under another name.
SIGN_JS = """
const c = require('crypto'), fs = require('fs');
const [config, ...files] = process.argv.slice(1);
const b64 = (...l) => Buffer.from(l.join('\\n') + '\\n').toString('base64');
const { publicKey, privateKey } = c.generateKeyPairSync('ed25519');
const raw = publicKey.export({ format: 'der', type: 'spki' }).subarray(-32);
const pubkey = b64('untrusted comment: key', Buffer.concat([Buffer.from('Ed12345678'), raw]).toString('base64'));
fs.writeFileSync(config, JSON.stringify({ plugins: { updater: { pubkey } } }));
for (const argument of files) {
  const [file, name = require('path').basename(file)] = argument.split('=');
  const comment = `timestamp:1\\tfile:${name}`;
  const s = c.sign(null, c.createHash('blake2b512').update(fs.readFileSync(file)).digest(), privateKey);
  fs.writeFileSync(file + '.sig', b64('untrusted comment: sig',
    Buffer.concat([Buffer.from('ED12345678'), s]).toString('base64'), 'trusted comment: ' + comment,
    c.sign(null, Buffer.concat([s, Buffer.from(comment)]), privateKey).toString('base64')));
}
"""
# Stands in for alexandria-update-sign: a signature names the file's digest, and
# a release signature its version and platform too. FAULT names a command that
# goes wrong: check-key refuses the key, the others write a useless signature.
SIGNER = """#!/usr/bin/env python3
import hashlib, os, pathlib, sys
command, *args = sys.argv[1:]
fault = os.environ.get('FAULT') == command
if command == 'check-key':
    sys.exit('not the pinned key' if fault else 0)
else:
    digest = hashlib.sha256(pathlib.Path(args[0]).read_bytes()).hexdigest()
    options = dict(zip(args[1::2], args[2::2]))
    signature = args[0] + ('.release.slhdsa.sig' if command.endswith('-release') else '.slhdsa.sig')
    if command.endswith('-release'):
        digest = f"release {options['--version']} {options['--platform']} {digest}"
    if command.startswith('sign'):
        pathlib.Path(options.get('--out', signature)).write_text('x' if fault else digest)
    elif pathlib.Path(options.get('--sig', signature)).read_text() != digest:
        sys.exit(f'{command}: SLH-DSA signature does not verify')
"""
# Serves the files of one directory as the assets of release 7, and uploads to it.
GH = """#!/usr/bin/env python3
import hashlib, json, os, pathlib, shutil, sys
if sys.argv[1:4] == ['release', 'upload', os.environ['RELEASE_TAG']]:
    for file in sys.argv[4:sys.argv.index('--clobber')]:
        shutil.copy(file, os.environ['RELEASE'])
    sys.exit()
assert sys.argv[1] == 'api'
path = sys.argv[2].removeprefix('repos/o/r/releases/')
files = sorted(pathlib.Path(os.environ['RELEASE']).iterdir())
if path.startswith('7/assets?'):
    for i, file in enumerate(files):
        print(json.dumps({'id': i, 'name': file.name,
                          'digest': 'sha256:' + hashlib.sha256(file.read_bytes()).hexdigest()}))
else:
    sys.stdout.buffer.write(files[int(path.removeprefix('assets/'))].read_bytes())
"""

URL = 'https://github.com/o/r/releases/download/v1.2.3/'
MAC, WINDOWS, LINUX, ARM = 'darwin-aarch64', 'windows-x86_64', 'linux-x86_64', 'linux-aarch64'
# What each build job uploads for finalize: signed files, then unsigned ones.
ARTIFACTS = {
    MAC: ('release-macos-arm64', ['Alexandria_aarch64.app.tar.gz'], ['Alexandria-1.2.3-macOS-Apple-Silicon.dmg']),
    WINDOWS: ('release-windows-x86_64', ['Alexandria-1.2.3-Windows-x64-Setup.exe'], []),
    LINUX: ('release-linux-x86_64', ['Alexandria-1.2.3-Linux-x86_64.AppImage', 'Alexandria-1.2.3-Linux-x86_64.deb'],
            []),
    ARM: ('release-linux-arm64', ['Alexandria-1.2.3-Linux-ARM64.AppImage', 'Alexandria-1.2.3-Linux-ARM64.deb'], []),
}
ALL = tuple(ARTIFACTS)
SUFFIXES = ('.slhdsa.sig', '.release.slhdsa.sig')
INFO = 'Alexandria.app/Contents/Info.plist'


def installer(platform):
    return ARTIFACTS[platform][1][0]


def mac_archive(path, version='1.2.3', members=None):
    """Write an updater archive whose app says it is `version`."""
    plist = plistlib.dumps({'CFBundleShortVersionString': version})
    with tarfile.open(path, 'w:gz') as files:
        for name, data in members or [('Alexandria.app/Contents/MacOS/app', b'app'), (INFO, plist)]:
            member = tarfile.TarInfo(name)
            member.size = len(data)
            files.addfile(member, io.BytesIO(data))


@unittest.skipUnless(shutil.which('node'), 'needs node')
class FinalizeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        jobs = workflow('desktop-shared.yml')['jobs']
        cls.steps = {step['name']: step for step in jobs['finalize']['steps']}
        cls.preflight = next(step for step in jobs['prepare']['steps']
                             if step.get('name') == 'Validate SLH-DSA updater signing key')

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.tmp = pathlib.Path(directory.name)
        self.release = self.tmp / 'release'
        self.release.mkdir()
        self.work = self.tmp / 'work'
        (self.work / 'alexandria/src-tauri').mkdir(parents=True)
        (self.work / 'alexandria/target/release').mkdir(parents=True)
        (self.work / 'ci-tools').symlink_to(ROOT)
        self.signer = self.work / 'alexandria/target/release/alexandria-update-sign'
        for path, text in ((self.signer, SIGNER),
                           (self.tmp / 'gh', GH)):
            path.write_text(text)
            path.chmod(0o755)
        self.env = dict(os.environ, PATH=f'{self.tmp}:{os.environ["PATH"]}', RELEASE_TAG='v1.2.3',
                        GITHUB_REPOSITORY='o/r', RELEASE_ID='7', RELEASE=str(self.release))
        # Every installer, signed with the pinned key.
        self.files = self.tmp / 'files'
        self.files.mkdir()
        names = [name for _, signed, unsigned in ARTIFACTS.values() for name in signed + unsigned]
        for name in names:
            (self.files / name).write_text(name)
        mac_archive(self.files / installer(MAC))
        self.sign(*[name for _, signed, _ in ARTIFACTS.values() for name in signed])

    def sign(self, *names):
        """Sign files with a new pinned key, the macOS archive as Tauri names it."""
        names = [f'{n}=Alexandria.app.tar.gz' if n == installer(MAC) else n for n in names]
        config = self.work / 'alexandria/src-tauri/tauri.conf.json'
        subprocess.run(['node', '-e', SIGN_JS, str(config), *[str(self.files / n) for n in names]], check=True)

    def build(self, *platforms):
        """The build jobs: put files on the release, then download this run's
        artifacts the way actions/download-artifact lays them out."""
        shutil.rmtree(self.work / 'installers', ignore_errors=True)
        settings = self.steps["Download this run's installers"]['with']
        for platform in platforms:
            artifact, signed, unsigned = ARTIFACTS[platform]
            self.assertTrue(pathlib.PurePath(artifact).match(settings['pattern']))
            flat = settings.get('merge-multiple') or len(platforms) == 1
            directory = self.work / settings['path'] / ('' if flat else artifact)
            directory.mkdir(parents=True, exist_ok=True)
            for name in [*signed, *unsigned, *(f'{n}.sig' for n in signed)]:
                shutil.copy(self.files / name, directory)
                shutil.copy(self.files / name, self.release)

    def run_step(self, name, platforms):
        """Run a step with its `${{ … && 'platform' || '' }}` parts filled in
        for a run that was asked to build `platforms`."""
        chosen = {'inputs.include_macos': MAC in platforms, 'inputs.include_windows': WINDOWS in platforms,
                  'inputs.include_linux': LINUX in platforms,
                  "needs.build-linux-arm64.result == 'success'": ARM in platforms}
        body = re.sub(r"\$\{\{ (.+?) && '([^']+)' \|\| '' \}\}",
                      lambda m: m[2] if chosen[m[1]] else '', self.steps[name]['run'])
        self.assertNotIn('${{', body)
        return subprocess.run(['bash', '-e', '-c', body], env=self.env, cwd=self.work, capture_output=True, text=True)

    def finalize(self, *platforms):
        """Verify, sign and publish as the job does. Returns the log and the manifest."""
        verified = self.run_step('Verify installers', platforms)
        self.assertEqual(verified.returncode, 0, verified.stderr)
        shutil.rmtree(self.work / 'signatures', ignore_errors=True)
        signed = self.run_step('Sign updater artifacts with SLH-DSA and build latest.json', platforms)
        self.assertEqual(signed.returncode, 0, signed.stderr)
        self.assertEqual({p.name for p in (self.work / 'signatures').iterdir()},
                         {installer(p) + suffix for p in platforms for suffix in SUFFIXES})
        for step in ('Upload SLH-DSA signatures', 'Upload latest.json'):
            uploaded = self.run_step(step, platforms)
            self.assertEqual(uploaded.returncode, 0, uploaded.stderr)
        for path in (*(self.work / 'signatures').iterdir(), self.work / 'latest.json'):
            self.assertEqual((self.release / path.name).read_bytes(), path.read_bytes())
        return verified.stdout, json.loads((self.work / 'latest.json').read_text())

    def assert_refused(self, message, *platforms):
        done = self.run_step('Verify installers', platforms)
        self.assertNotEqual(done.returncode, 0)
        self.assertIn(message, done.stderr)

    def entry(self, platform):
        return {'signature': (self.files / f'{installer(platform)}.sig').read_text(), 'url': URL + installer(platform)}

    def test_steps_run_in_order_and_keep_the_key_to_one_of_them(self):
        names = list(self.steps)
        order = [names.index(name) for name in (
            'Build SLH-DSA updater signer', "Download this run's installers", 'Verify installers',
            'Sign updater artifacts with SLH-DSA and build latest.json', 'Upload SLH-DSA signatures',
            'Upload latest.json', 'Publish release as latest')]
        self.assertEqual(order, sorted(order))
        download = self.steps["Download this run's installers"]
        self.assertEqual(set(download['with']), {'pattern', 'path', 'merge-multiple'})
        holders = [name for name, step in self.steps.items() if 'SLHDSA_SECRET_KEY' in json.dumps(step)]
        self.assertEqual(holders, ['Sign updater artifacts with SLH-DSA and build latest.json'])
        self.assertNotIn('GH_TOKEN', self.steps[holders[0]]['env'])

    def test_one_platform_and_all_platforms(self):
        for platforms in (*((p,) for p in ALL), (MAC, WINDOWS), ALL):
            with self.subTest(platforms=platforms):
                shutil.rmtree(self.release)
                self.release.mkdir()
                self.build(*platforms)
                _, manifest = self.finalize(*platforms)
                self.assertEqual(manifest, {'version': '1.2.3', 'notes': '',
                                            'platforms': {p: self.entry(p) for p in platforms}})

    def test_signing_stops_at_another_key_or_a_signature_that_does_not_verify(self):
        for fault, message, signed in (('check-key', 'not the pinned key', 0), ('sign', 'verify: SLH-DSA', 2),
                                       ('sign-release', 'verify-release: SLH-DSA', 2)):
            with self.subTest(fault=fault):
                shutil.rmtree(self.work / 'signatures', ignore_errors=True)
                self.build(MAC)
                self.assertEqual(self.run_step('Verify installers', [MAC]).returncode, 0)
                self.env['FAULT'] = fault
                done = self.run_step('Sign updater artifacts with SLH-DSA and build latest.json', [MAC])
                del self.env['FAULT']
                self.assertNotEqual(done.returncode, 0)
                self.assertIn(message, done.stderr)
                self.assertEqual(len(list((self.work / 'signatures').iterdir())), signed)
                self.assertFalse((self.work / 'latest.json').exists())

    def test_the_preflight_tries_the_key_and_both_signatures(self):
        temp = self.tmp / 'runner'
        temp.mkdir()
        for fault in ('', 'check-key', 'sign', 'sign-release'):
            with self.subTest(fault=fault):
                done = subprocess.run(['bash', '-e', '-c', self.preflight['run']], capture_output=True, text=True,
                                      cwd=self.work / self.preflight['working-directory'],
                                      env=dict(self.env, FAULT=fault, RUNNER_TEMP=str(temp),
                                               ALEXANDRIA_UPDATE_SLHDSA_SECRET_KEY='key'))
                self.assertEqual(done.returncode == 0, not fault, done.stderr)
                if not fault:
                    self.assertEqual(list(temp.iterdir()), [])
        self.assertIn('--version "${RELEASE_TAG#v}" --platform darwin-aarch64', self.preflight['run'])

    def test_rerunning_everything_gives_the_same_manifest(self):
        self.build(*ALL)
        _, first = self.finalize(*ALL)
        self.build(*ALL)
        self.assertEqual(self.finalize(*ALL)[1], first)

    def test_a_partial_run_keeps_the_platforms_it_did_not_build(self):
        self.build(*ALL)
        self.finalize(*ALL)
        self.build(MAC)
        log, manifest = self.finalize(MAC)
        self.assertEqual(manifest['platforms'], {p: self.entry(p) for p in ALL})
        for platform in (WINDOWS, LINUX, ARM):
            self.assertIn(f'keeping the earlier {platform} entry', log)

    def test_a_partial_run_drops_earlier_entries_it_cannot_verify(self):
        exe = installer(WINDOWS)

        def manifest(change):
            path = self.release / 'latest.json'
            value = json.loads(path.read_text())
            change(value)
            path.write_text(json.dumps(value))

        def set_entry(**fields):
            return lambda: manifest(lambda m: m['platforms'][WINDOWS].update(fields))

        cases = {
            'another version': (lambda: manifest(lambda m: m.update(version='1.2.2')), 'it is for version 1.2.2'),
            'another release': (set_entry(url=f'https://github.com/o/r/releases/download/v1.2.2/{exe}'),
                                'is not the windows-x86_64 installer of v1.2.3'),
            'another platform': (lambda: manifest(lambda m: m['platforms'].update({WINDOWS: m['platforms'][LINUX]})),
                                 'is not the windows-x86_64 installer of v1.2.3'),
            'no installer': ((self.release / exe).unlink, f'{exe} is not on the release'),
            'no SLH-DSA signature': ((self.release / f'{exe}.slhdsa.sig').unlink,
                                     f'{exe}.slhdsa.sig is not on the release'),
            'changed installer': (lambda: (self.release / exe).write_text('x'),
                                  'the signature does not match the file'),
            'changed SLH-DSA signature': (lambda: (self.release / f'{exe}.slhdsa.sig').write_text('x'),
                                          'SLH-DSA signature does not verify'),
            'no release signature': ((self.release / f'{exe}.release.slhdsa.sig').unlink,
                                     f'{exe}.release.slhdsa.sig is not on the release'),
            'release signature of another version': (
                lambda: self.sign_release(WINDOWS, version='1.2.2'), 'verify-release: SLH-DSA signature does not'),
            'release signature of another platform': (
                lambda: self.sign_release(WINDOWS, platform=LINUX), 'verify-release: SLH-DSA signature does not'),
            'the other kind of SLH-DSA signature': (
                lambda: shutil.copy(self.release / f'{exe}.slhdsa.sig', self.release / f'{exe}.release.slhdsa.sig'),
                'verify-release: SLH-DSA signature does not'),
            'changed minisign signature': (set_entry(signature='x'), 'the signature is not valid base64'),
            'whitespace around the signature': (set_entry(signature=self.entry(WINDOWS)['signature'] + '\n'),
                                                'the signature is not valid base64'),
            'not an entry': (lambda: manifest(lambda m: m['platforms'].update({WINDOWS: 'x'})),
                             'it is not a signature and a url'),
        }
        for name, (change, reason) in cases.items():
            with self.subTest(case=name):
                self.build(MAC, WINDOWS, LINUX)
                self.finalize(MAC, WINDOWS, LINUX)
                change()
                self.build(MAC)
                log, result = self.finalize(MAC)
                self.assertRegex(log, rf'dropping the earlier {WINDOWS} entry: .*{re.escape(reason)}')
                self.assertNotIn(WINDOWS, result['platforms'])
                self.assertEqual(result['platforms'][MAC], self.entry(MAC))
                self.assertEqual(LINUX in result['platforms'], name != 'another version')

    def test_a_partial_run_keeps_only_installers_of_this_version(self):
        """The earlier run published, and both keys signed, the files below."""
        plist = plistlib.dumps({'CFBundleShortVersionString': '1.2.3'})
        archives = {
            'holds version 1.2.2, not 1.2.3': {'version': '1.2.2'},
            'holds version 1.2.3-alpha, not 1.2.3': {'version': '1.2.3-alpha'},
            'has 0 Contents/Info.plist files': {'members': [(f'Alexandria.app/Contents/Resources/{INFO}', plist)]},
            'has 2 Contents/Info.plist files': {'members': [(INFO, plist), (f'./{INFO.lower()}', plist)]},
            'has no usable Info.plist': {'members': [(INFO, plist + b' ' * 65536)]},
            'has no readable version': {'members': [(INFO, b'not a plist')]},
        }
        for platform in (WINDOWS, LINUX, ARM):
            archives[f'it was signed as file:{installer(platform).replace("1.2.3", "1.2.2")}'] = platform
        for reason, change in archives.items():
            platform = MAC if isinstance(change, dict) else change
            name = installer(platform)
            with self.subTest(platform=platform, reason=reason):
                built = WINDOWS if platform != WINDOWS else LINUX
                shutil.rmtree(self.release)
                self.release.mkdir()
                self.sign_all(platform, change)
                self.publish(ALL)
                self.build(built)
                log, manifest = self.finalize(built)
                self.assertRegex(log, rf'dropping the earlier {platform} entry: .*{re.escape(reason)}')
                self.assertEqual(set(manifest['platforms']), set(ALL) - {platform})
                self.assertIn(name, {p.name for p in self.release.iterdir()})

    def sign_all(self, platform, change):
        """Sign every installer, `platform`'s as an installer of another version."""
        mac_archive(self.files / installer(MAC), **(change if isinstance(change, dict) else {}))
        self.sign(*[f'{name}={name.replace("1.2.3", "1.2.2")}' if p == platform != MAC else name
                    for p, (_, signed, _) in ARTIFACTS.items() for name in signed])

    def sign_release(self, built, **said):
        """Put a release signature on the release, which may say something else."""
        name, said = installer(built), {'version': '1.2.3', 'platform': built, **said}
        subprocess.run([self.signer, 'sign-release', self.files / name, '--version', said['version'], '--platform',
                        said['platform'], '--out', self.release / f'{name}.release.slhdsa.sig'], check=True)

    def publish(self, platforms):
        """Put installers, both signatures and latest.json on the release."""
        for platform in platforms:
            name = installer(platform)
            shutil.copy(self.files / name, self.release)
            subprocess.run([self.signer, 'sign', self.files / name, '--out', self.release / f'{name}.slhdsa.sig'],
                           check=True)
            self.sign_release(platform)
        (self.release / 'latest.json').write_text(json.dumps(
            {'version': '1.2.3', 'platforms': {p: self.entry(p) for p in platforms}}))

    def test_refuses_an_installer_of_another_version(self):
        for platform, change, message in ((MAC, {'version': '1.2.2'}, 'holds version 1.2.2, not 1.2.3'),
                                          (WINDOWS, None, 'it was signed as file:Alexandria-1.2.2-Windows')):
            with self.subTest(platform=platform):
                self.sign_all(platform, change)
                self.build(platform)
                self.assert_refused(message, platform)

    def test_a_prerelease_tag(self):
        self.env['RELEASE_TAG'] = 'v1.2.3-alpha.1'
        mac_archive(self.files / installer(MAC), '1.2.3-alpha.1')
        self.sign(installer(MAC))
        self.build(MAC)
        self.assertEqual(self.finalize(MAC)[1]['version'], '1.2.3-alpha.1')

    def test_runs_only_when_a_platform_was_asked_for(self):
        condition = ' '.join(workflow('desktop-shared.yml')['jobs']['finalize']['if'].split())
        self.assertIn('&& (inputs.include_macos == true || inputs.include_linux == true || '
                      'inputs.include_windows == true) &&', condition)

    def test_only_listed_platform_keys_are_kept(self):
        self.build(MAC, WINDOWS)
        self.finalize(MAC, WINDOWS)
        path = self.release / 'latest.json'
        value = json.loads(path.read_text())
        value['platforms']['windows-x86_64-nsis'] = value['platforms'][WINDOWS]
        path.write_text(json.dumps(value))
        self.build(MAC)
        log, manifest = self.finalize(MAC)
        self.assertEqual(set(manifest['platforms']), {MAC, WINDOWS})
        self.assertIn('dropping the earlier windows-x86_64-nsis entry', log)

    def test_an_unreadable_earlier_manifest_stops_the_run(self):
        self.build(MAC)
        for text, message in ((b'{', 'latest.json on v1.2.3 is not valid JSON'),
                              (b'{"version": "\xff"}', 'latest.json on v1.2.3 is not valid JSON'),
                              (b'[]', 'has no "platforms" object'),
                              (b'{"version": "1.2.3", "platforms": []}', 'has no "platforms" object')):
            with self.subTest(text=text):
                (self.release / 'latest.json').write_bytes(text)
                self.assert_refused(message, MAC)

    def test_refuses_a_platform_without_a_signed_installer(self):
        self.build(MAC)
        self.assert_refused('no signed installer for linux-x86_64, windows-x86_64', MAC, WINDOWS, LINUX)
        (self.work / 'installers' / f'{installer(MAC)}.sig').unlink()
        self.assert_refused('no signed installer for darwin-aarch64', MAC)

    def test_refuses_a_file_its_signature_does_not_match(self):
        mac_archive(self.files / installer(MAC), members=[(INFO, b'another app')])
        self.build(MAC)
        self.assert_refused('the signature does not match the file', MAC)

    def test_refuses_a_signature_by_another_key(self):
        self.sign(installer(WINDOWS))  # a new key pair, now the pinned one
        self.build(MAC)
        self.assert_refused(f'{installer(MAC)}: the signature does not match the file', MAC)

    def test_refuses_a_release_that_serves_other_bytes(self):
        self.build(MAC)
        (self.release / installer(MAC)).write_text('x')
        self.assert_refused('is not the file this run built', MAC)


OWN, OTHER, ISSUER = ('AA:' * 31 + 'AA', 'BB:' * 31 + 'BB', 'CC:' * 31 + 'CC')


class AndroidSigningTests(unittest.TestCase):
    def sign(self, *expected, apk_signers=(OWN,), aab_signers=(OWN,), chain=(), built=True):
        """Run sign-android.sh with stand-ins for the JDK and Android tools, which
        print every signer followed by its `chain`."""
        with tempfile.TemporaryDirectory() as tmp:
            tmp = pathlib.Path(tmp)
            apks, bundles = tmp / 'apk/universal/release', tmp / 'bundle/universalRelease'
            for directory in (apks, bundles):
                directory.mkdir(parents=True)
            if built:
                (apks / 'app-universal-release-unsigned.apk').write_text('apk')
            (bundles / 'app-universal-release.aab').write_text('aab')
            listed = '\n'.join(f'Certificate[{i}]:\n\t SHA256: {c}' for i, c in enumerate((OWN, *chain), 1))
            jar = '\n'.join(f'Signer #{n}:\n' + '\n'.join(
                f'Certificate #{i}:\n\t SHA256: {c}' for i, c in enumerate((signer, *chain), 1))
                for n, signer in enumerate(aab_signers, 1))
            apk = '\n'.join(f'Signer #{n} certificate SHA-256 digest: {signer.replace(":", "").lower()}'
                            for n, signer in enumerate(apk_signers, 1))
            for name, text in (
                    ('keytool', f"case $1 in -list) echo '{listed}' ;; *) echo '{jar}' ;; esac"),
                    ('jarsigner', '[ "$1" != -verify ] || echo "jar verified."'),
                    ('zipalign', '[ "$1" != -f ] || cp "$5" "$6"'),
                    ('apksigner', f"[ $1 != verify ] || echo '{apk}'")):
                (tmp / name).write_text(f'#!/usr/bin/env bash\n{text}\n')
                (tmp / name).chmod(0o755)
            env = dict(os.environ, PATH=f'{tmp}:{os.environ["PATH"]}', ANDROID_BUILD_TOOLS=str(tmp),
                       ANDROID_KEYSTORE_PASSWORD='p', ANDROID_KEY_ALIAS='a')
            done = subprocess.run(['bash', str(ROOT / 'scripts/ci/sign-android.sh'), str(tmp), 'store',
                                   *[e.replace(':', '').lower() for e in expected]],
                                  env=env, capture_output=True, text=True)
            return done, sorted(p.name for p in apks.iterdir())

    def test_signs_in_place_with_the_expected_certificate(self):
        for expected, chain in (((), ()), ((OWN,), ()), ((), (ISSUER,)), ((OWN,), (ISSUER, OTHER))):
            with self.subTest(expected=expected, chain=chain):
                done, apks = self.sign(*expected, chain=chain)
                self.assertEqual(done.returncode, 0, done.stderr)
                self.assertEqual(apks, ['app-universal-release.apk'])

    def test_refuses_another_certificate_or_a_missing_output(self):
        for name, message, done in (
                ('keystore', 'The keystore holds certificate', self.sign(OTHER)[0]),
                ('APK', 'Signed by bb', self.sign(OWN, apk_signers=(OTHER,))[0]),
                ('AAB', 'Signed by bb', self.sign(OWN, aab_signers=(OTHER,))[0]),
                ('AAB by our issuer', 'Signed by bb', self.sign(OWN, aab_signers=(OTHER,), chain=(OWN,))[0]),
                ('APK by two', 'Signed by aa', self.sign(OWN, apk_signers=(OWN, OTHER))[0]),
                ('AAB by two', 'Signed by aa', self.sign(OWN, aab_signers=(OWN, OTHER))[0]),
                ('AAB by nobody', 'Signed by nobody', self.sign(OWN, aab_signers=())[0]),
                ('no APK', 'did not produce', self.sign(OWN, built=False)[0])):
            with self.subTest(case=name):
                self.assertNotEqual(done.returncode, 0)
                self.assertIn(message, done.stderr)


if __name__ == '__main__':
    unittest.main()
