#!/usr/bin/env python3
"""Compare where we put random boxes with where Chrome puts them.

    scripts/check-chrome.py [cases] [seed]

SHOW says how many different ones to show (5). Those are first made smaller for a while,
as long as they still differ.

Needs Chrome or Chromium, or CHROME set to one, so CI does not run it. Every case is a
few boxes inside each other in a window of its own size. The same seed gives the same
cases. Chrome only opens a file written here, with an empty profile and no network.
"""
import html
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CASES = int(sys.argv[1]) if len(sys.argv) > 1 else 3000
SEED = int(sys.argv[2]) if len(sys.argv) > 2 else 1
# Both use 1/64 of a pixel, but Chrome cuts off where we round, and percentages and
# ratios of that make it more.
CLOSE = 0.3

LENGTHS = ["0", "5px", "10px", "17px", "40px", "120px", "300px", "10%", "50%", "100%", "150%",
           "calc(50% - 20px)"]
MARGINS = ["0", "5px", "10px", "23px", "40px", "-5px", "-15px", "-30px", "10%", "auto"]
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
}
# Margins matter most here, sizes next.
WEIGHTS = [8 if name.startswith("margin") else 4 if "height" in name or "width" in name
           else 5 if name in ("float", "clear") else 2
           for name in PROPERTIES]


def boxes(rng, ids, depth):
    out = []
    for _ in range(rng.choice([1, 1, 2, 3]) if depth else 3):
        name = f"b{next(ids)}"
        chosen = set(rng.choices(list(PROPERTIES), WEIGHTS, k=rng.randrange(5)))
        style = ";".join(f"{p}:{rng.choice(PROPERTIES[p])}" for p in sorted(chosen))
        if rng.random() < 0.08:
            size = f"width={rng.choice([10, 60, 200])} height={rng.choice([10, 50])}"
            out.append(f'<canvas id={name} {size} style="display:block;{style}"></canvas>')
            continue
        inside = boxes(rng, ids, depth + 1) if depth < 4 and rng.random() < 0.6 else ""
        out.append(f'<div id={name} style="{style}">{inside}</div>')
    return "".join(out)


def make(rng):
    body = f"margin:{rng.choice([0, 8])}px"
    if rng.random() < 0.3:
        body += ";height:100%"
    page = rng.choice(["", "", "height:100%", "direction:rtl"])
    return (f'<!DOCTYPE html><html style="{page}"><body id=body style="{body}">'
            f"{boxes(rng, iter(range(1000)), 0)}</body></html>")


def ours(pages):
    out = subprocess.run(
        ["cargo", "run", "-q", "--release", "--locked", "-p", "otf-browser-page",
         "--example", "positions"],
        cwd=ROOT, check=True, input="\n".join(p.encode().hex() for p in pages).encode(),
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
for (const frame of document.querySelectorAll('iframe')) {
  const found = [];
  for (const e of frame.contentDocument.querySelectorAll('[id]')) {
    if (!e.getClientRects().length) continue;
    const r = e.getBoundingClientRect();
    found.push([e.id, r.x, r.y, r.width, r.height].join(' '));
  }
  out.push(found.join(';'));
}
document.body.innerHTML = '';
const pre = document.createElement('pre');
pre.textContent = out.join('\\n');
document.body.append(pre);
"""


def chrome(program, pages):
    frames = "".join(
        f'<iframe style="width:800px;height:600px;border:0" srcdoc="{html.escape(p)}"></iframe>'
        for p in pages)
    page = (f"<!DOCTYPE html><body>{frames}<script>addEventListener('load', () => {{{SCRIPT}}})"
            "</script>")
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


def differs(a, b):
    return a.keys() != b.keys() or any(
        abs(x - y) > CLOSE for name in a for x, y in zip(a[name], b[name]))


def smaller(page):
    """The page without one box, without the box around others, or without a property."""
    out = []
    for tag in re.finditer(r"<(div|canvas) id=b\d+ [^>]*>", page):
        depth, end = 0, tag.end()
        for other in re.finditer(r"<(/?)(?:div|canvas)[ >]", page[tag.start():]):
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
            if parts[i] == "display:block":
                continue
            rest = ";".join(parts[:i] + parts[i + 1:])
            out.append(page[:style.start(1)] + rest + page[style.end(1):])
    return out


def reduced(program, cases):
    """Makes the cases smaller, all at the same time."""
    done, end = [], time.monotonic() + 20
    while cases and time.monotonic() < end:
        tries = [(i, page) for i, case in enumerate(cases) for page in smaller(case[0])]
        pages = [page for _, page in tries]
        found = {}
        for (i, page), a, b in zip(tries, ours(pages), chrome(program, pages)):
            if differs(a, b) and (i not in found or len(page) < len(found[i][0])):
                found[i] = (page, a, b)
        done += [case for i, case in enumerate(cases) if i not in found]
        cases = list(found.values())
    return done + cases


def main():
    program = os.environ.get("CHROME") or next(
        filter(None, map(shutil.which, ["google-chrome", "chromium", "chromium-browser"])), None)
    if not program:
        sys.exit("no Chrome or Chromium (or set CHROME)")
    rng = random.Random(SEED)
    pages = [make(rng) for _ in range(CASES)]
    mine = ours(pages)
    theirs = []
    for at in range(0, CASES, 500):
        theirs += chrome(program, pages[at:at + 500])
    if not len(mine) == len(theirs) == CASES:
        sys.exit("some cases have no answer")
    bad = [case for case in zip(pages, mine, theirs) if differs(*case[1:])]
    # The shortest ones say the most.
    bad.sort(key=lambda case: len(case[0]))
    for page, a, b in reduced(program, bad[:int(os.environ.get("SHOW", 5))]):
        print(f"✗ {page}")
        for name in sorted(a.keys() | b.keys()):
            if name not in a or name not in b or differs({name: a[name]}, {name: b[name]}):
                print(f"    {name}: ours {a.get(name)}, Chrome {b.get(name)}")
    print(f"{CASES - len(bad)} of {CASES} pages are as in Chrome")
    sys.exit(bool(bad))


main()
