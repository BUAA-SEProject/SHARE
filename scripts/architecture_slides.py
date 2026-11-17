"""Draw the architecture presentation from docs/dev/architecture/06-架构设计汇报.md.

Each "## NN 标题" section becomes one slide; text after "讲稿" goes to the speaker notes.
Page content blocks:
  plain paragraphs        -> bullet cards
  Markdown table          -> native table
  ![alt](path)            -> picture scaled to the free area
  ```cards  大字 | 说明    -> 2x2 metric cards
  ```layers 层名 | a · b   -> stacked layers; a line starting with "↓" labels the gap
  ```zones  区名 | a · b   -> side-by-side zones; "→" labels the gap, "注：" adds a footnote
  ```flow   A → B → C     -> horizontal flow of boxes
All shapes are native PowerPoint objects so text stays readable when projected.
"""
from pathlib import Path
import math, re
from pptx import Presentation
from pptx.util import Inches, Pt
from pptx.dml.color import RGBColor
from pptx.enum.shapes import MSO_SHAPE, MSO_CONNECTOR
from pptx.enum.text import PP_ALIGN, MSO_ANCHOR
from pptx.oxml.ns import qn
from pptx.oxml.xmlchemy import OxmlElement
from PIL import Image

# Plain palette: black-grey text on white, one muted navy for emphasis.
INK, PAPER, ACCENT, SOFT, LINE, WHITE, ROW = '262626', 'FFFFFF', '2F4A68', 'F1F3F5', '7F8894', 'FFFFFF', 'F7F8F9'
BORDER = 'C9CED6'
FONT = 'Microsoft YaHei'
W, H = 13.333, 7.5
X0, X1, Y0, Y1 = .75, 12.58, 1.5, 6.7


def rgb(c): return RGBColor.from_string(c)


def style_runs(p, size, color, bold=False):
    p.font.name = FONT; p.font.size = Pt(size); p.font.bold = bold; p.font.color.rgb = rgb(color)
    for run in p.runs:
        rpr = run._r.get_or_add_rPr()
        for tag in ('a:ea', 'a:cs'):
            el = rpr.find(qn(tag))
            if el is None: el = OxmlElement(tag); rpr.append(el)
            el.set('typeface', FONT)


def fill_text(tf, s, size, color, bold=False, align=None, anchor=None, spacing=6):
    tf.word_wrap = True
    tf.margin_left = tf.margin_right = Inches(.08); tf.margin_top = tf.margin_bottom = Inches(.04)
    if anchor: tf.vertical_anchor = anchor
    for i, line in enumerate(s.split('\n')):
        p = tf.paragraphs[0] if i == 0 else tf.add_paragraph()
        p.text = line; p.space_after = Pt(spacing)
        if align: p.alignment = align
        style_runs(p, size, color, bold)


def text(slide, s, x, y, w, h, size=22, color=INK, bold=False, align=None, anchor=None):
    box = slide.shapes.add_textbox(Inches(x), Inches(y), Inches(w), Inches(h))
    fill_text(box.text_frame, s, size, color, bold, align, anchor)
    return box


def box(slide, s, x, y, w, h, fill=SOFT, color=INK, size=18, bold=False, line=None, shape=MSO_SHAPE.ROUNDED_RECTANGLE):
    sh = slide.shapes.add_shape(shape, Inches(x), Inches(y), Inches(w), Inches(h))
    if shape == MSO_SHAPE.ROUNDED_RECTANGLE: sh.adjustments[0] = .06
    if fill: sh.fill.solid(); sh.fill.fore_color.rgb = rgb(fill)
    else: sh.fill.background()
    if line: sh.line.color.rgb = rgb(line); sh.line.width = Pt(1.5)
    else: sh.line.fill.background()
    style = sh._element.find(qn('p:style'))
    if style is not None: sh._element.remove(style)  # drop theme shadow and effects
    main, _, sub = s.partition('（')
    fill_text(sh.text_frame, main.strip(), size, color, bold, PP_ALIGN.CENTER, MSO_ANCHOR.MIDDLE, 0)
    if sub:  # parenthetical goes on its own smaller line
        q = sh.text_frame.add_paragraph(); q.text = sub.rstrip('）'); q.alignment = PP_ALIGN.CENTER
        style_runs(q, size - 3, color if fill not in (SOFT, WHITE, None) else LINE)
    return sh


