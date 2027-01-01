"""Download the files release builds take from other projects, by exact bytes.

    release_inputs.py list
    release_inputs.py fetch INPUT --dest DIR

Each file below has a fixed URL and the SHA-256 its bytes must have.
`fetch` writes a file into DIR only when the download has that digest, and
exits non-zero otherwise. It never runs or extracts anything.

To update an input:
  1. Change its version and URLs here. Use a release the project keeps: a dated
     tag or a commit, never `latest`, `continuous` or a branch.
  2. Download each file, run `shasum -a 256` on it and compare the result with
     the checksum or signature the project publishes, where it has one.
  3. Put the digest here, run `release_inputs.py fetch` and then the Validate
     (Desktop) workflow before tagging a release.

Python packages are pinned the same way in store-requirements.txt, and the
FFmpeg source that Linux and Android compile in patches/ffmpeg-sys-next/build.rs.
"""

import argparse
import hashlib
import os
import pathlib
import sys
import time
import urllib.error
import urllib.request

# The Tauri CLI release whose bundler the AppImage files below were matched to.
# The bundler downloads any tool it does not find under these names, so check
# its prepare_tools() when package-lock.json moves to another version:
# crates/tauri-bundler/src/bundle/linux/appimage/linuxdeploy.rs
APPIMAGE_TAURI_CLI = '2.11.4'

# Windows links and ships these DLLs. Keep the major version in step with
# patches/ffmpeg-next. The project keeps each month's last build for two years
# and deletes other dated builds after two weeks, so pin a month-end build. Its
# checksums.sha256 lists the digest.
FFMPEG_VERSION = 'n9.1-70-g8012bd6348'
FFMPEG_BUILD = 'autobuild-2026-12-31-12-43'
FFMPEG_SHA256 = '0f20e09e8488cb414206742534610d12b863a365a85ed654026f1056a3912ca9'

# libsodium-sys-stable links this prebuilt library on Windows, and checks the
# .minisig against the libsodium author's key. It looks for its own file names
# (see extract_libsodium_precompiled_msvc in its build.rs), so the release files
# are saved under those. Check them when Cargo.lock moves that crate.
LIBSODIUM_VERSION = '1.0.23'
LIBSODIUM_CRATE = '1.24.0'
LIBSODIUM_CRATE_FILE = 'libsodium-1.0.22-stable-msvc.zip'

_ffmpeg = f'ffmpeg-{FFMPEG_VERSION}-win64-gpl-shared-{FFMPEG_VERSION[1:].split("-")[0]}'
_libsodium = (f'https://github.com/jedisct1/libsodium/releases/download/{LIBSODIUM_VERSION}-RELEASE/'
              f'libsodium-{LIBSODIUM_VERSION}-msvc.zip')
_tauri_tools = 'https://github.com/tauri-apps/binary-releases/releases/download'
_appimage_plugin = ('https://github.com/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/'
                    '1-alpha-20250213-1')
_appimage_runtime = 'https://github.com/AppImage/type2-runtime/releases/download/20251108'
_linuxdeploy_scripts = {
    'linuxdeploy-plugin-gtk.sh': (
        'https://raw.githubusercontent.com/tauri-apps/linuxdeploy-plugin-gtk/'
        'dda522bce37387f1b853d9095713bfaa924c8423/linuxdeploy-plugin-gtk.sh',
        '7804c9eef13e59bf2783aad9882ef9db8f3f3f9e8d631874b1d348d550a3693f'),
    'linuxdeploy-plugin-gstreamer.sh': (
        'https://raw.githubusercontent.com/tauri-apps/linuxdeploy-plugin-gstreamer/'
        '2a2e67491c32995a3f279ad0ecbe77abd512b42a/linuxdeploy-plugin-gstreamer.sh',
        'c107b49d84edbffc6ab226ed1007e0626a4f7aa2c3a36b7782bef62351d49e94'),
}

