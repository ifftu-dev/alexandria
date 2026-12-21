#!/usr/bin/env python3
"""Per-device mobile app sizes for the build workflows.

android  Estimate what Google Play serves each device from the built App Bundle,
         using a pinned, checksum-verified bundletool.
ios      Read the per-device download and install sizes Apple reports for a
         build that App Store Connect has processed.

Each command writes one JSON report beside the build metrics and a table to the
job's step summary. Sizes are telemetry: when they cannot be measured the report
says why, and the command still exits 0 so it never fails a build.
"""

import argparse
import glob
import hashlib
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request

from release_build import RELEASE_PROFILE, SIZE_REPORT_SCHEMA as SCHEMA, fmt_bytes
from release_build import fmt_size_range as fmt_range

BUNDLETOOL_VERSION = '1.18.3'
BUNDLETOOL_URL = (f'https://github.com/google/bundletool/releases/download/'
                  f'{BUNDLETOOL_VERSION}/bundletool-all-{BUNDLETOOL_VERSION}.jar')
BUNDLETOOL_SHA256 = 'a099cfa1543f55593bc2ed16a70a7c67fe54b1747bb7301f37fdfd6d91028e29'
BUNDLETOOL_MAX_BYTES = 64 * 1048576

ASC_API = 'https://api.appstoreconnect.apple.com/v1/'
SUMMARY_ROWS = 20

ANDROID_NOTES = [
    'Download sizes are bundletool estimates of the compressed split APKs Google Play '
    'would serve a fresh install; Play\'s own delivery (compression, update patches) '
    'can differ.',
    'APK files are the split APKs a device stores; the installed footprint is at least '
    'this, plus ART-compiled code and app data.',
    'APKs are rebuilt from the bundle with a debug key or none, not the release key; '
    'that changes sizes by a few KiB.',
]
IOS_NOTES = [
    'Apple computes these per-device download and install sizes from the processed '
    'App Store Connect upload (App Thinning applied); they are not measured on devices.',
]


class Unavailable(Exception):
    pass


def base_report(args, source, basis, notes):
    return {
        'schema': SCHEMA,
        'platform': args.platform,
        'profile': args.profile,
        'source_sha': args.source_sha,
        'run_id': os.environ.get('GITHUB_RUN_ID', ''),
        'run_attempt': os.environ.get('GITHUB_RUN_ATTEMPT', ''),
        'source': source,
        'basis': basis,
        'status': 'ok',
        'reason': None,
        'notes': notes,
        'range': None,
        'devices': [],
    }


def sha256(path):
    digest = hashlib.sha256()
    with open(path, 'rb') as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b''):
            digest.update(chunk)
    return digest.hexdigest()


def fetch_bundletool(directory):
    jar = pathlib.Path(directory, f'bundletool-all-{BUNDLETOOL_VERSION}.jar')
    if jar.is_file() and sha256(jar) == BUNDLETOOL_SHA256:
        return jar
    partial = jar.with_suffix('.part')
    try:
        with urllib.request.urlopen(BUNDLETOOL_URL, timeout=60) as response, \
                open(partial, 'wb') as out:
            total = 0
            for chunk in iter(lambda: response.read(1 << 20), b''):
                total += len(chunk)
                if total > BUNDLETOOL_MAX_BYTES:
                    raise Unavailable('bundletool download exceeded the expected size')
                out.write(chunk)
    except (OSError, urllib.error.URLError) as error:
        partial.unlink(missing_ok=True)
        raise Unavailable(f'could not download bundletool {BUNDLETOOL_VERSION}: {error}') from error
    actual = sha256(partial)
    if actual != BUNDLETOOL_SHA256:
        partial.unlink()
        raise Unavailable(f'bundletool {BUNDLETOOL_VERSION} checksum mismatch '
                          f'(got {actual}); refusing to run it')
    partial.replace(jar)
    return jar


def bundletool(java, jar, *args, timeout=180):
    try:
        done = subprocess.run([java, '-jar', str(jar), *args], capture_output=True, text=True,
                              timeout=timeout)
    except subprocess.TimeoutExpired as error:
        raise Unavailable(f'bundletool {args[0]} timed out after {timeout}s') from error
    if done.returncode != 0:
        detail = (done.stderr.strip().splitlines() or ['no output'])[-1]
        raise Unavailable(f'bundletool {args[0]} failed: {detail}')
    return done.stdout


def parse_size_csv(text):
    """Return (min, max) from `bundletool get-size total` output without dimensions."""
    rows = [line.split(',') for line in text.splitlines() if line.strip()]
    if len(rows) != 2 or rows[0][-2:] != ['MIN', 'MAX']:
        raise Unavailable(f'unexpected bundletool get-size output: {text.strip()[:200]}')
    return int(rows[1][-2]), int(rows[1][-1])


