#!/usr/bin/env python3
"""Release build options and metrics for the desktop and mobile build workflows.

options   Validate a run's build options and print the Cargo release profile
          they select, as GitHub step outputs.
record    Write one build job's durations, cache use and artifact sizes to a
          JSON file and to the job's step summary.
compare   Print Markdown tables comparing recorded builds and their per-device
          size reports (app_sizes.py), per platform.

Benchmark profiles on one source by dispatching Validate (Desktop) or Validate
(Mobile) once per release_profile with the same tag, then:

    gh run download <run-id> -p 'build-metrics-*' -D metrics/<run-id>
    python3 scripts/ci/release_build.py compare metrics/

Validation defaults to auto: Android builds fat-4 and iOS and desktop build
thin-8, for speed. Choosing a profile applies it to every platform in the run;
choose fat-1 for production parity.
"""

import argparse
import glob
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import time

SCHEMA = 'alexandria-release-build-metrics/1'
# Written by app_sizes.py.
SIZE_REPORT_SCHEMA = 'alexandria-app-size-report/1'

# name -> (CARGO_PROFILE_RELEASE_LTO, CARGO_PROFILE_RELEASE_CODEGEN_UNITS).
# fat-1 matches Cargo.toml's [profile.release] and is what releases ship.
PROFILES = {
    'fat-1': ('fat', '1'),
    'fat-4': ('fat', '4'),
    'thin-8': ('thin', '8'),
}
RELEASE_PROFILE = 'fat-1'
# Validation's default: each platform builds its own fast profile. A named
# profile applies to every platform; fat-1 is the production-parity option.
AUTO_PROFILE = 'auto'
VALIDATION_PROFILES = {
    'android': 'fat-4',
    'ios': 'thin-8',
    'desktop': 'thin-8',
}
RUST_CACHE_MODES = ('warm', 'restore-only', 'cold')


class OptionError(ValueError):
    pass


def resolve_options(mode, profile, rust_cache, source_sha='', platform='desktop'):
    if mode not in ('validate', 'release'):
        raise OptionError(f'Unknown mode "{mode}".')
    if platform not in VALIDATION_PROFILES:
        raise OptionError(f'Unknown platform "{platform}"; choose one of {", ".join(VALIDATION_PROFILES)}.')
    if profile not in (*PROFILES, AUTO_PROFILE):
        raise OptionError(f'Unknown release_profile "{profile}"; choose one of '
                          f'{", ".join((*PROFILES, AUTO_PROFILE))}.')
    if rust_cache not in RUST_CACHE_MODES:
        raise OptionError(f'Unknown rust_cache "{rust_cache}"; choose one of {", ".join(RUST_CACHE_MODES)}.')
    if mode == 'release' and profile != RELEASE_PROFILE:
        raise OptionError(f'Releases build with the {RELEASE_PROFILE} profile; benchmark '
                          f'{profile} through a validation run.')
    if source_sha:
        if mode != 'validate':
            raise OptionError('source_sha is for validation builds only; releases build their tag.')
        if not re.fullmatch(r'[0-9a-f]{40}', source_sha):
            raise OptionError('source_sha must be a full 40-character commit SHA.')
    if profile == AUTO_PROFILE:
        profile = VALIDATION_PROFILES[platform]
    lto, codegen_units = PROFILES[profile]
    return {'release_profile': profile, 'release_lto': lto, 'release_codegen_units': codegen_units}


def cmd_options(args):
    # With --platform, outputs are prefixed per platform (android_release_lto);
    # without, they are the desktop profile's, unprefixed.
    platforms = args.platform or ['desktop']
    try:
        outputs = {(f'{platform}_' if args.platform else '') + key: value
                   for platform in platforms
                   for key, value in resolve_options(args.mode, args.profile, args.rust_cache,
                                                     args.source_sha, platform).items()}
    except OptionError as error:
        print(f'::error::{error}', file=sys.stderr)
        return 1
    lines = ''.join(f'{key}={value}\n' for key, value in outputs.items())
    target = os.environ.get('GITHUB_OUTPUT')
    if target:
        with open(target, 'a', encoding='utf-8') as handle:
            handle.write(lines)
    sys.stdout.write(lines)
    return 0