# input -> {saved file name: (URL, SHA-256)}
INPUTS = {
    'ffmpeg-windows-x64': {
        'ffmpeg.zip': (
            f'https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/{FFMPEG_BUILD}/{_ffmpeg}.zip',
            FFMPEG_SHA256),
    },
    'libsodium-windows': {
        LIBSODIUM_CRATE_FILE: (
            _libsodium, '99500269599821142ec2391ee5b455c3b2a376b22a8230a5ba7e0da5443e5669'),
        f'{LIBSODIUM_CRATE_FILE}.minisig': (
            f'{_libsodium}.minisig', '525fdf1b612c0e5738c97bd7de189058f5210079d0c516488b23401c47c00730'),
    },
    # The tools Tauri packs AppImages with, under the names its bundler looks
    # for, and the runtime that starts the finished AppImage.
    'appimage-tools-x86_64': {
        'AppRun-x86_64': (
            f'{_tauri_tools}/apprun-old/AppRun-x86_64',
            'f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f'),
        'linuxdeploy-x86_64.AppImage': (
            f'{_tauri_tools}/linuxdeploy/linuxdeploy-x86_64.AppImage',
            'e762bea85c8eb0d4b3508d46e5c1f037f717d0f9303ae3b4aafc8b04991fa1ef'),
        'linuxdeploy-plugin-appimage.AppImage': (
            f'{_appimage_plugin}/linuxdeploy-plugin-appimage-x86_64.AppImage',
            '992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3'),
        'appimage-runtime': (
            f'{_appimage_runtime}/runtime-x86_64',
            '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d'),
        **_linuxdeploy_scripts,
    },
    'appimage-tools-aarch64': {
        'AppRun-aarch64': (
            f'{_tauri_tools}/apprun-old/AppRun-aarch64',
            '072f17c0895a85c490282fe5395c5007e5fc75da727e553b3b8fb680feb11578'),
        'linuxdeploy-aarch64.AppImage': (
            f'{_tauri_tools}/linuxdeploy/linuxdeploy-aarch64.AppImage',
            'b12b5cc57bd0921e1f98d73f58aa364503bc1a27f54b7a69fd2870bce7fa2f55'),
        'linuxdeploy-plugin-appimage.AppImage': (
            f'{_appimage_plugin}/linuxdeploy-plugin-appimage-aarch64.AppImage',
            '83c292149274965a865dcd44c135cfca8ba28c6b7de3eb628d4b8b5f248af17c'),
        'appimage-runtime': (
            f'{_appimage_runtime}/runtime-aarch64',
            '00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444'),
        **_linuxdeploy_scripts,
    },
}

ATTEMPTS = 4


def download(url, target):
    """Write `url` to `target` and return the SHA-256 of what was written."""
    digest = hashlib.sha256()
    request = urllib.request.Request(url, headers={'User-Agent': 'release-inputs'})
    with urllib.request.urlopen(request, timeout=60) as response, target.open('wb') as out:
        while chunk := response.read(1 << 20):
            digest.update(chunk)
            out.write(chunk)
    return digest.hexdigest()


def fetch(files, dest):
    dest.mkdir(parents=True, exist_ok=True)
    for name, (url, expected) in files.items():
        partial = dest / f'{name}.part'
        try:
            for attempt in range(1, ATTEMPTS + 1):
                try:
                    actual = download(url, partial)
                    break
                except (OSError, urllib.error.URLError) as error:
                    if attempt == ATTEMPTS:
                        raise SystemExit(f'could not download {url}: {error}') from error
                    print(f'retrying {url}: {error}', file=sys.stderr)
                    time.sleep(5 * attempt)
            if actual != expected:
                raise SystemExit(f'{url} does not match its pinned SHA-256\n'
                                 f'  expected {expected}\n  received {actual}')
            partial.chmod(0o755)
            os.replace(partial, dest / name)
        finally:
            partial.unlink(missing_ok=True)
        print(f'{name}: sha256 {expected}')


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest='command', required=True)
    commands.add_parser('list', help='print every pinned file')
    command = commands.add_parser('fetch', help='download one input and check its digests')
    command.add_argument('input', choices=sorted(INPUTS))
    command.add_argument('--dest', type=pathlib.Path, required=True)
    args = parser.parse_args(argv)
    if args.command == 'list':
        for name, files in INPUTS.items():
            for file, (url, digest) in files.items():
                print(f'{name}\t{file}\t{digest}\t{url}')
        return
    fetch(INPUTS[args.input], args.dest)


if __name__ == '__main__':
    main()