def measure_android(args, report):
    matches = sorted(glob.glob(args.aab))
    if not matches:
        raise Unavailable('no App Bundle (.aab) was produced')
    java = shutil.which('java')
    if not java:
        raise Unavailable('java is not on PATH')
    specs = json.loads(pathlib.Path(args.device_specs).read_text(encoding='utf-8'))
    pathlib.Path(args.work_dir).mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.work_dir) as work:
        work = pathlib.Path(work)
        jar = fetch_bundletool(work)
        apks = work / 'app.apks'
        bundletool(java, jar, 'build-apks', f'--bundle={matches[0]}', f'--output={apks}',
                   '--overwrite', timeout=600)
        low, high = parse_size_csv(bundletool(java, jar, 'get-size', 'total', f'--apks={apks}'))
        report['range'] = {'download_min_bytes': low, 'download_max_bytes': high,
                           'install_min_bytes': None, 'install_max_bytes': None}
        for index, entry in enumerate(specs):
            spec = work / f'device-{index}.json'
            spec.write_text(json.dumps(entry['spec']), encoding='utf-8')
            device = {'device': entry['name'], 'download_bytes': None, 'install_bytes': None,
                      'apk_files_bytes': None}
            try:
                device['download_bytes'] = parse_size_csv(bundletool(
                    java, jar, 'get-size', 'total', f'--apks={apks}', f'--device-spec={spec}'))[1]
                extracted = work / f'device-{index}'
                bundletool(java, jar, 'extract-apks', f'--apks={apks}', f'--device-spec={spec}',
                           f'--output-dir={extracted}')
                device['apk_files_bytes'] = sum(p.stat().st_size for p in extracted.glob('*.apk'))
                shutil.rmtree(extracted)
            except Unavailable as error:
                device['error'] = str(error)
            report['devices'].append(device)


def testflight_build_id(path):
    try:
        lines = pathlib.Path(path).read_text(encoding='utf-8').splitlines()
    except OSError:
        raise Unavailable('no TestFlight processing record: the run did not upload to '
                          'TestFlight or processing did not finish, and Apple reports '
                          'per-device sizes only for processed builds') from None
    for line in reversed(lines):
        try:
            data = json.loads(line)
        except ValueError:
            continue
        if isinstance(data, dict) and data.get('app_store_connect_build_id'):
            return data['app_store_connect_build_id']
    raise Unavailable('TestFlight processing did not report an App Store Connect build id')


def asc_client():
    try:
        import jwt
    except ImportError:
        raise Unavailable('PyJWT is not installed') from None
    try:
        issuer = os.environ['APPLE_API_ISSUER']
        key_id = os.environ['APPLE_API_KEY']
        key = pathlib.Path(os.environ['APPLE_API_KEY_PATH']).read_text()
    except (KeyError, OSError):
        raise Unavailable('App Store Connect API credentials are not available') from None

    def get(resource, params=None):
        token = jwt.encode({'iss': issuer, 'aud': 'appstoreconnect-v1',
                            'exp': int(time.time()) + 300},
                           key, algorithm='ES256', headers={'kid': key_id})
        url = resource if resource.startswith('https://') else ASC_API + resource
        if params:
            url += '?' + urllib.parse.urlencode(params)
        request = urllib.request.Request(url, headers={'Authorization': 'Bearer ' + token})
        with urllib.request.urlopen(request, timeout=30) as response:
            return json.load(response)
    return get


def app_store_sizes(get, build_id):
    """Return the main app bundle's file sizes, or [] while Apple has not published them."""
    build = get(f'builds/{build_id}', {'include': 'buildBundles', 'limit[buildBundles]': '50',
                                       'fields[buildBundles]': 'bundleId,bundleType'})
    bundles = [item for item in build.get('included', [])
               if item.get('type') == 'buildBundles'
               and item.get('attributes', {}).get('bundleType') == 'APP']
    if not bundles:
        return []
    sizes = []
    page = get(f"buildBundles/{bundles[0]['id']}/buildBundleFileSizes", {'limit': '200'})
    for _ in range(10):
        sizes += [item.get('attributes', {}) for item in page.get('data', [])]
        following = page.get('links', {}).get('next')
        if not following:
            break
        page = get(following)
    return sizes