def parse_pairs(values, what):
    pairs = []
    for value in values or []:
        label, sep, rest = value.partition('=')
        if not sep or not label:
            raise SystemExit(f'--{what} expects LABEL=VALUE, got "{value}"')
        pairs.append((label, rest))
    return pairs


def path_bytes(path):
    if path.is_dir():
        return sum(child.stat().st_size for child in path.rglob('*') if child.is_file())
    return path.stat().st_size


# What a recorded size means. Each is read from the files on the runner, never
# measured on a device or estimated (per-device sizes come from app_sizes.py).
SIZE_KINDS = {
    'build': 'intermediate build output, not shipped as is',
    'archive': 'store upload archive; devices never download it as is',
    'download': 'the file users or the updater download',
    'install': 'installed footprint on disk',
}


def deb_installed_bytes(path):
    """Installed-Size declared in a .deb's control file, in bytes (it is KiB)."""
    if not shutil.which('dpkg-deb'):
        return None
    try:
        done = subprocess.run(['dpkg-deb', '-f', str(path), 'Installed-Size'],
                              capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return None
    value = done.stdout.strip()
    return int(value) * 1024 if done.returncode == 0 and value.isdigit() else None


def measure_artifacts(entries):
    artifacts = []
    for kind, label, pattern in entries:
        matches = sorted(glob.glob(pattern, recursive=True))
        if not matches:
            artifacts.append({'label': label, 'kind': kind, 'path': pattern, 'bytes': None})
        for match in matches:
            name = label if len(matches) == 1 else f'{label} ({pathlib.Path(match).name})'
            path = pathlib.Path(match)
            item = {'label': name, 'kind': kind, 'path': match}
            if kind == 'install' and path.suffix == '.deb':
                item['bytes'] = deb_installed_bytes(path)
                item['note'] = 'declared by the package'
            else:
                item['bytes'] = path_bytes(path)
            artifacts.append(item)
    return artifacts


def measure_phases(seconds, since, now):
    phases = {}
    for label, value in seconds:
        phases[label] = int(value) if value.strip() else None
    for label, value in since:
        phases[label] = now - int(value) if value.strip() else None
    return phases


def fmt_duration(seconds):
    if seconds is None:
        return 'not timed'
    return f'{seconds // 60}m {seconds % 60:02d}s'


def fmt_bytes(count):
    if count is None:
        return 'not produced'
    return f'{count / 1048576:.1f} MiB'


def cache_label(record):
    if record['rust_cache'] == 'cold':
        return 'cold (not restored)'
    return f"{record['rust_cache']}, exact hit {record['rust_cache_hit'] or 'false'}"


def cmd_record(args):
    now = int(args.now) if args.now else int(time.time())
    record = {
        'schema': SCHEMA,
        'platform': args.platform,
        'profile': args.profile,
        'lto': os.environ.get('CARGO_PROFILE_RELEASE_LTO', ''),
        'codegen_units': os.environ.get('CARGO_PROFILE_RELEASE_CODEGEN_UNITS', ''),
        'rust_cache': args.rust_cache,
        'rust_cache_hit': args.rust_cache_hit,
        'extra_cache_hits': dict(parse_pairs(args.cache_hit, 'cache-hit')),
        'outcome': args.outcome or 'unknown',
        'source_sha': args.source_sha,
        'run_id': os.environ.get('GITHUB_RUN_ID', ''),
        'run_attempt': os.environ.get('GITHUB_RUN_ATTEMPT', ''),
        'phases': measure_phases(parse_pairs(args.phase, 'phase'),
                                 parse_pairs(args.phase_since, 'phase-since'), now),
        'artifacts': measure_artifacts(
            [(kind, label, pattern) for kind in SIZE_KINDS
             for label, pattern in parse_pairs(getattr(args, kind), kind)]),
    }
    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(record, indent=2) + '\n', encoding='utf-8')

    lines = [f"### {record['platform']} build ({record['profile']})", '',
             '| Measure | Value |', '|---|---|']
    lines += [f'| {label} | {fmt_duration(value)} |' for label, value in record['phases'].items()]
    lines.append(f"| Build outcome | {record['outcome']} |")
    lines.append(f"| Release profile | lto={record['lto']}, codegen-units={record['codegen_units']} |")
    lines.append(f'| Rust cache | {cache_label(record)} |')
    lines += [f'| {label} cache exact hit | {hit or "false"} |'
              for label, hit in record['extra_cache_hits'].items()]
    if record['artifacts']:
        lines += ['', '| Size | Kind | Bytes |', '|---|---|---|']
        lines += [f"| {item['label']} | {item['kind']}: {SIZE_KINDS[item['kind']]}"
                  f"{'; ' + item['note'] if item.get('note') else ''} | {fmt_bytes(item['bytes'])} |"
                  for item in record['artifacts']]
        if record['profile'] != RELEASE_PROFILE:
            lines += ['', f"Built with {record['profile']}, not the {RELEASE_PROFILE} profile "
                      'releases ship: sizes and timings are not release figures.']
    summary = os.environ.get('GITHUB_STEP_SUMMARY')
    if summary:
        with open(summary, 'a', encoding='utf-8') as handle:
            handle.write('\n'.join(lines) + '\n\n')
    timings = '; '.join(f'{label}: {fmt_duration(value)}' for label, value in record['phases'].items())
    print(f"::notice title={record['platform']} {record['profile']} build::{timings}")
    return 0


