"""Write docs/dev/evidence/current-material-manifest.json (paths, sizes, SHA-256).

Scope: AGENTS.md, README.md and every file under docs/, excluding process records
(docs/dev/records), the manifest itself and OS/editor junk files.
"""
from pathlib import Path
from datetime import datetime, timezone, timedelta
import hashlib, json

R = Path(__file__).resolve().parents[1]
OUT = R / 'docs/dev/evidence/current-material-manifest.json'
SKIP_DIRS = [R / 'docs/dev/records']
SKIP_NAMES = {'.DS_Store', 'Thumbs.db'}


def main():
    files = [R / 'AGENTS.md', R / 'README.md']
    for p in sorted((R / 'docs').rglob('*')):
        if not p.is_file() or p == OUT or p.name in SKIP_NAMES or p.name.startswith('~$'):
            continue
        if any(p.is_relative_to(d) for d in SKIP_DIRS):
            continue
        files.append(p)
    entries = [{'path': p.relative_to(R).as_posix(), 'bytes': p.stat().st_size,
                'sha256': hashlib.sha256(p.read_bytes()).hexdigest()} for p in files]
    now = datetime.now(timezone(timedelta(hours=8))).replace(microsecond=0).isoformat()
    data = {'generated_at': now,
            'scope': 'AGENTS.md, README.md and docs/ (dev sources and evidence, course requirements, deliverables, reading copies, archive); excludes docs/dev/records, dist, scripts, tmp',
            'excludes_self': True, 'files': entries}
    OUT.write_text(json.dumps(data, ensure_ascii=False, indent=2) + '\n', encoding='utf8')
    print(f'{len(entries)} files -> {OUT.relative_to(R)}')


if __name__ == '__main__':
    main()