def measure_ios(args, report):
    build_id = testflight_build_id(args.testflight_log)
    get = asc_client()
    deadline = time.monotonic() + args.wait_seconds
    while True:
        try:
            sizes = app_store_sizes(get, build_id)
        except urllib.error.HTTPError as error:
            if error.code != 429 and error.code < 500:
                raise Unavailable(f'App Store Connect refused the size request (HTTP {error.code})') \
                    from error
            sizes = []
        except (TimeoutError, urllib.error.URLError):
            sizes = []
        if sizes or time.monotonic() >= deadline:
            break
        print('App Store Connect has not published file sizes yet; waiting', flush=True)
        time.sleep(args.poll_seconds)
    if not sizes:
        raise Unavailable(f'App Store Connect published no file sizes within '
                          f'{args.wait_seconds}s of processing')
    for item in sizes:
        name = item.get('deviceModel') or 'unknown device'
        if item.get('osVersion'):
            name += f" (iOS {item['osVersion']})"
        report['devices'].append({'device': name, 'download_bytes': item.get('downloadBytes'),
                                  'install_bytes': item.get('installBytes')})
    report['devices'].sort(key=lambda d: (d['download_bytes'] is None, -(d['download_bytes'] or 0)))
    downloads = [d['download_bytes'] for d in report['devices'] if d['download_bytes'] is not None]
    installs = [d['install_bytes'] for d in report['devices'] if d['install_bytes'] is not None]
    report['range'] = {
        'download_min_bytes': min(downloads, default=None),
        'download_max_bytes': max(downloads, default=None),
        'install_min_bytes': min(installs, default=None),
        'install_max_bytes': max(installs, default=None),
    }


def install_cell(device):
    if device.get('install_bytes') is not None:
        return fmt_bytes(device['install_bytes'])
    if device.get('apk_files_bytes') is not None:
        return f"≥ {fmt_bytes(device['apk_files_bytes'])} (APK files)"
    return 'not reported'


def summary_lines(report):
    title = f"### {report['platform']} per-device sizes ({report['profile']})"
    if report['status'] != 'ok':
        return [title, '', f"Not available: {report['reason']}"]
    lines = [title, '', f"Source: {report['source']} ({report['basis']})."]
    if report['profile'] != RELEASE_PROFILE:
        lines.append(f"Built with {report['profile']}, not the {RELEASE_PROFILE} profile "
                     'releases ship, so these are not release sizes.')
    lines += ['', '| Device | Download | Installed |', '|---|---|---|']
    span = report['range']
    lines.append(f"| All devices | {fmt_range(span['download_min_bytes'], span['download_max_bytes'])} "
                 f"| {fmt_range(span['install_min_bytes'], span['install_max_bytes'])} |")
    for device in report['devices'][:SUMMARY_ROWS]:
        download = (fmt_bytes(device['download_bytes']) if device['download_bytes'] is not None
                    else device.get('error', 'not reported'))
        lines.append(f"| {device['device']} | {download} | {install_cell(device)} |")
    hidden = len(report['devices']) - SUMMARY_ROWS
    if hidden > 0:
        lines.append(f'| {hidden} more in the JSON report | | |')
    lines += [''] + [f'- {note}' for note in report['notes']]
    return lines


def run(args, measure, source, basis, notes):
    report = base_report(args, source, basis, notes)
    try:
        measure(args, report)
    except Unavailable as error:
        report.update(status='unavailable', reason=str(error), range=None, devices=[])
    except Exception as error:  # Telemetry must never fail the build.
        report.update(status='unavailable', reason=f'{type(error).__name__}: {error}',
                      range=None, devices=[])
    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    lines = summary_lines(report)
    summary = os.environ.get('GITHUB_STEP_SUMMARY')
    if summary:
        with open(summary, 'a', encoding='utf-8') as handle:
            handle.write('\n'.join(lines) + '\n\n')
    if report['status'] == 'ok':
        span = report['range']
        print(f"::notice title={report['platform']} per-device sizes::download "
              f"{fmt_range(span['download_min_bytes'], span['download_max_bytes'])} "
              f"({report['basis']}, {report['source']})")
    else:
        print(f"::warning title={report['platform']} per-device sizes::{report['reason']}")
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n', 1)[0])
    sub = parser.add_subparsers(dest='command', required=True)
    for name in ('android', 'ios'):
        command = sub.add_parser(name)
        command.add_argument('--platform', required=True)
        command.add_argument('--profile', required=True)
        command.add_argument('--source-sha', default='')
        command.add_argument('--out', required=True)
        if name == 'android':
            command.add_argument('--aab', required=True, metavar='GLOB')
            command.add_argument('--device-specs', required=True)
            command.add_argument('--work-dir', default=tempfile.gettempdir())
        else:
            command.add_argument('--testflight-log', required=True)
            command.add_argument('--wait-seconds', type=int, default=600)
            command.add_argument('--poll-seconds', type=int, default=30)
    args = parser.parse_args(argv)
    if args.command == 'android':
        return run(args, measure_android, f'bundletool {BUNDLETOOL_VERSION}', 'estimate',
                   ANDROID_NOTES)
    return run(args, measure_ios, 'App Store Connect', 'Apple-reported', IOS_NOTES)


if __name__ == '__main__':
    sys.exit(main())