PROFILE_ORDER = {name: index for index, name in enumerate(PROFILES)}


def load_records(paths, schema=SCHEMA):
    records = []
    for raw in paths:
        path = pathlib.Path(raw)
        files = sorted(path.rglob('*.json')) if path.is_dir() else [path]
        for file in files:
            try:
                data = json.loads(file.read_text(encoding='utf-8'))
            except (OSError, ValueError):
                continue
            if isinstance(data, dict) and data.get('schema') == schema:
                records.append(data)
    return records


def delta(value, base):
    if value is None or base in (None, 0):
        return ''
    change = (value - base) / base * 100
    return f' ({change:+.0f}%)' if round(change) else ''


def compare_table(records):
    out = []
    for platform in sorted({record['platform'] for record in records}):
        rows = sorted((r for r in records if r['platform'] == platform),
                      key=lambda r: (PROFILE_ORDER.get(r['profile'], len(PROFILES)),
                                     r['rust_cache'], r['run_id']))
        base = next((r for r in rows if r['profile'] == RELEASE_PROFILE), rows[0])
        phases = list(dict.fromkeys(label for r in rows for label in r['phases']))
        artifacts = list(dict.fromkeys(item['label'] for r in rows for item in r['artifacts']))
        kinds = {item['label']: item.get('kind', 'build') for r in rows for item in r['artifacts']}
        out += [f'### {platform}', '']
        sources = {r['source_sha'] for r in rows}
        if len(sources) > 1:
            out += [f'Warning: these builds come from {len(sources)} different commits; '
                    'timings and sizes are not comparable.', '']
        header = (['Profile', 'Rust cache', 'Outcome'] + phases
                  + [f'{label} [{kinds[label]}]' for label in artifacts] + ['Run'])
        out.append('| ' + ' | '.join(header) + ' |')
        out.append('|' + '---|' * len(header))
        for row in rows:
            sizes = {item['label']: item['bytes'] for item in row['artifacts']}
            base_sizes = {item['label']: item['bytes'] for item in base['artifacts']}
            cells = [row['profile'], cache_label(row), row['outcome']]
            cells += [fmt_duration(row['phases'].get(label))
                      + delta(row['phases'].get(label), base['phases'].get(label)) for label in phases]
            cells += [fmt_bytes(sizes.get(label)) + delta(sizes.get(label), base_sizes.get(label))
                      for label in artifacts]
            cells.append(f"{row['run_id']}/{row['run_attempt']}")
            out.append('| ' + ' | '.join(cells) + ' |')
        out.append('')
    return '\n'.join(out)


