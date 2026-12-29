#!/usr/bin/env python3
"""Compare where we put random boxes with where Chrome puts them.

    scripts/check-chrome.py [cases] [seed]

SHOW says how many different ones to show (5). Those are first made smaller for a while,
as long as they still differ.

Needs Chrome or Chromium, or CHROME set to one, so CI does not run it. Every case is a
few boxes inside each other in a window of its own size. A third of them have text, and
a third have flexboxes. Half as many again have grids, and as many tables. The same seed gives the same cases. Chrome only opens a file written here, with an empty
profile and no network, and has the font that comes with our browser.
"""
import base64
import html
import json
import os
import random
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CASES, SEED = 2000, 1
# Both use 1/64 of a pixel, but Chrome cuts off where we round, and percentages and
# ratios of that make it more.
CLOSE = 0.3
# On Linux, Chrome takes a pixel from the ascent for the descent in some sizes of a font.
# In these of Noto Sans it does not.
TEXT_SIZES = ["17px", "27px"]

LENGTHS = ["0", "5px", "10px", "17px", "40px", "120px", "300px", "10%", "50%", "100%", "150%",
           "calc(50% - 20px)"]
MARGINS = ["0", "5px", "10px", "23px", "40px", "-5px", "-15px", "-30px", "10%", "auto"]
INSETS = ["0", "10px", "-15px", "40px", "10%", "50%", "auto"]
SIZES = LENGTHS + ["auto", "auto", "auto", "min-content", "max-content", "fit-content"]
PROPERTIES = {
    "width": SIZES,
    "height": SIZES,
    "min-width": LENGTHS + ["auto", "min-content", "max-content"],
    "max-width": LENGTHS + ["none", "min-content", "max-content"],
    "min-height": LENGTHS + ["auto"],
    "max-height": LENGTHS + ["none"],
    "margin-top": MARGINS, "margin-bottom": MARGINS,
    "margin-left": MARGINS, "margin-right": MARGINS,
    "padding-top": ["0", "3px", "10px", "5%"], "padding-bottom": ["0", "3px", "10px", "5%"],
    "padding-left": ["0", "3px", "10px", "5%"], "padding-right": ["0", "3px", "10px", "5%"],
    "border-top": ["2px solid"], "border-bottom": ["2px solid"], "border-left": ["7px solid"],
    "box-sizing": ["border-box"],
    "overflow": ["hidden", "clip"],
    "display": ["flow-root", "none", "contents", "block"],
    "float": ["left", "left", "right"],
    "clear": ["left", "right", "both", "both"],
    "direction": ["rtl", "ltr"],
    "aspect-ratio": ["1", "2/1", "1/3", "auto 1/2"],
    "justify-self": ["center", "end", "safe end", "left", "self-start", "stretch", "normal"],
    "justify-items": ["center", "right", "start"],
    "position": ["relative", "relative", "absolute", "absolute", "absolute", "fixed"],
    "top": INSETS, "bottom": INSETS, "left": INSETS, "right": INSETS,
}
# Margins matter most here, sizes next.
WEIGHTS = [8 if name.startswith("margin") else 4 if "height" in name or "width" in name
           else 5 if name in ("float", "clear", "position") else 2
           for name in PROPERTIES]


FLEXBOX = {
    "flex-direction": ["row", "row-reverse", "column", "column", "column-reverse"],
    "flex-wrap": ["wrap", "wrap", "wrap-reverse"],
    "justify-content": ["center", "end", "flex-end", "left", "right", "space-between",
                        "space-around", "space-evenly", "safe center"],
    "align-items": ["center", "end", "flex-end", "start", "flex-start", "baseline",
                    "last baseline", "self-end", "safe end"],
    "align-content": ["center", "end", "flex-start", "space-between", "space-around",
                      "space-evenly", "stretch"],
    "row-gap": ["5px", "10%"], "column-gap": ["7px", "5%"],
}
FLEX_ITEM = {
    "flex-grow": ["1", "1", "2", "0.3"], "flex-shrink": ["0", "0", "3", "0.5"],
    "flex-basis": ["0", "50px", "200px", "30%", "content", "auto", "min-content"],
    "align-self": ["center", "end", "flex-start", "stretch", "baseline", "self-start"],
    "order": ["1", "-1"],
}

