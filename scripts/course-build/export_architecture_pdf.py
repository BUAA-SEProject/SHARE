"""Export Word/PPT snapshots to PDF with headless LibreOffice.

Cross-platform alternative to render_architecture.ps1 (Word/PowerPoint COM, Windows only).
Headless LibreOffice on macOS only scans its bundled fonts, so a temporary fontconfig
file adds the user and system font folders. Microsoft YaHei must be installed
(on macOS it can be copied from Microsoft Word.app/Contents/Resources/DFonts).

Default (no arguments): exports 4-architecture/{docx,pptx} and design-input/*.docx.
Custom usage:
  python3 scripts/course-build/export_architecture_pdf.py --in <dir_or_file> [...] [--out <dir>] [--recursive]
"""
from pathlib import Path
from xml.sax.saxutils import escape as xml_escape
import argparse, os, shutil, subprocess, sys, tempfile

ROOT = Path(__file__).resolve().parents[2]
BASE = ROOT / 'docs/course/deliverables/4-architecture'
SUPPORTED_EXTS = {'.docx', '.pptx'}
FONT_DIRS = [
    '/Applications/LibreOffice.app/Contents/Resources/fonts/truetype',
    str(Path.home() / 'Library/Fonts'), '/Library/Fonts', '/System/Library/Fonts',
    str(Path.home() / '.fonts'), str(Path.home() / '.local/share/fonts'), '/usr/share/fonts',
    'C:/Windows/Fonts',
]


def find_soffice():
    soffice = shutil.which('soffice') or shutil.which('libreoffice')
    if not soffice:
        sys.exit('LibreOffice (soffice) not found')
    return soffice


def collect_sources(paths, recursive=False):
    collected = []
    for raw in paths:
        p = Path(raw).expanduser()
        if not p.exists():
            sys.exit(f'Input path not found: {p}')
        if p.is_file():
            if p.suffix.lower() in SUPPORTED_EXTS and not p.name.startswith('~$'):
                collected.append(p)
        else:
            iterator = p.rglob('*') if recursive else p.glob('*')
            for item in sorted(iterator):
                if item.is_file() and item.suffix.lower() in SUPPORTED_EXTS and not item.name.startswith('~$'):
                    collected.append(item)
    return collected


def convert(soffice, sources, out):
    if not sources:
        return
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        dirs = ''.join(f'  <dir>{xml_escape(d)}</dir>\n' for d in FONT_DIRS if Path(d).exists())
        conf = Path(tmp) / 'fonts.conf'
        conf.write_text('<?xml version="1.0"?>\n<!DOCTYPE fontconfig SYSTEM "fonts.dtd">\n<fontconfig>\n'
                        f'{dirs}  <cachedir>{xml_escape(tmp)}/fc-cache</cachedir>\n</fontconfig>\n', encoding='utf8')
        env = dict(os.environ, FONTCONFIG_FILE=str(conf))
        profile = Path(tmp, 'profile').as_uri()
        subprocess.run([soffice, f'-env:UserInstallation={profile}', '--headless',
                        '--convert-to', 'pdf', '--outdir', str(out), *map(str, sources)],
                       check=True, env=env, stdout=subprocess.DEVNULL)
    missing = [p.stem for p in sources if not (out / (p.stem + '.pdf')).exists()]
    if missing:
        sys.exit(f'PDF not produced: {missing}')


def export_directory(input_dir, out_dir=None, recursive=False, soffice=None):
    input_dir = Path(input_dir)
    out_dir = Path(out_dir) if out_dir is not None else input_dir
    sources = collect_sources([input_dir], recursive=recursive)
    if not sources:
        return []
    convert(soffice or find_soffice(), sources, out_dir)
    return [out_dir / (p.stem + '.pdf') for p in sources]


def main(argv=None):
    parser = argparse.ArgumentParser(description='Export .docx/.pptx files to PDF via headless LibreOffice.')
    parser.add_argument('--in', dest='inputs', nargs='+', help='Input file(s) or directory(ies) containing .docx/.pptx')
    parser.add_argument('--out', dest='out_dir', help='Output directory for generated PDFs')
    parser.add_argument('--recursive', action='store_true', help='Recursively scan input directories')
    args = parser.parse_args(argv)

    soffice = find_soffice()
    if args.inputs:
        sources = collect_sources(args.inputs, recursive=args.recursive)
        if not sources:
            print('No .docx/.pptx files found.')
            return
        if args.out_dir:
            convert(soffice, sources, Path(args.out_dir))
        else:
            by_dir = {}
            for src in sources:
                by_dir.setdefault(src.parent, []).append(src)
            for target_dir, group in sorted(by_dir.items()):
                convert(soffice, group, target_dir)
        print(f'Exported {len(sources)} PDF(s) with LibreOffice')
        return

    jobs = [(sorted((BASE / 'docx').glob('*.docx')) + sorted((BASE / 'pptx').glob('*.pptx')), BASE / 'pdf'),
            (sorted((ROOT / 'docs/course/deliverables/design-input').glob('*.docx')), ROOT / 'docs/course/deliverables/design-input')]
    total = 0
    for sources, out in jobs:
        convert(soffice, sources, out)
        total += len(sources)
    print(f'Exported {total} PDF(s) with LibreOffice')


if __name__ == '__main__':
    main()
