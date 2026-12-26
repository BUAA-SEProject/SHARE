"""Parallel cross-platform PlantUML renderer and pair verifier.

Renders all .puml files under docs/dev/{requirements,design-input,architecture,component-design}
to paired .png files using local `plantuml -tpng -charset UTF-8`, then verifies that every
.puml has a non-empty paired .png.

Usage:
  python3 scripts/course-build/render_plantuml_all.py
  python3 scripts/course-build/render_plantuml_all.py --dry-run
  python3 scripts/course-build/render_plantuml_all.py --check-only
  python3 scripts/course-build/render_plantuml_all.py --workers 4
"""
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path
import argparse
import os
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DIRS = [
    ROOT / 'docs/dev/requirements',
    ROOT / 'docs/dev/design-input',
    ROOT / 'docs/dev/architecture',
    ROOT / 'docs/dev/component-design',
]


def find_plantuml():
    cmd = shutil.which('plantuml')
    if not cmd:
        sys.exit('plantuml executable not found on PATH')
    return cmd


def collect_puml_files(dirs):
    files = []
    for directory in dirs:
        p = Path(directory)
        if not p.is_absolute():
            p = ROOT / p
        if not p.exists():
            continue
        files.extend(sorted(p.rglob('*.puml')))
    # Deduplicate while preserving order
    seen = set()
    unique = []
    for f in files:
        rf = f.resolve()
        if rf not in seen:
            seen.add(rf)
            unique.append(f)
    return unique


def render_one(plantuml_cmd, puml_path):
    proc = subprocess.run(
        [plantuml_cmd, '-tpng', '-charset', 'UTF-8', str(puml_path)],
        capture_output=True,
        text=True,
        encoding='utf-8',
        errors='replace',
    )
    png_path = puml_path.with_suffix('.png')
    cmapx_path = puml_path.with_suffix('.cmapx')
    if cmapx_path.exists():
        cmapx_path.unlink()
    if proc.returncode != 0:
        err = (proc.stderr or proc.stdout or '').strip()
        return puml_path, False, f'exit {proc.returncode}: {err}'
    if not png_path.exists() or png_path.stat().st_size == 0:
        return puml_path, False, 'missing or empty output PNG'
    return puml_path, True, f'{png_path.stat().st_size} bytes'


def verify_pairs(puml_files):
    failures = []
    for puml_path in puml_files:
        png_path = puml_path.with_suffix('.png')
        if not png_path.exists():
            failures.append((puml_path, 'missing PNG'))
        elif png_path.stat().st_size == 0:
            failures.append((puml_path, 'empty PNG'))
    return failures


def rel(path):
    try:
        return str(path.resolve().relative_to(ROOT))
    except ValueError:
        return str(path)


def main(argv=None):
    parser = argparse.ArgumentParser(description='Render all PlantUML (.puml) files to PNG and verify pairs.')
    parser.add_argument('--dirs', nargs='+', help='Target directories relative to repo root or absolute paths')
    parser.add_argument('--workers', type=int, default=min(4, os.cpu_count() or 2), help='Parallel worker count')
    parser.add_argument('--dry-run', action='store_true', help='List .puml files without rendering')
    parser.add_argument('--check-only', action='store_true', help='Only verify .puml/.png pairs without rendering')
    args = parser.parse_args(argv)

    target_dirs = args.dirs if args.dirs else DEFAULT_DIRS
    puml_files = collect_puml_files(target_dirs)

    if args.dry_run:
        for p in puml_files:
            print(rel(p))
        print(f'Found {len(puml_files)} .puml file(s)')
        return

    if args.check_only:
        failures = verify_pairs(puml_files)
        if failures:
            for p, reason in failures:
                print(f'FAIL {rel(p)}: {reason}', file=sys.stderr)
            sys.exit(f'Pair check failed: {len(failures)}/{len(puml_files)} invalid')
        print(f'OK: all {len(puml_files)} .puml file(s) have non-empty paired .png')
        return

    if not puml_files:
        print('No .puml files found.')
        return

    plantuml_cmd = find_plantuml()
    workers = max(1, args.workers)
    errors = []
    with ThreadPoolExecutor(max_workers=workers) as pool:
        futures = {pool.submit(render_one, plantuml_cmd, p): p for p in puml_files}
        for fut in as_completed(futures):
            p, ok, detail = fut.result()
            if ok:
                print(f'OK   {rel(p)} ({detail})')
            else:
                print(f'FAIL {rel(p)}: {detail}', file=sys.stderr)
                errors.append((p, detail))

    if errors:
        sys.exit(f'PlantUML rendering failed for {len(errors)}/{len(puml_files)} file(s)')

    failures = verify_pairs(puml_files)
    if failures:
        for p, reason in failures:
            print(f'FAIL {rel(p)}: {reason}', file=sys.stderr)
        sys.exit(f'Pair verification failed: {len(failures)}/{len(puml_files)} invalid')

    print(f'Rendered and verified {len(puml_files)} .puml/.png pair(s)')


if __name__ == '__main__':
    main()