TRACKS = ["40px", "100px", "auto", "auto", "1fr", "2fr", "0.3fr", "min-content", "max-content",
          "20%", "minmax(0,1fr)", "minmax(20px,auto)", "minmax(auto,60px)",
          "minmax(min-content,2fr)", "fit-content(50px)", "[a]", "[b]", "repeat(2,[a] 30px)",
          "repeat(2,auto)"]
REPEATS = ["repeat(auto-fill,50px)", "repeat(auto-fit,70px)", "repeat(auto-fit,minmax(90px,1fr))"]
GRID = {
    "grid-auto-rows": ["30px", "1fr", "20px auto", "10%"],
    "grid-auto-columns": ["30px", "1fr", "min-content", "20px auto"],
    "grid-auto-flow": ["column", "dense", "column dense"],
    "grid-template-areas": ["'a b' 'a c'", "'. b b' 'a . c'"],
    "justify-content": ["center", "end", "left", "right", "space-between", "space-around",
                        "space-evenly", "safe center", "start"],
    "align-content": ["center", "end", "start", "space-between", "space-around", "space-evenly"],
    "justify-items": ["center", "end", "start", "stretch", "self-end", "left", "right"],
    "align-items": ["center", "end", "start", "stretch", "baseline", "last baseline"],
    "row-gap": ["5px", "10%"], "column-gap": ["7px", "5%"],
}
EDGES = ["1", "2", "3", "-1", "-2", "span 2", "span 3", "a", "b", "c", "2 a", "span b", "auto"]
GRID_ITEM = {
    "grid-row-start": EDGES, "grid-row-end": EDGES,
    "grid-column-start": EDGES, "grid-column-end": EDGES,
    "justify-self": ["center", "end", "start", "stretch", "self-start", "left", "right"],
    "align-self": ["center", "end", "start", "stretch", "baseline", "last baseline"],
    "order": ["1", "-1"],
}

TABLE = {
    "width": ["200px", "50%", "100%", "20px", "300px"], "height": ["150px", "300px"],
    "min-width": ["150px"], "max-width": ["60px"],
    "table-layout": ["fixed"], "border-collapse": ["collapse", "collapse"],
    "border-spacing": ["0", "5px", "10px 3px"], "border": ["2px solid", "6px solid"],
    "padding": ["5px"], "direction": ["rtl"], "display": ["inline-table"],
    "float": ["left"], "margin-left": ["auto", "20px"], "box-sizing": ["content-box"],
}
ROW = {"height": ["40px", "10px", "30%"], "position": ["relative"], "top": ["3px"],
       "border": ["4px solid"], "display": ["none"]}
COLUMN = {"width": ["50px", "20%", "100px"], "border": ["8px solid"]}
CELL = {
    "width": ["50px", "100px", "20%", "50%", "10px"], "height": ["50px", "20px", "40%"],
    "min-width": ["60px"], "max-width": ["40px"],
    "padding": ["0", "0 10px", "5px 0"], "border": ["1px solid", "4px solid", "10px solid"],
    "border-left": ["7px solid", "hidden"], "border-top": ["3px solid", "hidden"],
    "vertical-align": ["top", "bottom", "middle", "baseline"], "position": ["relative"],
    "box-sizing": ["border-box"],
}

WORDS = ("a I to of the and word there letters something, beside- floating "
         "incomprehensibilities AV. (we) 1,000").split()
INLINE = {
    "margin-left": ["5px", "-5px", "20px"], "margin-right": ["5px", "20px"],
    "padding-left": ["3px", "30px"], "padding-right": ["3px", "10px"],
    "padding-top": ["4px"], "border-left": ["2px solid"], "border-right": ["7px solid"],
    "font-size": TEXT_SIZES,
    "line-height": ["10px", "40px", "2"],
    "vertical-align": ["super", "sub", "middle", "top", "bottom", "text-top", "text-bottom",
                       "5px", "-10px", "50%"],
    "letter-spacing": ["2px", "-1px"],
    "position": ["relative", "relative", "absolute"],
    "direction": ["rtl", "ltr"],
    "unicode-bidi": ["isolate", "embed", "bidi-override", "isolate-override", "plaintext"],
    "top": ["5px", "auto"], "left": ["5px", "50%"], "right": ["0"],
}
IN_BLOCK = {
    "text-align": ["left", "right", "center", "justify", "end"],
    "text-align-last": ["left", "right", "center", "justify", "end", "start"],
    "text-indent": ["20px", "-10px", "10%"],
    "line-height": ["10px", "30px", "1.5", "normal"],
    "font-size": TEXT_SIZES,
    "white-space": ["nowrap", "pre", "pre-wrap", "pre-line"],
    "overflow-wrap": ["anywhere", "break-word"],
    "word-break": ["break-all"],
}


