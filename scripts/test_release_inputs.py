"""Release builds take only inputs with an exact version or digest, and hold
signing keys only once nothing is left to download or build."""

import hashlib
import importlib.util
import json
import os
import pathlib
import re
import shutil
import subprocess
import tarfile
import tempfile
import tomllib
import unittest
import unittest.mock
import zipfile


ROOT = pathlib.Path(__file__).resolve().parents[1]
CI = ROOT / 'scripts/ci'
SHARED = ['desktop-shared.yml', 'mobile-shared.yml']

spec = importlib.util.spec_from_file_location('setup_libsodium', CI / 'setup_libsodium.py')
setup_libsodium = importlib.util.module_from_spec(spec)
spec.loader.exec_module(setup_libsodium)
release_inputs = setup_libsodium.release_inputs


def load_yaml(path):
    """Parse YAML with Ruby, which the CI image and macOS both ship."""
    text = subprocess.check_output(
        ['ruby', '-ryaml', '-rjson', '-e', 'puts JSON.dump(YAML.load_file(ARGV[0]))', str(path)], text=True)
    return json.loads(text)


def workflow(name):
    return load_yaml(ROOT / '.github/workflows' / name)


def release_workflows():
    """The release and cache-warming workflows, and every workflow they call."""
    found = {}
    names = ['release-desktop.yml', 'release-mobile.yml', 'release-cache-warm.yml',
             'validate-desktop.yml', 'validate-mobile.yml']
    for name in names:
        found[name] = workflow(name)
        for job in found[name]['jobs'].values():
            called = job.get('uses', '').removeprefix('./.github/workflows/')
            if called and called not in names:
                names.append(called)
    return found


# What a step must say, and the shape of an exact version, per action.
EXACT_INPUTS = {
    'actions/setup-node': ('node-version', r'\d+\.\d+\.\d+'),
    'actions/setup-java': ('java-version', r'\d+\.\d+\.\d+\+[\w.]+'),
    'actions/setup-python': ('python-version', r'\d+\.\d+\.\d+'),
    'dtolnay/rust-toolchain': ('toolchain', r'\d+\.\d+\.\d+'),
}
# What an action has to be told to check.
CHECKS = {'actions/setup-java': 'verify-signature'}
# sdkmanager checks every package against Google's list. platform-tools has
# no versioned name.
ANDROID_PACKAGES = {'platform-tools', 'build-tools;36.0.0', 'ndk;26.3.11579264'}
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
# Asks this repository's API whether the tag exists, and keeps nothing.
TAG_LOOKUP = re.compile(r'(if )?(! )?curl( --?[a-z-]+| -H "[^"]*")* '
                        r'"\$\{GITHUB_API_URL\}/repos/\$\{GITHUB_REPOSITORY\}/git/ref/tags/\$\{RELEASE_TAG\}" '
                        r'>/dev/null')
PROGRAMS_THAT_DOWNLOAD = re.compile(
    r'\b(curl|wget|Invoke-WebRequest|iwr|Invoke-RestMethod|irm|Start-BitsTransfer|gh release download|git clone|'
    r'cargo binstall|go install|gem install|choco|winget|rustup update|npx|pnpm|yarn|bunx?|pipx|uvx)\b'
    r'|\bnpm (install|i|add|update|exec|x)\b', re.I)
CODE_THAT_DOWNLOADS = re.compile(
    r'\burlopen\(|\burlretrieve\(|\bhttp\.client\b|\brequests\.\w+\(|(?<![\w.])fetch\(|\bhttps?\.get\(|'
    r'\bWebClient\b|\bDownloadFile\(')
# Files and steps that may open a URL, and what for.
MAY_DOWNLOAD = {
    'release_inputs.py': 'the pinned files, by digest',
    'app_sizes.py': 'bundletool by digest, and App Store Connect reports',
    'check_testflight.py': 'App Store Connect status',
    'publish_plugin_screens.py': 'reads back what it published',
}
APP_STORE_STEPS = {'Probe App Store Connect credentials', 'Ensure an App Store provisioning profile'}


