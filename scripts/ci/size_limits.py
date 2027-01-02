#!/usr/bin/env python3
"""Fail a build whose release artifact is larger than its limit.

Limits are bytes per platform and artifact in size-limits.json, next to this
file. An artifact without a limit fails too, so a new one cannot be forgotten.
docs/releasing.md says how to raise a limit.

Only fat-1 builds are checked. That is what releases ship; the faster
validation profiles make larger files that nobody downloads.
"""

import argparse
import glob
import json
import pathlib
import shutil
import subprocess
import sys
import tarfile
import zipfile

from release_build import RELEASE_PROFILE, parse_pairs

LIMITS = pathlib.Path(__file__).with_name('size-limits.json')
LARGEST = 15


def tar_entries(archive):
    return [(item.name, item.size) for item in archive if item.isfile()]


def deb_entries(path):
    with subprocess.Popen(['dpkg-deb', '--fsys-tarfile', str(path)], stdout=subprocess.PIPE) as tar:
        with tarfile.open(fileobj=tar.stdout, mode='r|') as archive:
            return tar_entries(archive)


def seven_zip_entries(path):
    listing = subprocess.run(['7z', 'l', '-slt', str(path)], capture_output=True, text=True,
                             encoding='utf-8', errors='replace', check=True, timeout=300).stdout
    entries = []
    # Blocks after the dashed line are entries; the one before it is the archive.
    for block in listing.split('\n----------\n', 1)[-1].split('\n\n'):
        fields = dict(line.split(' = ', 1) for line in block.splitlines() if ' = ' in line)
        if fields.get('Path') and fields.get('Size', '').isdigit():
            entries.append((fields['Path'], int(fields['Size'])))
    return entries


def entries_of(path):
    """(name, bytes) of every file in a directory or archive. Zip sizes are compressed."""
    if path.is_dir():
        return [(child.relative_to(path).as_posix(), child.stat().st_size)
                for child in path.rglob('*') if child.is_file() and not child.is_symlink()]
    if zipfile.is_zipfile(path):
        with zipfile.ZipFile(path) as archive:
            return [(item.filename, item.compress_size) for item in archive.infolist()]
    if path.name.endswith('.tar.gz'):
        with tarfile.open(path) as archive:
            return tar_entries(archive)
    if path.suffix == '.deb' and shutil.which('dpkg-deb'):
        return deb_entries(path)
    if path.suffix == '.exe' and shutil.which('7z'):
        return seven_zip_entries(path)
    return []


def largest_entries(paths):
    entries = []
    for path in paths:
        try:
            entries += entries_of(path)
        except (OSError, subprocess.SubprocessError, tarfile.TarError, zipfile.BadZipFile) as error:
            print(f'Could not list {path}: {error}')
    return sorted(entries, key=lambda entry: -entry[1])[:LARGEST]


def find(pattern):
    return [pathlib.Path(match) for match in sorted(glob.glob(pattern, recursive=True))]


def check(platform, artifacts, limits, contents=None, optional=()):
    """Print each artifact against its limit. Returns the failures, as messages."""
    failures = []
    for label, pattern in artifacts:
        name = f'{platform} {label}'
        limit = limits.get(platform, {}).get(label)
        if limit is None:
            failures.append(f'{name} has no size limit. Add one to scripts/ci/size-limits.json.')
            continue
        paths = find(pattern)
        if not paths:
            if label in optional:
                print(f'{name}: not produced by this build.')
            else:
                failures.append(f'{name} was not found at {pattern}.')
        for path in paths:
            size = path.stat().st_size
            print(f'{name}: {size:,} of {limit:,} bytes ({size / limit:.1%}).')
            if size <= limit:
                continue
            failures.append(f'{name} is {size:,} bytes, {size - limit:,} over its limit of {limit:,}.')
            listed = find(contents[label]) if label in (contents or {}) else [path]
            entries = largest_entries(listed)
            print(f'Largest entries in {name}:' if entries else f'No entries to list for {name}.')
            for entry, entry_bytes in entries:
                print(f'  {entry_bytes:>13,}  {entry}')
    return failures


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--platform', required=True)
    parser.add_argument('--profile', required=True)
    parser.add_argument('--artifact', action='append', required=True, metavar='LABEL=GLOB')
    parser.add_argument('--contents', action='append', metavar='LABEL=GLOB',
                        help='what to list for an artifact that cannot be listed itself')
    parser.add_argument('--optional', action='append', default=[], metavar='LABEL',
                        help='an artifact this build may leave out')
    parser.add_argument('--limits', type=pathlib.Path, default=LIMITS)
    args = parser.parse_args(argv)
    if args.profile != RELEASE_PROFILE:
        print(f'Not checked: limits are for {RELEASE_PROFILE} builds, and this one is {args.profile}.')
        return 0
    failures = check(args.platform, parse_pairs(args.artifact, 'artifact'),
                     json.loads(args.limits.read_text(encoding='utf-8')),
                     dict(parse_pairs(args.contents, 'contents')), args.optional)
    for failure in failures:
        print(f'::error title=App size limit::{failure}')
    return 1 if failures else 0


if __name__ == '__main__':
    # The Windows runner's console encoding cannot print every file name.
    sys.stdout.reconfigure(errors='replace')
    sys.exit(main())
