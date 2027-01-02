"""Verify the installers of one desktop release run, sign them and list them.

    updater_manifest.py verify --expect PLATFORM...
    updater_manifest.py sign

The finalize job in desktop-shared.yml runs `verify` with a GitHub token and
then `sign` with the SLH-DSA key. Both work in the current directory:

    installers/     every file this run's build jobs uploaded, in one directory
    earlier.json    written by verify: entries kept from an earlier run
    signatures/     written by sign: two detached signatures per installer, one
                    over its bytes and one that adds its version and platform
    latest.json     written by sign: the manifest the updater reads

Neither command changes the release.
"""

import argparse
import hashlib
import json
import os
import pathlib
import plistlib
import posixpath
import re
import subprocess
import tarfile
import tempfile

ROOT = pathlib.Path.cwd()
INSTALLERS = ROOT / 'installers'
EARLIER = ROOT / 'earlier.json'
CONFIG = ROOT / 'alexandria/src-tauri/tauri.conf.json'
SIGNER = ROOT / 'alexandria/target/release/alexandria-update-sign'
VERIFY_MINISIGN = pathlib.Path(__file__).resolve().parent / 'verify-minisign.mjs'

# The platform keys latest.json may hold, and the one file each installs.
# macOS installs the .app.tar.gz, never the DMG; Linux the AppImage.
PLATFORMS = {
    'darwin-aarch64': r'Alexandria_aarch64\.app\.tar\.gz',
    'windows-x86_64': r'Alexandria-{version}-Windows-x64-Setup\.exe',
    'linux-x86_64': r'Alexandria-{version}-Linux-x86_64\.AppImage',
    'linux-aarch64': r'Alexandria-{version}-Linux-ARM64\.AppImage',
}
SLHDSA_SUFFIX = '.slhdsa.sig'
RELEASE_SUFFIX = '.release.slhdsa.sig'
MAC_ARCHIVE = '.app.tar.gz'
# Ours is about 2 KB.
MAX_INFO_PLIST = 64 * 1024


class Refused(Exception):
    """A file whose signatures do not verify, or that is not of this release."""


def tag():
    return os.environ['RELEASE_TAG']


def version():
    return tag().removeprefix('v')


def asset_url(name):
    return f'https://github.com/{os.environ["GITHUB_REPOSITORY"]}/releases/download/{tag()}/{name}'


def platform_of(name):
    for platform, pattern in PLATFORMS.items():
        if re.fullmatch(pattern.replace('{version}', re.escape(version())), name):
            return platform
    return None


def check(*command):
    """Run a verifier; its refusal is an answer, not a crash."""
    done = subprocess.run([str(part) for part in command], capture_output=True, text=True)
    if done.returncode != 0:
        raise Refused(done.stderr.strip() or f'{command[0]} failed')


def bundle_version(archive):
    """CFBundleShortVersionString of the app in an updater archive, read in memory."""
    try:
        with tarfile.open(archive, 'r:gz') as files:
            found = [(parts, member) for member in files
                     if (parts := posixpath.normpath(member.name).split('/'))[1:] and
                     [part.lower() for part in parts[1:]] == ['contents', 'info.plist']]
            if len(found) != 1:
                raise Refused(f'{archive.name} has {len(found)} Contents/Info.plist files')
            ((top, *_), member), = found
            if not top.endswith('.app') or not member.isreg() or member.size > MAX_INFO_PLIST:
                raise Refused(f'{archive.name} has no usable Info.plist')
            return plistlib.loads(files.extractfile(member).read())['CFBundleShortVersionString']
    except Refused:
        raise
    except Exception as error:  # tarfile, zlib and plistlib share no base class
        raise Refused(f'{archive.name} has no readable version: {error}') from error


def verify_minisign(path):
    """Check FILE.sig, and that what was signed is this release's file.

    Linux and Windows installers are signed under their final name, which holds
    the version. Tauri signs the macOS archive under a name without one, so its
    app has to say it.
    """
    if path.name.endswith(MAC_ARCHIVE):
        check('node', VERIFY_MINISIGN, CONFIG, path)
        found = bundle_version(path)
        if found != version():
            raise Refused(f'{path.name} holds version {found}, not {version()}')
    else:
        check('node', VERIFY_MINISIGN, '--signed-name', CONFIG, path)


def signer_commands(verb, option, platform, path, directory):
    """The commands that `sign` or `verify` both detached signatures of an installer."""
    return ([SIGNER, verb, path, option, directory / (path.name + SLHDSA_SUFFIX)],
            [SIGNER, f'{verb}-release', path, '--version', version(), '--platform', platform,
             option, directory / (path.name + RELEASE_SUFFIX)])


def built_installers():
    """platform -> the installer this run built for it."""
    built = {}
    for signature in sorted(INSTALLERS.glob('*.sig')):
        path = signature.with_suffix('')
        platform = platform_of(path.name)
        if platform:
            built[platform] = path
    return built


