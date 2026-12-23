"""Export architecture Word/PPT snapshots to PDF with headless LibreOffice.

Cross-platform alternative to render_architecture.ps1 (Word/PowerPoint COM, Windows only).
Headless LibreOffice on macOS only scans its bundled fonts, so a temporary fontconfig
file adds the user and system font folders. Microsoft YaHei must be installed
(on macOS it can be copied from Microsoft Word.app/Contents/Resources/DFonts).
"""
from pathlib import Path
import os, shutil, subprocess, sys, tempfile

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / 'docs/course/deliverables/4-architecture'
FONT_DIRS = [
    '/Applications/LibreOffice.app/Contents/Resources/fonts/truetype',
    str(Path.home() / 'Library/Fonts'), '/Library/Fonts', '/System/Library/Fonts',
    str(Path.home() / '.fonts'), str(Path.home() / '.local/share/fonts'), '/usr/share/fonts',
    'C:/Windows/Fonts',
]

def main():
    soffice = shutil.which('soffice') or shutil.which('libreoffice')
    if not soffice:
        sys.exit('LibreOffice (soffice) not found')
    jobs = [(sorted((BASE / 'docx').glob('*.docx')) + sorted((BASE / 'pptx').glob('*.pptx')), BASE / 'pdf'),
            (sorted((ROOT / 'docs/course/deliverables/design-input').glob('*.docx')), ROOT / 'docs/course/deliverables/design-input')]
    for sources, out in jobs:
        convert(soffice, sources, out)
    print('Exported PDFs with LibreOffice')

def convert(soffice, sources, out):
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        dirs = ''.join(f'  <dir>{d}</dir>\n' for d in FONT_DIRS if Path(d).exists())
        conf = Path(tmp) / 'fonts.conf'
        conf.write_text('<?xml version="1.0"?>\n<!DOCTYPE fontconfig SYSTEM "fonts.dtd">\n<fontconfig>\n'
                        f'{dirs}  <cachedir>{tmp}/fc-cache</cachedir>\n</fontconfig>\n', encoding='utf8')
        env = dict(os.environ, FONTCONFIG_FILE=str(conf))
        profile = Path(tmp, 'profile').as_uri()
        subprocess.run([soffice, f'-env:UserInstallation={profile}', '--headless',
                        '--convert-to', 'pdf', '--outdir', str(out), *map(str, sources)],
                       check=True, env=env, stdout=subprocess.DEVNULL)
    missing = [p.stem for p in sources if not (out / (p.stem + '.pdf')).exists()]
    if missing:
        sys.exit(f'PDF not produced: {missing}')

if __name__ == '__main__':
    main()