def some(rng, properties, count):
    chosen = rng.sample(sorted(properties), rng.randrange(count))
    return [f"{p}:{rng.choice(properties[p])}" for p in sorted(chosen)]


def line(rng, ids, depth=0):
    """Text, with other things in it."""
    out = []
    for _ in range(rng.randrange(1, 6)):
        kind = rng.random()
        if kind < 0.5 or depth > 2:
            words = " ".join(rng.choices(WORDS, k=rng.randrange(1, 12)))
            out.append(rng.choice(["", " "]) + words + rng.choice(["", " ", "\n"]))
        elif kind < 0.55:
            out.append("<br>")
        elif kind < 0.8:
            style = ";".join(some(rng, INLINE, 3))
            inside = line(rng, ids, depth + 1) if rng.random() < 0.9 else ""
            out.append(f'<span id=b{next(ids)} style="{style}">{inside}</span>')
        else:
            how = rng.choice(["display:inline-block", "float:left", "float:right"])
            style = ";".join([how, *some(rng, PROPERTIES | INLINE, 3)])
            style = re.sub(r"(;display|;float|;clear|;aspect-ratio):[^;]*", "", style)
            inside = line(rng, ids, depth + 2) if rng.random() < 0.6 else ""
            out.append(f'<div id=b{next(ids)} style="{style}">{inside}</div>')
    return "".join(out)


def grid(rng):
    styles = ["display:grid", *some(rng, GRID, 5)]
    for direction in ("columns", "rows"):
        tracks = rng.choices(TRACKS, k=rng.randrange(4))
        if rng.random() < 0.15:
            tracks = [*(t for t in tracks if "px" in t or "[" in t), rng.choice(REPEATS)]
        if tracks:
            styles.append(f"grid-template-{direction}:{' '.join(tracks)}")
    return styles


def table(rng, ids, depth=0):
    """A table, with texts, blocks and other tables in its cells."""
    def tag(name, properties, count, more=""):
        style = ";".join(some(rng, properties, count))
        return f'<{name} id=b{next(ids)}{more} style="{style}">'

    def cell():
        spans = "".join(f" {name}={rng.choice([2, 2, 3])}" for name in ("colspan", "rowspan")
                        if rng.random() < 0.15)
        kind = rng.random()
        if kind < 0.1 and depth < 1:
            inside = table(rng, ids, depth + 1)
        elif kind < 0.4:
            size = f"width:{rng.choice([10, 40, 90])}px;height:{rng.choice([5, 20, 60])}px"
            inside = f'<div id=b{next(ids)} style="{size}"></div>'
        else:
            inside = " ".join(rng.choices(WORDS, k=rng.randrange(6)))
        return f"{tag('td', CELL, 4, spans)}{inside}</td>"

    out = [tag("table", TABLE, 5)]
    if rng.random() < 0.15:
        side = {"caption-side": ["bottom"], "margin": ["5px"], "width": ["150px"]}
        out.append(f"{tag('caption', side, 3)}{' '.join(rng.choices(WORDS, k=3))}</caption>")
    if rng.random() < 0.1:
        columns = "".join(tag("col", COLUMN, 3) for _ in range(rng.randrange(1, 4)))
        out.append(f"{tag('colgroup', COLUMN, 2)}{columns}</colgroup>")
    for _ in range(rng.choice([1, 1, 2])):
        name = rng.choice(["tbody", "tbody", "tbody", "thead", "tfoot"])
        out.append(tag(name, ROW, 2))
        for _ in range(rng.randrange(1, 4)):
            out.append(f"{tag('tr', ROW, 3)}{''.join(cell() for _ in range(rng.randrange(1, 4)))}</tr>")
        out.append(f"</{name}>")
    return "".join(out) + "</table>"


