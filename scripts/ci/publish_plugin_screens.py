"""Publish staged plugin screen files on a tag's GitHub release.

Phones download these files from the public release, so the release must be
public before a store build that needs them is. Usage:

    publish_plugin_screens.py --repo OWNER/NAME --tag TAG STAGED_DIR

The release may be a draft, a prerelease or already published. A draft becomes
a prerelease once every file is on it: its assets are then public, and the
updater, which follows the latest full release, does not see it. Safe to run
again and from both release workflows: files already in place are not touched.
"""

import argparse
import hashlib
import json
import pathlib
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request

SCREEN_NAME = re.compile(r'[0-9a-f]{64}')


def gh(*args):
    return subprocess.run(['gh', *args], check=True, text=True,
                          stdout=subprocess.PIPE).stdout


def view(repo, tag):
    return json.loads(gh('release', 'view', tag, '--repo', repo,
                         '--json', 'isDraft,assets'))


def outdated(staged, assets):
    """The staged files that are missing from the release or differ on it."""
    published = {a['name']: a for a in assets if a['state'] == 'uploaded'}
    return [f for f in staged
            if published.get(f.name, {}).get('digest')
            != 'sha256:' + hashlib.sha256(f.read_bytes()).hexdigest()]


def is_public(url, size, attempts=10, delay=3):
    """Whether anyone can download `url`, allowing time for it to appear."""
    for attempt in range(attempts):
        if attempt:
            time.sleep(delay)
        try:
            with urllib.request.urlopen(url, timeout=30) as response:
                if len(response.read()) == size:
                    return True
        except (urllib.error.URLError, TimeoutError) as error:
            print(f'not public yet: {error}', file=sys.stderr)
    return False


def publish(repo, tag, directory):
    staged = sorted(f for f in directory.iterdir() if f.is_file())
    screens = [f for f in staged if SCREEN_NAME.fullmatch(f.name)]
    if not screens:
        sys.exit(f'No screen files staged in {directory}.')

    missing = outdated(staged, view(repo, tag)['assets'])
    if missing:
        gh('release', 'upload', tag, *map(str, missing), '--clobber', '--repo', repo)
    print(f'{len(missing)} files uploaded, {len(staged) - len(missing)} already in place')

    release = view(repo, tag)
    if outdated(staged, release['assets']):
        sys.exit(f'Release {tag} does not hold every plugin screen file.')
    if release['isDraft']:
        gh('release', 'edit', tag, '--repo', repo, '--draft=false', '--prerelease')
        print(f'{tag} is now a public prerelease')

    sample = min(screens, key=lambda f: f.stat().st_size)
    url = f'https://github.com/{repo}/releases/download/{tag}/{sample.name}'
    if not is_public(url, sample.stat().st_size):
        sys.exit(f'{url} cannot be downloaded without signing in.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', required=True)
    parser.add_argument('--tag', required=True)
    parser.add_argument('directory', type=pathlib.Path)
    options = parser.parse_args()
    publish(options.repo, options.tag, options.directory)