def plain_line(slide, x1, y1, x2, y2, color, width):
    c = slide.shapes.add_connector(MSO_CONNECTOR.STRAIGHT, Inches(x1), Inches(y1), Inches(x2), Inches(y2))
    style = c._element.find(qn('p:style'))
    if style is not None: c._element.remove(style)  # no theme shadow
    c.line.color.rgb = rgb(color); c.line.width = Pt(width)
    return c


def arrow(slide, x1, y1, x2, y2, color=LINE):
    c = plain_line(slide, x1, y1, x2, y2, color, 2.25)
    end = OxmlElement('a:tailEnd'); end.set('type', 'triangle'); end.set('w', 'med'); end.set('len', 'med')
    c.line._get_or_add_ln().append(end)


def split_items(s): return [x.strip() for x in s.split('·')]


def text_lines(s, width, size):
    """Rough line count for mixed CJK/Latin text at a given width (inches) and size (pt)."""
    units = sum(1 if ord(ch) > 0x2E80 else .55 for ch in s)
    per_line = max(1, width * 72 / size * .96)
    return max(1, math.ceil(units / per_line))


# ---------- blocks ----------

def draw_cards(slide, lines, x, y, w, h):
    rows = [l.split('|', 1) for l in lines]
    cols = 2; n = len(rows); r = math.ceil(n / cols); gap = .3
    cw = (w - gap) / cols; ch = (h - gap * (r - 1)) / r
    for k, (big, desc) in enumerate(rows):
        cx = x + (k % cols) * (cw + gap); cy = y + (k // cols) * (ch + gap)
        box(slide, '', cx, cy, cw, ch, WHITE, line=BORDER)
        text(slide, big.strip(), cx + .3, cy + .22, cw - .55, .8, 36, ACCENT, True)
        text(slide, desc.strip(), cx + .3, cy + 1.05, cw - .5, ch - 1.2, 20, INK)


def draw_layers(slide, lines, x, y, w, h):
    rows, gaps = [], []
    for l in lines:
        if l.startswith('↓'): gaps.append((len(rows), l[1:].strip()))
        else: rows.append(l.split('|', 1))
    gap = .5; rh = (h - gap * (len(rows) - 1)) / len(rows); lw = 2.4
    labels = dict(gaps)
    for i, (name, items) in enumerate(rows):
        ry = y + i * (rh + gap)
        box(slide, name.strip(), x, ry, lw, rh, ACCENT, WHITE, 17, True)
        items = split_items(items); iw = (w - lw - .2 - .15 * (len(items) - 1)) / len(items)
        for j, it in enumerate(items):
            box(slide, it, x + lw + .2 + j * (iw + .15), ry, iw, rh, SOFT, INK, 17 if len(items) < 5 else 16, line=BORDER)
        if i + 1 < len(rows):
            ax = x + lw + .2 + (w - lw - .2) / 2
            arrow(slide, ax, ry + rh + .04, ax, ry + rh + gap - .04)
            if labels.get(i + 1):
                text(slide, labels[i + 1], ax + .15, ry + rh + .02, 5, gap - .04, 14, LINE, anchor=MSO_ANCHOR.MIDDLE)


def draw_zones(slide, lines, x, y, w, h):
    zones, gaps, note = [], {}, ''
    for l in lines:
        if l[0] in '→←': gaps[len(zones)] = (l[0], l[1:].strip())
        elif l.startswith('注：'): note = l[2:].strip()
        else: zones.append(l.split('|', 1))
    if note: h -= .75
    many = len(zones) > 3
    gap = .85 if many else 1.15; zw = (w - gap * (len(zones) - 1)) / len(zones); fs = 15 if many else 17
    for i, (name, items) in enumerate(zones):
        zx = x + i * (zw + gap)
        box(slide, '', zx, y, zw, h, None, line=BORDER)
        text(slide, name.strip(), zx + .05, y + .08, zw - .1, .5, fs + 1, INK, True, PP_ALIGN.CENTER)
        items = split_items(items); top = y + .65; pad = .12 if many else .2
        ih = min(.95, (h - .8 - .14 * (len(items) - 1)) / len(items))
        for j, it in enumerate(items):
            box(slide, it, zx + pad, top + j * (ih + .14), zw - 2 * pad, ih, SOFT, INK, fs, line=BORDER)
        if i + 1 < len(zones):
            ay = y + h / 2; d, label = gaps.get(i + 1, ('→', ''))
            x1, x2 = zx + zw + .05, zx + zw + gap - .05
            arrow(slide, *((x1, ay, x2, ay) if d == '→' else (x2, ay, x1, ay)))
            if label:
                text(slide, label, zx + zw - .05, ay - 1.05, gap + .1, .95, 12, LINE, align=PP_ALIGN.CENTER, anchor=MSO_ANCHOR.BOTTOM)
    if note:
        text(slide, note, x, y + h + .15, w, .6, 16, LINE)


def draw_flow(slide, lines, x, y, w, h):
    steps = [s.strip() for s in ' '.join(lines).split('→')]
    gap = .5; bw = (w - gap * (len(steps) - 1)) / len(steps)
    for i, s in enumerate(steps):
        bx = x + i * (bw + gap)
        box(slide, s, bx, y, bw, h, SOFT, INK, 17, line=BORDER)
        if i + 1 < len(steps): arrow(slide, bx + bw + .05, y + h / 2, bx + bw + gap - .05, y + h / 2)


def draw_table(slide, rows, x, y, w, h, size=None):
    nr, nc = len(rows), len(rows[0])
    size = size or (19 if nr * nc <= 18 else 17 if nr * nc <= 40 else 15)
    weights = [max(sum(1 if ord(ch) > 0x2E80 else .55 for ch in r[c]) for r in rows) + 5 for c in range(nc)]
    widths = [w * k / sum(weights) for k in weights]
    heights = [max(text_lines(r[c], widths[c] - .2, size) for c in range(nc)) * .4 + .3 for r in rows]
    scale = min(1.35, h * .92 / sum(heights))
    gf = slide.shapes.add_table(nr, nc, Inches(x), Inches(y), Inches(w), Inches(sum(heights) * scale))
    t = gf.table
    tbl_pr = gf._element.graphic.graphicData.tbl.tblPr
    style = tbl_pr.find(qn('a:tableStyleId'))
    if style is None: style = OxmlElement('a:tableStyleId'); tbl_pr.append(style)
    style.text = '{5940675A-B579-460E-94D1-54222C63F5DA}'  # "No Style, Table Grid": no theme colours
    for c, cw in enumerate(widths): t.columns[c].width = Inches(cw)
    for r in range(nr):
        t.rows[r].height = Inches(heights[r] * scale)
        for c in range(nc):
            cell = t.cell(r, c); head = r == 0
            cell.fill.solid(); cell.fill.fore_color.rgb = rgb(ACCENT if head else (WHITE if r % 2 else ROW))
            cell.margin_left = cell.margin_right = Inches(.1); cell.margin_top = cell.margin_bottom = Inches(.05)
            cell.vertical_anchor = MSO_ANCHOR.MIDDLE
            fill_text(cell.text_frame, rows[r][c], size, WHITE if head else INK, head or c == 0, spacing=0)
    return sum(heights) * scale


def draw_bullets(slide, paras, x, y, w, h, fg, size=22):
    """Plain list: the lead phrase before "：" is highlighted, items are separated by hairlines."""
    need = [text_lines(p, w, size) * size / 50 + .3 for p in paras]
    scale = min(1, h / sum(need))
    for k, (para, n) in enumerate(zip(paras, need)):
        ph = n * scale
        if k:
            plain_line(slide, x, y, x + w, y, BORDER, .75)
        tb = slide.shapes.add_textbox(Inches(x), Inches(y), Inches(w), Inches(ph))
        tf = tb.text_frame; tf.word_wrap = True; tf.vertical_anchor = MSO_ANCHOR.MIDDLE
        tf.margin_left = tf.margin_right = Inches(.02)
        lead, sep, rest = para.partition('：')
        if not sep or len(lead) > 8: lead, rest = '', para
        p = tf.paragraphs[0]
        for part, color, bold in ((lead + sep, ACCENT, True), (rest, fg, False)):
            if not part: continue
            r = p.add_run(); r.text = part; r.font.name = FONT; r.font.size = Pt(size); r.font.bold = bold; r.font.color.rgb = rgb(color)
            rpr = r._r.get_or_add_rPr()
            for tag in ('a:ea', 'a:cs'):
                el = OxmlElement(tag); el.set('typeface', FONT); rpr.append(el)
        y += ph


def parse_blocks(main):
    parts = re.split(r'```(\w+)\n(.*?)\n```', main, flags=re.S)
    blocks = []
    for k in range(0, len(parts), 3):
        for chunk in [c.strip() for c in parts[k].split('\n\n') if c.strip()]:
            if chunk.startswith('|'):
                rows = [[c.strip() for c in l.strip().strip('|').split('|')] for l in chunk.splitlines()]
                blocks.append(('table', [r for r in rows if not all(set(c) <= set('-: ') and c for c in r)]))
            elif m := re.fullmatch(r'!\[.*?\]\((.*?)\)', chunk):
                blocks.append(('image', m[1].strip('< >')))
            elif blocks and blocks[-1][0] == 'bullets':
                blocks[-1][1].append(chunk)
            else:
                blocks.append(('bullets', [chunk]))
        if k + 2 < len(parts):
            blocks.append((parts[k + 1], [l.strip() for l in parts[k + 2].splitlines() if l.strip()]))
    return blocks


def build_slides(source: Path, dest: Path):
    prs = Presentation(); prs.slide_width = Inches(W); prs.slide_height = Inches(H)
    sections = re.split(r'\n## ', source.read_text(encoding='utf8'))[1:]
    total = len(sections)
    for i, section in enumerate(sections):
        title, body = section.split('\n', 1); main, note = body.split('讲稿', 1)
        slide = prs.slides.add_slide(prs.slide_layouts[6])
        fg = INK
        slide.background.fill.solid(); slide.background.fill.fore_color.rgb = rgb(PAPER)
        text(slide, 'SHARE  ·  架构设计', X0, 6.98, 6, .3, 11, fg)
        text(slide, f'{i + 1:02} / {total}', X1 - 2, 6.98, 2, .3, 11, fg, align=PP_ALIGN.RIGHT)
        slide.notes_slide.notes_text_frame.text = '讲稿' + note.strip()
        if i == 0:
            paras = [p.strip() for p in main.strip().split('\n\n') if p.strip()]
            text(slide, title[3:], X0, 1.7, 11.8, 1.1, 44, ACCENT, True)
            plain_line(slide, X0, 2.98, X1, 2.98, BORDER, 1)
            text(slide, paras[0], X0, 3.2, 11.8, .7, 28, INK)
            text(slide, '\n'.join(paras[1:]), X0, 4.2, 11.8, 2.4, 18, LINE)
            continue
        text(slide, title[3:], X0, .5, 11.8, .8, 30, fg, True)
        plain_line(slide, X0, 1.25, X1, 1.25, BORDER, .75)
        blocks = parse_blocks(main)
        y = Y0
        for n, (kind, data) in enumerate(blocks):
            last = n == len(blocks) - 1
            trailing = [t for k, d in blocks[n + 1:] if k == 'bullets' for t in d]
            room = Y1 - y - (sum(text_lines(t, X1 - X0, 20) * .4 + .3 for t in trailing) + .3 if trailing else 0)
            if kind == 'flow':
                draw_flow(slide, data, X0, y, X1 - X0, 1.45); y += 1.85; continue
            if kind == 'bullets':
                draw_bullets(slide, data, X0, y, X1 - X0, Y1 - y, fg, 22 if n == 0 else 20); y = Y1; continue
            if kind == 'table': used = draw_table(slide, data, X0, y, X1 - X0, room)
            elif kind == 'cards': draw_cards(slide, data, X0, y, X1 - X0, room)
            elif kind == 'layers': draw_layers(slide, data, X0, y, X1 - X0, room)
            elif kind == 'zones': draw_zones(slide, data, X0, y, X1 - X0, room)
            elif kind == 'image':
                img = source.parent / data; iw, ih = Image.open(img).size
                s = min((X1 - X0) / iw, room / ih)
                slide.shapes.add_picture(str(img), Inches((W - iw * s) / 2), Inches(y), Inches(iw * s), Inches(ih * s))
            else:
                raise ValueError(f'unknown block {kind} in slide {i + 1}')
            y = y + (used if kind == 'table' else room) + .25
    dest.parent.mkdir(parents=True, exist_ok=True); prs.save(dest)
    return total