def boxes(rng, ids, depth, kind, is_item=False):
    out = []
    for _ in range(rng.choice([1, 1, 2, 3]) if depth else 3):
        name = f"b{next(ids)}"
        chosen = set(rng.choices(list(PROPERTIES), WEIGHTS, k=rng.randrange(5)))
        styles = [f"{p}:{rng.choice(PROPERTIES[p])}" for p in sorted(chosen)]
        if is_item:
            styles += some(rng, GRID_ITEM if kind == "grids" else FLEX_ITEM, 4)
        is_flexbox = kind == "flexboxes" and rng.random() < 0.5
        if is_flexbox:
            styles = [s for s in styles if not s.startswith("display")]
            styles += ["display:flex", *some(rng, FLEXBOX, 5)]
        is_grid = kind == "grids" and rng.random() < 0.5
        if is_grid:
            styles = [s for s in styles if not s.startswith("display")] + grid(rng)
        style = ";".join(styles)
        if kind == "text" and rng.random() < 0.5:
            style = ";".join([*filter(None, [style]), *some(rng, IN_BLOCK, 3)])
            out.append(f'<div id={name} style="{style}">{line(rng, ids)}</div>')
            continue
        if rng.random() < 0.08:
            size = f"width={rng.choice([10, 60, 200])} height={rng.choice([10, 50])}"
            out.append(f'<canvas id={name} {size} style="display:block;{style}"></canvas>')
            continue
        goes_on = depth < 4 and rng.random() < (0.9 if is_flexbox or is_grid else 0.6)
        inside = boxes(rng, ids, depth + 1, kind, is_flexbox or is_grid) if goes_on else ""
        out.append(f'<div id={name} style="{style}">{inside}</div>')
    return "".join(out)


def make(rng, kind=None):
    body = f"margin:{rng.choice([0, 8])}px"
    if rng.random() < 0.3:
        body += ";height:100%"
    page = rng.choice(["", "", "height:100%", "direction:rtl"])
    kind = kind or rng.choice(KINDS)
    if kind in ("text", "tables"):
        page = f"{page + ';' if page else ''}{TEXT}"
    inside = table(rng, iter(range(1000))) if kind == "tables" else boxes(rng, iter(range(1000)), 0, kind)
    return (f'<!DOCTYPE html><html style="{page}"><body id=body style="{body}">'
            f"{inside}</body></html>")


TEXT = "font:17px/24px noto"
KINDS = ["blocks", "text", "flexboxes"]


def kind_of(page):
    if "<table" in page:
        return "tables"
    if "display:grid" in page:
        return "grids"
    return "text" if TEXT in page else "flexboxes" if "display:flex" in page else "blocks"


def fonts():
    """The folder of the fonts that come with our browser, where Cargo has them."""
    out = subprocess.run(["cargo", "metadata", "--format-version=1", "--locked"], cwd=ROOT,
                         check=True, stdout=subprocess.PIPE).stdout
    found = [p for p in json.loads(out)["packages"] if p["name"] == "otf-fonts-bundled"]
    return Path(found[0]["manifest_path"]).parent / "fonts"


def with_metrics(font, ascent, descent):
    """A font with other metrics, in parts of its em. Browsers do not look at checksums."""
    font = bytearray(font)
    tables = {}
    for at in range(12, 12 + 16 * struct.unpack_from(">H", font, 4)[0], 16):
        tables[bytes(font[at:at + 4])] = struct.unpack_from(">I", font, at + 8)[0]
    em = struct.unpack_from(">H", font, tables[b"head"] + 18)[0]
    up, down = round(ascent * em), round(descent * em)
    struct.pack_into(">hhh", font, tables[b"hhea"] + 4, up, -down, 0)
    struct.pack_into(">hhhHH", font, tables[b"OS/2"] + 68, up, -down, 0, up, down)
    return bytes(font)


def ours(pages):
    out = subprocess.run(
        ["cargo", "run", "-q", "--release", "--locked", "-p", "otf-browser-page",
         "--example", "positions"],
        cwd=ROOT, check=True,
        input="\n".join([f"font noto {FONT.hex()}", *(p.encode().hex() for p in pages)]).encode(),
        stdout=subprocess.PIPE).stdout.decode()
    return [read(line) for line in out.splitlines()]