def commands(text):
    """The single commands of a script: one per line and per `&&`, `|`, `;` or `$(`."""
    text = re.sub(r'^\s*(#|//).*$', '', text, flags=re.M)
    text = re.sub(r'[ \t]*[\\`]\n\s*', ' ', text)
    return [c.strip() for c in re.split(r'\n|&&|\|\|?|;|\$\(|`', text) if c.strip()]


def requirements_are_exact(path):
    packages = [p for p in re.split(r'\n(?=\S)', path.read_text()) if p.strip() and not p.startswith('#')]
    return bool(packages) and all(re.match(r'[\w-]+==[\w.]+ ', p) and re.search(r'--hash=sha256:[0-9a-f]{64}', p)
                                  for p in packages)


def script_findings(text, may_download=False):
    """Commands that bring in bytes the script does not fix."""
    found = []
    for command in commands(text):
        ok = not re.search(r'releases/latest|/(master|main|latest|continuous)/', command)
        if PROGRAMS_THAT_DOWNLOAD.search(command):
            ok = ok and bool(TAG_LOOKUP.fullmatch(command))
        if CODE_THAT_DOWNLOADS.search(command):
            ok = ok and may_download
        if re.search(r'\bpip3?\b.* install\b', command):
            files = re.findall(r'(?:-r|--requirement)[ =](?:ci-tools/|alexandria/)?(\S+)', command)
            ok = (ok and '--require-hashes' in command and '--only-binary :all:' in command and bool(files)
                  and not re.search(r' (--(extra-)?index-url|--find-links|-[if])\b', command)
                  and all((ROOT / f).is_file() and requirements_are_exact(ROOT / f) for f in files))
        if re.search(r'\bcargo install\b', command):
            ok = (ok and '--locked' in command and '--version' in command
                  and not re.search(r' --(git|branch|tag|rev|index|registry)\b', command))
        if re.search(r'\bcargo (build|run|test|rustc)\b', command):
            ok = ok and '--locked' in command
        if re.search(r'\b(brew|apt-get|apt|pacman)\b.* (install|upgrade|-S\w*)\b', command):
            manager = next((m for m in SYSTEM_PACKAGES if m in command), None)
            names = command.split(manager, 1)[1].strip('"').split() if manager else []
            ok = ok and bool(manager) and {n for n in names if not n.startswith('-')} <= SYSTEM_PACKAGES[manager]
        if not ok:
            found.append(command)
    return found


def step_findings(step):
    found = []
    uses = step.get('uses', '')
    if uses and not uses.startswith('./') and not re.search(r'@[0-9a-f]{40}$', uses):
        found.append(uses)
    settings = step.get('with', {})
    action = uses.split('@')[0]
    if action in EXACT_INPUTS:
        key, shape = EXACT_INPUTS[action]
        if not re.fullmatch(shape, str(settings.get(key, ''))):
            found.append(f'{key}: {settings.get(key)}')
    if action in CHECKS and settings.get(CHECKS[action]) is not True:
        found.append(f'{CHECKS[action]}: {settings.get(CHECKS[action])}')
    if action == 'android-actions/setup-android':
        found += sorted(set(settings.get('packages', 'the default packages').split()) - ANDROID_PACKAGES)
    run = step.get('run', '')
    hosts = set(re.findall(r'https?://([^/"\s]+)', run))
    app_store = step.get('name') in APP_STORE_STEPS and hosts == {'api.appstoreconnect.apple.com'}
    return found + script_findings(run, may_download=app_store)


def images(job):
    for holder in (job, *job.get('services', {}).values()):
        for key in ('container', 'image'):
            value = holder.get(key)
            if value:
                yield value if isinstance(value, str) else value['image']


SCRIPT = re.compile(r'\bscripts/[\w./-]+\.(?:sh|py|mjs|cjs|js|ps1)\b')