def gh_api(path, *options):
    repo = os.environ['GITHUB_REPOSITORY']
    return subprocess.run(['gh', 'api', f'repos/{repo}/releases/{path}', *options],
                          check=True, stdout=subprocess.PIPE).stdout


def release_assets():
    """name -> the asset the release serves under it."""
    release = os.environ['RELEASE_ID']
    listing = gh_api(f'{release}/assets?per_page=100', '--paginate', '--jq', '.[] | {id, name, digest}')
    return {asset['name']: asset for asset in map(json.loads, listing.splitlines())}


def download(asset, path):
    path.write_bytes(gh_api(f'assets/{asset["id"]}', '-H', 'Accept: application/octet-stream'))


def read_manifest(data):
    """The version and platform entries of the bytes of a latest.json, or a clear failure."""
    try:
        manifest = json.loads(data)
    except ValueError as error:
        raise SystemExit(f'latest.json on {tag()} is not valid JSON: {error}') from error
    if not isinstance(manifest, dict) or not isinstance(manifest.get('platforms'), dict):
        raise SystemExit(f'latest.json on {tag()} has no "platforms" object')
    return manifest.get('version'), manifest['platforms']


def verify_earlier(platform, entry, assets, directory):
    """Check an entry as if this run had built it. Raises Refused."""
    if not isinstance(entry, dict) or not all(isinstance(entry.get(key), str) for key in ('signature', 'url')):
        raise Refused('it is not a signature and a url')
    name = entry['url'].rsplit('/', 1)[-1]
    if entry['url'] != asset_url(name) or platform_of(name) != platform:
        raise Refused(f'{entry["url"]} is not the {platform} installer of {tag()}')
    for needed in (name, name + SLHDSA_SUFFIX, name + RELEASE_SUFFIX):
        if needed not in assets:
            raise Refused(f'{needed} is not on the release')
        download(assets[needed], directory / needed)
    (directory / f'{name}.sig').write_text(entry['signature'])
    verify_minisign(directory / name)
    for command in signer_commands('verify', '--sig', platform, directory / name, directory):
        check(*command)
    return {'signature': entry['signature'], 'url': entry['url']}


def earlier_entries(assets, built):
    """Entries of a latest.json already on the release that stay valid.

    A run for some platforms leaves the others as an earlier run published
    them, provided their installers are still there and still verify.
    """
    if 'latest.json' not in assets or not set(PLATFORMS) - set(built):
        return {}
    with tempfile.TemporaryDirectory() as tmp:
        tmp = pathlib.Path(tmp)
        download(assets['latest.json'], tmp / 'latest.json')
        listed, entries = read_manifest((tmp / 'latest.json').read_bytes())
        kept = {}
        for platform, entry in sorted(entries.items()):
            if platform in built:
                continue
            try:
                if platform not in PLATFORMS:
                    raise Refused('it is not a platform this release lists')
                if listed != version():
                    raise Refused(f'it is for version {listed}')
                kept[platform] = verify_earlier(platform, entry, assets, tmp)
                print(f'keeping the earlier {platform} entry')
            except Refused as reason:
                print(f'dropping the earlier {platform} entry: {reason}')
    return kept


def verify(expected):
    assets = release_assets()
    for path in sorted(INSTALLERS.iterdir()):
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        if assets.get(path.name, {}).get('digest') != f'sha256:{digest}':
            raise SystemExit(f'{path.name} on {tag()} is not the file this run built')
        if path.suffix == '.sig':
            try:
                verify_minisign(path.with_suffix(''))
            except Refused as reason:
                raise SystemExit(str(reason)) from reason
    built = built_installers()
    missing = set(expected) - set(built)
    if missing or not built:
        raise SystemExit(f'this run has no signed installer for {", ".join(sorted(missing)) or "any platform"}')
    print(f'verified this run\'s installers: {", ".join(sorted(built))}')
    EARLIER.write_text(json.dumps(earlier_entries(assets, built)))


def sign():
    signatures = ROOT / 'signatures'
    signatures.mkdir(exist_ok=True)
    platforms = json.loads(EARLIER.read_text())
    subprocess.run([SIGNER, 'check-key'], check=True)
    for platform, path in built_installers().items():
        for command in (*signer_commands('sign', '--out', platform, path, signatures),
                        *signer_commands('verify', '--sig', platform, path, signatures)):
            subprocess.run(command, check=True)
        platforms[platform] = {'signature': path.with_name(f'{path.name}.sig').read_text(),
                               'url': asset_url(path.name)}
    manifest = json.dumps({'version': version(), 'notes': '', 'platforms': platforms}, indent=2)
    (ROOT / 'latest.json').write_text(manifest + '\n')
    print(manifest)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest='command', required=True)
    command = commands.add_parser('verify', help='check the installers against the release and their signatures')
    command.add_argument('--expect', nargs='+', required=True, choices=sorted(PLATFORMS),
                         help='the platforms this run was asked to build')
    commands.add_parser('sign', help='add SLH-DSA signatures and write latest.json')
    args = parser.parse_args(argv)
    if args.command == 'verify':
        verify(args.expect)
    else:
        sign()


if __name__ == '__main__':
    main()