def read(line):
    found = {}
    for item in filter(None, line.split(";")):
        name, *place = item.split(" ")
        found[name] = tuple(map(float, place))
    return found


SCRIPT = """
const out = [];
const frames = [...document.querySelectorAll('iframe')];
await Promise.all(frames.map(async (frame) => {
  const inside = frame.contentDocument;
  if (!inside.documentElement.style.fontFamily) return;
  const face = new frame.contentWindow.FontFace('noto', bytes);
  inside.fonts.add(await face.load());
  // An inline box that shows nothing has no place of its own in Chrome, only that of what
  // is in it.
  const style = inside.createElement('style');
  style.textContent = 'span { background: red }';
  inside.head.append(style);
  // Exact widths of letters, as in print.
  inside.documentElement.style.textRendering = 'geometricPrecision';
}));
for (const frame of document.querySelectorAll('iframe')) {
  const found = [];
  for (const e of frame.contentDocument.querySelectorAll('[id]')) {
    if (!e.getClientRects().length) continue;
    // getBoundingClientRect() leaves out the parts without a width.
    let all = [...e.getClientRects()];
    // The blocks in an inline box are not its own.
    if (e.tagName == 'SPAN') {
      const same = (a, b) => a.x == b.x && a.y == b.y && a.width == b.width && a.height == b.height;
      const blocks = [...e.querySelectorAll('div')].map((b) => b.getBoundingClientRect());
      const own = all.filter((r) => !blocks.some((b) => same(b, r)));
      if (own.length) all = own;
    }
    // After a last line break, Chrome has one more that is nothing.
    if (all.some((r) => r.width || r.height)) all = all.filter((r) => r.width || r.height);
    const x = Math.min(...all.map((r) => r.left)), y = Math.min(...all.map((r) => r.top));
    const right = Math.max(...all.map((r) => r.right));
    const bottom = Math.max(...all.map((r) => r.bottom));
    found.push([e.id, x, y, right - x, bottom - y].join(' '));
    // The window has the `overflow` of the body.
    const how = frame.contentWindow.getComputedStyle(e).overflowX;
    if (e.id != 'body' && how != 'visible' && how != 'clip' && e.tagName != 'CANVAS'
        && e.clientWidth && e.clientHeight)
      found.push([e.id + '-inside', 0, 0, e.scrollWidth, e.scrollHeight].join(' '));
  }
  out.push(found.join(';'));
}
document.body.innerHTML = '';
const pre = document.createElement('pre');
pre.textContent = out.join('\\n');
document.body.append(pre);
"""


def chrome(program, pages):
    """Where Chrome puts everything. It does not take too many pages at once."""
    return [place for at in range(0, len(pages), 400)
            for place in some_in_chrome(program, pages[at:at + 400])]


def some_in_chrome(program, pages):
    data = base64.b64encode(FONT).decode()
    frames = "".join(
        f'<iframe style="width:800px;height:600px;border:0" srcdoc="{html.escape(p)}"></iframe>'
        for p in pages)
    page = (f"<!DOCTYPE html><body>{frames}<script>const bytes = "
            f"Uint8Array.from(atob('{data}'), (c) => c.charCodeAt(0));"
            f"addEventListener('load', async () => {{{SCRIPT}}})</script>")
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / "cases.html"
        path.write_text(page, encoding="utf-8")
        out = subprocess.run(
            [program, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run",
             "--disable-background-networking", "--disable-component-update",
             "--host-resolver-rules=MAP * ~NOTFOUND", f"--user-data-dir={folder}/profile",
             "--virtual-time-budget=60000", "--dump-dom", path.as_uri()],
            check=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=100,
        ).stdout.decode()
    text = re.search(r"<pre>(.*?)</pre>", out, re.S)
    if not text:
        sys.exit("Chrome gave no answer")
    return [read(html.unescape(line)) for line in text[1].split("\n")]