def release_scripts(workflows):
    """Every script of this repository that a release runs.

    All of scripts/ci, what the steps name, the hooks in Tauri's configs, the
    npm scripts they start, and whatever those scripts name in turn.
    """
    package = json.loads((ROOT / 'package.json').read_text())['scripts']
    texts = [step.get('run', '') + json.dumps(step.get('with', {}))
             for w in workflows.values() for job in w['jobs'].values() for step in job.get('steps', [])]
    for config in sorted((ROOT / 'src-tauri').glob('tauri*.conf.json')):
        texts += [str(hook) for key, hook in json.loads(config.read_text()).get('build', {}).items()
                  if key in ('beforeBuildCommand', 'beforeBundleCommand')]
    lifecycle = [f'{when}{name}' for name in ('install', 'prepare') for when in ('pre', '', 'post')]
    npm = {name for text in texts for name in re.findall(r'\bnpm run ([\w:-]+)', text)}
    hooks = [package[name] for name in sorted({*npm, *(f'pre{n}' for n in npm), *(f'post{n}' for n in npm),
                                               *lifecycle}) if name in package]
    texts += hooks
    paths = {str(p.relative_to(ROOT)) for p in CI.iterdir() if p.suffix in ('.sh', '.py', '.mjs', '.ps1')}
    queue = [p for text in texts for p in SCRIPT.findall(text)] + sorted(paths)
    paths = set()
    while queue:
        path = queue.pop()
        if path in paths or not (ROOT / path).is_file():
            continue
        paths.add(path)
        queue += SCRIPT.findall((ROOT / path).read_text())
    return hooks, sorted(paths)


BUILDS = re.compile(r'\bnpm (ci|install|run)\b|\bpip3? install\b|-m pip\b|\bcargo (build|run|install|test)\b|'
                    r'\b(brew|apt-get|pacman|curl|wget|Invoke-WebRequest|gradlew|xcodebuild|swift (build|package|run|test))\b|^make\b|'
                    r'\bgh release download\b|\bgit clone\b|'
                    r'\brelease_inputs\.py\b|\bsetup_libsodium\.py\b|\bbuild-[\w-]+\.sh\b|\bstage-macos-dylibs\b|'
                    r'\btauri( ios| android)? build\b')
BUILD_ACTIONS = ('tauri-apps/tauri-action', 'actions/setup-', 'dtolnay/rust-toolchain', 'android-actions/',
                 'ilammy/')
# Xcode compiles and signs the iOS archive in one command. The other step is
# the simulator build, for runs that skip every step with a secret. Before
# either, only the steps that talk to App Store Connect may have held one.
IOS_BUILDS = {'Build signed iOS artifacts', 'Build iOS artifacts'}


def signing_secrets(value):
    """Secrets named in a step, apart from the run's own token and the Firebase
    client settings, which ship inside the app."""
    names = re.findall(r'secrets\.(\w+)', json.dumps(value))
    return {n for n in names if n != 'GITHUB_TOKEN' and not n.startswith('FIREBASE_')}


def secret_findings(job):
    """Steps that install, download or build while or after the job holds a
    signing secret, which an earlier step may have left on disk."""
    found, holders = [], set()
    for step in job.get('steps', []):
        name = step.get('name')
        if name in IOS_BUILDS:
            held = bool(holders - APP_STORE_STEPS)
        if signing_secrets(step):
            holders.add(name)
        if name not in IOS_BUILDS:
            held = bool(holders)
        builds = (any(BUILDS.search(c) for c in commands(step.get('run', '')))
                  or step.get('uses', '').startswith(BUILD_ACTIONS))
        if held and builds:
            found.append(name or step.get('uses') or step['run'])
        if re.search(r'\$\{\{[^}]*secrets\.', step.get('run', '')):
            found.append(f'{step.get("name")}: a secret in the script text')
    return found


class PinnedInputTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.workflows = release_workflows()
        cls.shared = {name: cls.workflows[name]['jobs'] for name in SHARED}

    def steps(self, workflow_name, job):
        return self.shared[workflow_name][job]['steps']

    def test_workflows_fix_every_input(self):
        self.assertIn('plugin-screens.yml', self.workflows)
        for name, parsed in self.workflows.items():
            for job_name, job in parsed['jobs'].items():
                with self.subTest(workflow=name, job=job_name):
                    self.assertEqual([f for step in job.get('steps', []) for f in step_findings(step)], [])
                    for image in images(job):
                        self.assertRegex(image, r'@sha256:[0-9a-f]{64}$')

    def test_scripts_and_hooks_fix_every_input(self):
        hooks, paths = release_scripts(self.workflows)
        for path in ('scripts/build-cli-sidecar.sh', 'scripts/stage-macos-dylibs.sh', 'scripts/check_testflight.py',
                     'scripts/prepare-tauri-config.mjs', 'scripts/ci/smoke-windows-startup.ps1'):
            self.assertIn(path, paths)
        self.assertEqual([f for hook in hooks for f in script_findings(hook)], [])
        for path in paths:
            with self.subTest(script=path):
                allowed = pathlib.Path(path).name in MAY_DOWNLOAD
                self.assertEqual(script_findings((ROOT / path).read_text(), may_download=allowed), [])

    def test_unpinned_commands_are_reported(self):
        lookup = ('if ! curl --fail --silent -H "Accept: a" '
                  '"${GITHUB_API_URL}/repos/${GITHUB_REPOSITORY}/git/ref/tags/${RELEASE_TAG}" >/dev/null')
        good_pip = ('python3 -m pip install --only-binary :all: --require-hashes '
                    '-r ci-tools/scripts/ci/store-requirements.txt')
        for command in (
                'npx tauri build', 'npx -y @tauri-apps/cli@2.11.4 signer sign x',
                'npm install --no-save @tauri-apps/cli@2.11.4', 'python3 -m pip install --quiet pyjwt',
                'pip install -r requirements.txt', 'python3 -m pip install --require-hashes -r r.txt',
                good_pip.replace('scripts/ci/store-requirements.txt', 'scripts/ci/store-requirements.in'),
                good_pip.replace('scripts/ci/store-requirements.txt', 'other.txt'),
                'cargo install wasm-bindgen-cli', 'cargo install wasm-bindgen-cli --version 1.2.3',
                'cargo install a --git https://example.org/a --version 1.2.3 --locked',
                'cargo install a --version 1.2.3 --locked --branch b', 'cargo install a --version 1.2.3 --locked --tag=t',
                f'{good_pip} --index-url https://example.org', f'{good_pip} --extra-index-url=https://example.org',
                'cargo build --locked;cargo build', 'cargo install a --version 1.2.3 --locked;cargo install b',
                f'{good_pip} --no-cache-dir;pip install b',
                'cargo build --release', 'git clone https://github.com/a/b', 'rustup update',
                'curl -fsSLO https://example.org/tool.zip', 'true && wget https://example.org/tool.zip',
                'Invoke-WebRequest -Uri $url -OutFile tool.zip', 'gh release download \\\n  v1 --repo a/b',
                f'{lookup}; then curl https://example.org/x | sh; fi', f'{lookup} && curl https://example.org/x',
                'version=$(curl https://example.org/version)',
                'python3 -c "import urllib.request; urllib.request.urlretrieve(url, file)"',
                "python3 - <<'PY'\nimport urllib.request\nurllib.request.urlopen(url)\nPY",
                "node -e 'fetch(url)'", 'url=https://github.com/a/b/releases/latest/download/tool',
                'url=https://raw.githubusercontent.com/a/b/master/tool.sh',
                'brew install cmake openssl', 'sudo apt-get install -y ffmpeg', 'brew upgrade'):
            with self.subTest(command=command):
                self.assertNotEqual(script_findings(command), [])
        for command in ('npm ci', '# npx is not used here', f'{lookup}; then exit 1; fi', good_pip,
                        good_pip.replace(' --require', ' \\\n  --require'),
                        'cargo install a --version 1.2.3 --locked', 'brew install cmake'):
            with self.subTest(command=command):
                self.assertEqual(script_findings(command), [])

    def test_unpinned_steps_are_reported(self):
        sha = 'a' * 40
        with tempfile.TemporaryDirectory() as tmp:
            path = pathlib.Path(tmp, 'steps.yml')

            def findings(text):
                path.write_text(text)
                return step_findings(load_yaml(path)[0])

            for text in ('- uses: actions/checkout@v5', f'- uses: actions/checkout@{sha[:12]} # v5',
                         f"- uses: actions/setup-node@{sha}\n  with:\n    node-version: '24' # lts",
                         f'- uses: dtolnay/rust-toolchain@{sha} # stable\n  with:\n    toolchain: stable # msrv',
                         f'- uses: dtolnay/rust-toolchain@{sha}',
                         f"- uses: actions/setup-java@{sha}\n  with: {{java-version: '21', verify-signature: true}} # temurin",
                         f"- uses: actions/setup-java@{sha}\n  with: {{java-version: 21.0.13+1.0.LTS}}",
                         f"- uses: actions/setup-java@{sha}\n  with: {{java-version: 21.0.13+1.0.LTS, "
                         "verify-signature: false}",
                         f'- uses: android-actions/setup-android@{sha}',
                         f"- uses: android-actions/setup-android@{sha}\n  with:\n    packages: 'ndk;27.0.1'",
                         '- run: npx tauri build # the CLI',
                         "- name: Probe App Store Connect credentials\n  run: python3 -c "
                         "'urlopen(\"https://example.org/x\")'"):
                with self.subTest(step=text):
                    self.assertNotEqual(findings(text), [])
            for text in (f'- uses: actions/checkout@{sha} # v5',
                         f"- uses: actions/setup-java@{sha}\n  with: {{java-version: 21.0.13+1.0.LTS, "
                         "verify-signature: true}", '- uses: ./.github/workflows/a.yml',
                         f"- uses: actions/setup-node@{sha}\n  with:\n    node-version: '24.22.1' # lts"):
                with self.subTest(step=text):
                    self.assertEqual(findings(text), [])

    def test_nothing_is_installed_or_built_once_a_job_holds_a_signing_secret(self):
        for name, parsed in self.workflows.items():
            for job_name, job in parsed['jobs'].items():
                if 'steps' not in job:
                    continue
                with self.subTest(workflow=name, job=job_name):
                    settings = json.dumps({key: value for key, value in job.items() if key != 'steps'})
                    # A job's own settings say whether a secret is set, never its value.
                    self.assertNotRegex(settings, r"secrets\.\w+\b(?! != '')")
                    self.assertEqual(secret_findings(job), [])

    def test_secrets_near_a_build_are_reported(self):
        key = {'name': 'Write key', 'env': {'KEY': '${{ secrets.SIGNING_KEY }}'}, 'run': 'echo "$KEY" > key'}
        build = {'name': 'Build', 'run': './node_modules/.bin/tauri android build'}
        token = {'name': 'Publish', 'env': {'GH_TOKEN': '${{ secrets.GITHUB_TOKEN }}'}, 'run': 'gh release view'}
        self.assertEqual(secret_findings({'steps': [token, build, key]}), [])
        self.assertEqual(secret_findings({'steps': [key, build]}), ['Build'])
        self.assertEqual(secret_findings({'steps': [key, {'name': 'B', 'uses': 'tauri-apps/tauri-action@x'}]}), ['B'])
        self.assertEqual(secret_findings({'steps': [dict(build, env=key['env'])]}), ['Build'])
        for command in ('npm run build', 'xcodebuild archive', 'swift build', 'wget https://example.org',
                        'git clone https://example.org', 'Invoke-WebRequest https://example.org'):
            self.assertEqual(secret_findings({'steps': [key, dict(build, run=command)]}), ['Build'])
        connect = dict(key, name='Ensure an App Store provisioning profile')
        ios = dict(build, name='Build signed iOS artifacts', env=key['env'])
        self.assertEqual(secret_findings({'steps': [connect, ios, key]}), [])
        self.assertEqual(secret_findings({'steps': [connect, key, ios]}), ['Build signed iOS artifacts'])
        self.assertNotEqual(secret_findings({'steps': [{'name': 'Echo', 'run': 'echo ${{ secrets.KEY }} > f'}]}), [])

    def test_mac_signing_steps_use_the_system_shell_and_no_hook(self):
        steps = self.steps('desktop-shared.yml', 'build-macos')
        signing = [step for step in steps if signing_secrets(step)]
        self.assertEqual([step['name'] for step in signing],
                         ['Import Apple Certificate', 'Write Apple API Key', 'Bundle and sign macOS release'])
        for step in signing:
            self.assertEqual(step['shell'], '/bin/bash -e {0}')
            if step['name'] != 'Write Apple API Key':  # only a shell builtin
                self.assertRegex(step['run'], r'\Aexport PATH="(.*:)?/usr/bin:/bin:/usr/sbin:/sbin"\n')
        bundle = signing[-1]['run']
        self.assertIn(""""beforeBundleCommand":""}""", bundle)
        self.assertNotIn('homebrew', bundle)
        self.assertIn('/usr/bin:/bin:/usr/sbin:/sbin"', bundle)
        compiled = next(s['run'] for s in steps if s.get('name') == 'Compile signed macOS release')
        hook = json.loads((ROOT / 'src-tauri/tauri.desktop.macos.conf.json').read_text())['build']['beforeBundleCommand']
        self.assertIn(f'{hook} aarch64-apple-darwin', compiled)

    def run_mac_step(self, step, tmp, fails):
        """Run a step with a shell function in place of the keychain tool."""
        self.assertNotRegex(step['run'], r'/security\b|\b(command|env|exec) ')
        log = tmp / 'security.log'
        stand_in = f'security() {{ echo "$*" >> "{log}"; [[ "$1" != {fails} ]]; }}\n'
        done = subprocess.run(['/bin/bash', *step['shell'].split()[1:-1], '-c', stand_in + step['run']],
                              cwd=tmp / step.get('working-directory', '.'), capture_output=True, text=True,
                              env={'RUNNER_TEMP': str(tmp), 'APPLE_CERTIFICATE': 'a2V5', 'PATH': '/usr/bin:/bin'})
        return done.returncode, log.read_text()

    def test_mac_signing_files_are_removed_once_the_app_is_signed(self):
        steps = self.steps('desktop-shared.yml', 'build-macos')
        names = [step.get('name') for step in steps]
        signed = names.index('Bundle and sign macOS release')
        self.assertEqual(names[signed + 1], 'Remove macOS signing files')
        remove, imported = steps[signed + 1], steps[names.index('Import Apple Certificate')]
        self.assertEqual(remove['if'], f'always() && {steps[signed]["if"]}')
        self.assertIs(remove['continue-on-error'], True)
        for step in steps[signed + 2:]:
            self.assertNotRegex(step.get('run', ''), r'\b(security|codesign|notarytool|stapler)\b|AuthKey')
        for fails in ('nothing', 'import', 'delete-keychain'):
            with self.subTest(fails=fails), tempfile.TemporaryDirectory() as tmp:
                tmp = pathlib.Path(tmp)
                (tmp / 'alexandria').mkdir()
                code, log = self.run_mac_step(imported, tmp, fails)
                self.assertEqual(code != 0, fails == 'import')
                self.assertIn('import certificate.p12', log)
                self.assertEqual(list((tmp / 'alexandria').iterdir()), [])
                for left in ('AuthKey.p8', 'alexandria/certificate.p12'):
                    (tmp / left).write_text('key')
                code, log = self.run_mac_step(remove, tmp, fails)
                self.assertEqual(code, 0)
                self.assertIn('delete-keychain build.keychain', log)
                self.assertEqual(sorted(p.name for p in tmp.rglob('*')), ['alexandria', 'security.log'])

    def test_signing_tools_come_from_the_lockfile(self):
        for name, by_name in self.shared.items():
            for job in by_name.values():
                for step in job.get('steps', []):
                    for command in commands(step.get('run', '')):
                        if re.search(r'\btauri (build|bundle|signer|ios build|android build)\b', command):
                            with self.subTest(workflow=name, command=command):
                                self.assertIn('./node_modules/.bin/tauri ', command)

    def test_a_rerun_replaces_the_artifacts_of_an_earlier_attempt(self):
        for name, by_name in self.shared.items():
            for job in by_name.values():
                for step in job.get('steps', []):
                    if step.get('uses', '').startswith('actions/upload-artifact@'):
                        with self.subTest(workflow=name, step=step['name'], artifact=step['with']['name']):
                            self.assertIs(step['with'].get('overwrite'), True)

    def test_android_is_signed_after_the_build_by_the_published_certificate(self):
        steps = self.steps('mobile-shared.yml', 'build-android')
        names = [step.get('name') for step in steps]
        last_gradle = max(i for i, step in enumerate(steps) if re.search(r'gradlew|android build', step.get('run', '')))
        for name in ('Sign Android validation outputs', 'Sign Android release outputs'):
            self.assertLess(last_gradle, names.index(name))
            for upload in ('Upload Android validation artifacts', 'Upload Android release artifacts',
                           'Upload to Google Play (internal testing)'):
                self.assertLess(names.index(name), names.index(upload))
        self.assertNotIn('keystore.properties', json.dumps(steps))
        links = json.loads((ROOT / 'docs/deeplink/well-known/assetlinks.json').read_text())
        published = {f.replace(':', '').lower() for link in links for f in link['target']['sha256_cert_fingerprints']}
        release = steps[names.index('Sign Android release outputs')]
        self.assertIn(release['env']['CERT_SHA256'], published)
        self.assertIn('"$CERT_SHA256"', release['run'])

    def test_pinned_files_have_fixed_urls_and_digests(self):
        for name, files in release_inputs.INPUTS.items():
            for file, (url, digest) in files.items():
                with self.subTest(input=name, file=file):
                    self.assertRegex(digest, r'^[0-9a-f]{64}$')
                    self.assertTrue(url.startswith('https://github.com/')
                                    or re.match(r'https://raw\.githubusercontent\.com/[^/]+/[^/]+/[0-9a-f]{40}/', url))
                    self.assertNotRegex(url, r'/(latest|continuous|master|main|nightly)/')

    def test_pinned_files_match_the_versions_that_use_them(self):
        lock = json.loads((ROOT / 'package-lock.json').read_text())['packages']
        self.assertEqual(release_inputs.APPIMAGE_TAURI_CLI, lock['node_modules/@tauri-apps/cli']['version'],
                         'check the AppImage tools in scripts/ci/release_inputs.py against this Tauri CLI')
        crates = {c['name']: c['version']
                  for c in tomllib.loads((ROOT / 'Cargo.lock').read_text())['package']}
        self.assertEqual(release_inputs.LIBSODIUM_CRATE, crates['libsodium-sys-stable'],
                         'check SODIUM_LIB_DIR and the libsodium version in scripts/ci against this crate')
        major = crates['ffmpeg-sys-next'].split('.')[0]
        self.assertTrue(release_inputs.FFMPEG_VERSION.startswith(f'n{major}.'))

    def test_sources_fetched_by_build_tools_are_exact(self):
        self.assertTrue(requirements_are_exact(CI / 'store-requirements.txt'))
        build = (ROOT / 'patches/ffmpeg-sys-next/build.rs').read_text()
        self.assertRegex(build, r'const FFMPEG_COMMIT: &str = "[0-9a-f]{40}";')
        self.assertNotIn('"clone"', build)
        gradle = (ROOT / 'src-tauri/gen/android/gradle/wrapper/gradle-wrapper.properties').read_text()
        self.assertRegex(gradle, r'(?m)^distributionUrl=\S+/gradle-[\d.]+-bin\.zip$')
        self.assertRegex(gradle, r'(?m)^distributionSha256Sum=[0-9a-f]{64}$')
        swift = (ROOT / 'crates/tauri-plugin-mobile-push/ios/Package.swift').read_text()
        self.assertEqual(len(re.findall(r'\burl: ', swift)), len(re.findall(r'\.exact\("[\d.]+"\)', swift)))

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


class LibsodiumTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.tmp = pathlib.Path(directory.name).resolve()
        self.prefix = self.tmp / f'out/libsodium-{release_inputs.LIBSODIUM_VERSION}'

    def setup(self, name, archive, *options):
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        env = self.tmp / 'env'
        with unittest.mock.patch.dict(release_inputs.INPUTS, {name: {archive.name: (archive.as_uri(), digest)}}), \
                unittest.mock.patch.dict(os.environ, GITHUB_ENV=str(env)):
            setup_libsodium.main(['--dest', str(self.tmp / 'out'), *options])
        self.assertEqual(env.read_text(), f'SODIUM_LIB_DIR={self.prefix / "lib"}\n')

    def test_windows_takes_the_static_release_library(self):
        archive = self.tmp / 'msvc.zip'
        with zipfile.ZipFile(archive, 'w') as files:
            files.writestr('libsodium/x64/Release/v143/static/libsodium.lib', 'static')
            files.writestr('libsodium/x64/Debug/v143/static/libsodium.lib', 'debug')
        self.setup('libsodium-windows', archive, '--windows')
        self.assertEqual((self.prefix / 'lib/libsodium.lib').read_text(), 'static')

    @unittest.skipUnless(shutil.which('make'), 'needs make')
    def test_unix_compiles_the_source_as_a_static_library(self):
        source = self.tmp / 'src'
        source.mkdir()
        (source / 'configure').write_text(
            '#!/bin/sh\nfor a in "$@"; do case "$a" in --libdir=*) d="${a#*=}" ;; esac; done\n'
            'printf "all:\\n\\ttouch built\\ninstall:\\n\\tmkdir -p %s\\n\\techo \'%s %s\' > %s/libsodium.a\\n"'
            ' "$d" "$CFLAGS" "$*" "$d" > Makefile\n')
        (source / 'configure').chmod(0o755)
        archive = self.tmp / 'source.tar.gz'
        with tarfile.open(archive, 'w:gz') as files:
            files.add(source, f'libsodium-{release_inputs.LIBSODIUM_VERSION}')
        self.setup('libsodium-source', archive)
        built = (self.prefix / 'lib/libsodium.a').read_text()
        self.assertIn('-fPIC', built)
        self.assertIn('--enable-shared=no', built)

    def test_every_app_build_links_it(self):
        jobs = workflow('desktop-shared.yml')['jobs']
        for name in ('build-macos', 'build-linux-x64', 'build-linux-arm64', 'build-windows'):
            with self.subTest(job=name):
                steps = jobs[name]['steps']
                prepared = [s.get('name') for s in steps].index('Prepare pinned libsodium')
                self.assertRegex(steps[prepared]['run'], r'setup_libsodium\.py --dest "\$RUNNER_TEMP"$')
                builds = [i for i, s in enumerate(steps)
                          if s.get('uses', '').startswith('tauri-apps/tauri-action@')
                          or re.search(r'build-cli-sidecar|\btauri build', s.get('run', ''))]
                self.assertLess(prepared, min(builds))
                self.assertNotIn('SODIUM_DIST_DIR', json.dumps(steps))


if __name__ == '__main__':
    unittest.main()