def device_size_table(reports):
    out = []
    for platform in sorted({report['platform'] for report in reports}):
        rows = sorted((r for r in reports if r['platform'] == platform),
                      key=lambda r: (PROFILE_ORDER.get(r['profile'], len(PROFILES)), r['run_id']))
        out += [f'### {platform} per-device sizes', '',
                '| Profile | Source | Download range | Install range | Run |', '|---|---|---|---|---|']
        for row in rows:
            span = row.get('range') or {}
            if row['status'] != 'ok':
                cells = [row['profile'], f"unavailable: {row['reason']}", '', '']
            else:
                cells = [row['profile'], f"{row['source']} ({row['basis']})",
                         fmt_size_range(span.get('download_min_bytes'), span.get('download_max_bytes')),
                         fmt_size_range(span.get('install_min_bytes'), span.get('install_max_bytes'))]
            cells.append(f"{row['run_id']}/{row['run_attempt']}")
            out.append('| ' + ' | '.join(cells) + ' |')
        out.append('')
    return '\n'.join(out)


def fmt_size_range(low, high):
    if low is None:
        return 'not reported'
    return fmt_bytes(low) if low == high else f'{fmt_bytes(low)} – {fmt_bytes(high)}'


def cmd_compare(args):
    records = load_records(args.paths)
    reports = load_records(args.paths, SIZE_REPORT_SCHEMA)
    if not records and not reports:
        print('No build metrics found.', file=sys.stderr)
        return 1
    if records:
        print(compare_table(records))
    if reports:
        print(device_size_table(reports))
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n', 1)[0])
    sub = parser.add_subparsers(dest='command', required=True)

    options = sub.add_parser('options')
    options.add_argument('--mode', required=True)
    options.add_argument('--profile', required=True)
    options.add_argument('--rust-cache', required=True)
    options.add_argument('--source-sha', default='')
    options.add_argument('--platform', action='append', choices=list(VALIDATION_PROFILES))
    options.set_defaults(func=cmd_options)

    record = sub.add_parser('record')
    record.add_argument('--platform', required=True)
    record.add_argument('--out', required=True)
    record.add_argument('--profile', required=True)
    record.add_argument('--rust-cache', required=True)
    record.add_argument('--rust-cache-hit', default='')
    record.add_argument('--cache-hit', action='append', metavar='LABEL=HIT')
    record.add_argument('--outcome', default='')
    record.add_argument('--source-sha', default='')
    record.add_argument('--phase', action='append', metavar='LABEL=SECONDS')
    record.add_argument('--phase-since', action='append', metavar='LABEL=EPOCH')
    record.add_argument('--artifact', dest='build', action='append', metavar='LABEL=GLOB',
                        help='intermediate build output')
    record.add_argument('--archive', action='append', metavar='LABEL=GLOB',
                        help='store upload archive (AAB, IPA)')
    record.add_argument('--download', action='append', metavar='LABEL=GLOB',
                        help='file users or the updater download')
    record.add_argument('--install', action='append', metavar='LABEL=GLOB',
                        help='installed footprint; a .deb reports its declared Installed-Size')
    record.add_argument('--now', help=argparse.SUPPRESS)
    record.set_defaults(func=cmd_record)

    compare = sub.add_parser('compare')
    compare.add_argument('paths', nargs='+')
    compare.set_defaults(func=cmd_compare)

    args = parser.parse_args(argv)
    return args.func(args)


if __name__ == '__main__':
    sys.exit(main())