def differs(page, a, b):
    # Scripts only get whole pixels for these, and none for boxes without a size.
    a = {name: place for name, place in a.items() if "-inside" not in name or name in b}
    # An empty inline element has a place in Chrome for scripts, but often no size.
    if TEXT in page:
        b = {name: place for name, place in b.items() if any(place[2:])}
        a = {name: place for name, place in a.items() if name in b or place[2] and place[3]}
    return a.keys() != b.keys() or any(
        abs(x - y) > (1.5 if "-inside" in name else CLOSE) for name in a for x, y in zip(a[name], b[name]))


def smaller(page):
    """The page without one box, without the box around others, or without a property."""
    out = []
    for tag in re.finditer(r"<(div|canvas|span|table|caption|colgroup|tbody|thead|tfoot|tr|td|col) id=b\d+ [^>]*>", page):
        if tag[1] == "col":
            out.append(page[:tag.start()] + page[tag.end():])
            continue
        depth, end = 0, tag.end()
        for other in re.finditer(r"<(/?)(?:div|canvas|span|table|caption|colgroup|tbody|thead|tfoot|tr|td)[ >]", page[tag.start():]):
            depth += -1 if other[1] else 1
            if not depth:
                end = tag.start() + other.start()
                break
        close = page.index(">", end) + 1
        out.append(page[:tag.start()] + page[close:])
        out.append(page[:tag.start()] + page[tag.end():end] + page[close:])
    for style in re.finditer(r'style="([^"]+)"', page):
        parts = [part for part in style[1].split(";") if part]
        for i in range(len(parts)):
            if parts[i] in ("display:block", TEXT):
                continue
            rest = ";".join(parts[:i] + parts[i + 1:])
            out.append(page[:style.start(1)] + rest + page[style.end(1):])
    for word in re.finditer(r"(?<=[>\s])([^\s<>=\";]+\s?)(?=[^<>]*<)|<br>", page):
        out.append(page[:word.start()] + page[word.end():])
    # Browsers do not agree about tables without cells.
    return [page for page in out if "<table" not in page or "<td" in page]


def reduced(program, cases):
    """Makes the cases smaller, all at the same time."""
    done, end = [], time.monotonic() + 20
    while cases and time.monotonic() < end:
        tries = [(i, page) for i, case in enumerate(cases) for page in smaller(case[0])]
        pages = [page for _, page in tries]
        found = {}
        for (i, page), a, b in zip(tries, ours(pages), chrome(program, pages)):
            if differs(page, a, b) and (i not in found or len(page) < len(found[i][0])):
                found[i] = (page, a, b)
        done += [case for i, case in enumerate(cases) if i not in found]
        cases = list(found.values())
    return done + cases


FONT = (fonts() / "NotoSans-Regular.ttf").read_bytes()


def find_chrome():
    program = os.environ.get("CHROME") or next(
        filter(None, map(shutil.which, ["google-chrome", "chromium", "chromium-browser"])), None)
    if not program:
        sys.exit("no Chrome or Chromium (or set CHROME)")
    return program


def main():
    cases = int(sys.argv[1]) if len(sys.argv) > 1 else CASES
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else SEED
    program = find_chrome()
    rng = random.Random(seed)
    pages = [make(rng) for _ in range(cases)]
    pages += [make(rng, kind) for kind in ("grids", "tables") for _ in range(cases // 2)]
    mine = ours(pages)
    theirs = chrome(program, pages)
    if not len(mine) == len(theirs) == len(pages):
        sys.exit("some cases have no answer")
    bad = [case for case in zip(pages, mine, theirs) if differs(*case)]
    # The shortest ones say the most.
    bad.sort(key=lambda case: len(case[0]))
    for page, a, b in reduced(program, bad[:int(os.environ.get("SHOW", 5))]):
        print(f"✗ {page}")
        for name in sorted(a.keys() | b.keys()):
            if name not in a or name not in b or differs(page, {name: a[name]}, {name: b[name]}):
                print(f"    {name}: ours {a.get(name)}, Chrome {b.get(name)}")
    for kind in [*KINDS, "grids", "tables"]:
        count = sum(kind_of(page) == kind for page in pages)
        same = count - sum(kind_of(page) == kind for page, *_ in bad)
        print(f"{same} of {count} pages with {kind} are as in Chrome")
    sys.exit(bool(bad))


if __name__ == "__main__":
    main()
