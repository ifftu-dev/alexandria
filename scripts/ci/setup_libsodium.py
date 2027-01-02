"""Give the release builds a static libsodium made from pinned bytes.

    setup_libsodium.py --dest DIR

macOS and Linux compile the pinned source release. Windows takes the static
x64 library from the pinned MSVC release. Both go to DIR/libsodium-VERSION,
and SODIUM_LIB_DIR in GITHUB_ENV points the cargo builds that follow, for the
app and for the CLI sidecar, at the library. The version is part of the path,
so cargo links again when release_inputs.py moves to another release.
"""

import argparse
import os
import pathlib
import subprocess
import sys
import tarfile
import tempfile
import zipfile

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import release_inputs

WINDOWS_LIBRARY = 'libsodium/x64/Release/v143/static/libsodium.lib'


def extract_windows(archive, prefix):
    library = prefix / 'lib/libsodium.lib'
    library.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(archive) as files:
        library.write_bytes(files.read(WINDOWS_LIBRARY))
    return library


def compile_source(archive, prefix):
    """Build as libsodium-sys-stable does: static, position independent."""
    with tempfile.TemporaryDirectory() as tmp:
        with tarfile.open(archive) as files:
            # Older Pythons have no extraction filters.
            files.extractall(tmp, **({'filter': 'data'} if hasattr(tarfile, 'data_filter') else {}))
        source = pathlib.Path(tmp, f'libsodium-{release_inputs.LIBSODIUM_VERSION}')
        env = dict(os.environ, CFLAGS='-O3 -fPIC -ffunction-sections -fdata-sections')
        if sys.platform == 'darwin':
            # The oldest macOS that Rust's Apple silicon target supports.
            env.setdefault('MACOSX_DEPLOYMENT_TARGET', '11.0')
        for command in (['./configure', f'--prefix={prefix}', f'--libdir={prefix / "lib"}', '--disable-ssp',
                         '--enable-shared=no', '--disable-dependency-tracking'],
                        ['make', f'-j{os.cpu_count() or 1}'],
                        ['make', 'install']):
            subprocess.run(command, cwd=source, env=env, check=True, stdout=subprocess.DEVNULL)
    return prefix / 'lib/libsodium.a'


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--dest', type=pathlib.Path, required=True)
    parser.add_argument('--windows', action='store_true', default=os.name == 'nt',
                        help='take the Windows library (the default on Windows)')
    args = parser.parse_args(argv)
    name = 'libsodium-windows' if args.windows else 'libsodium-source'
    (file,) = release_inputs.INPUTS[name]
    prefix = args.dest.resolve() / f'libsodium-{release_inputs.LIBSODIUM_VERSION}'
    with tempfile.TemporaryDirectory() as tmp:
        release_inputs.fetch(release_inputs.INPUTS[name], pathlib.Path(tmp))
        library = (extract_windows if args.windows else compile_source)(pathlib.Path(tmp, file), prefix)
    if not library.is_file():
        raise SystemExit(f'{library} was not built')
    with open(os.environ['GITHUB_ENV'], 'a', encoding='utf-8') as env:
        env.write(f'SODIUM_LIB_DIR={library.parent}\n')
    print(f'libsodium {release_inputs.LIBSODIUM_VERSION}: {library}')


if __name__ == '__main__':
    main()
