#!/usr/bin/env python3
"""Run the tests of Web Platform Tests that say in the page where its elements must be.

    scripts/check-layout.py [part of a path]

Each element that `checkLayout()` names is a test. Those that we know to fail are in
`scripts/layout-failures.txt`, with a reason. It is an error if another one fails, and
also if one of those passes, so that the list stays true. With a part of a path, it tells
what is wrong in the tests of those files, known or not.

The pages that a script changes cannot be read like this, and are left out.
"""
import re
import struct
import sys
import subprocess
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.dont_write_bytecode = True
import wpt
from wpt import STRING, unquote, without_comments

KNOWN = Path(__file__).parent / "layout-failures.txt"
# The first that a path begins with counts.
AREAS = [
    ("css/CSS2/floats", "floats"),
    ("css/CSS2/linebox", "inline and text"),
    ("css/css-inline", "inline and text"),
    ("css/css-text", "inline and text"),
    ("css/CSS2/positioning", "positioning"),
    ("css/css-position", "positioning"),
    ("css/css-align/abspos", "positioning"),
    ("css/css-flexbox", "flexbox"),
    ("css/css-grid", "grid"),
    ("css/css-tables", "tables"),
    ("css/CSS2/normal-flow", "blocks"),
    ("css/css-align", "blocks"),
    ("css/css-box", "blocks"),
    ("css/css-overflow", "blocks"),
    ("css/css-sizing", "blocks"),
]
CALL = re.compile(rf"(?:window\.)?checkLayout\(\s*{STRING}\s*(?:,\s*\w+\s*)?\)")
# What a script may have around the calls without changing anything.
HARMLESS = re.compile(
    r"setup\(\{[^}]*\}\)|document\.fonts\.ready\.then|(window\.|document\.body\.)?onload|"
    r"(window\.|document\.)?addEventListener|[\"'](load|DOMContentLoaded)[\"']|"
    r"\basync\b|\bawait\b|\bfunction\b(\s+\w+)?|\bdone\(\)|\b(e|event|_)\b|[\s(){};=>,]")
SCRIPT = re.compile(r"<script\b([^>]*)>(.*?)</script>", re.S | re.I)


def image_size(path):
    """The size of a PNG image."""
    start = path.read_bytes()[:24]
    if start[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    return struct.unpack(">II", start[16:24])


def read(path):
    """The page of a test, complete in itself, and its selectors; or why it is left out."""
    page = re.sub(r"<!--.*?-->", "", path.read_text("utf-8", "replace"), flags=re.S)
    code = "\n".join(code for attributes, code in SCRIPT.findall(page) if "src" not in attributes)
    code += "\n".join(re.findall(r"<body[^>]*\bonload=(\"[^\"]*\"|'[^']*')", page)).replace('"', " ")
    code = without_comments(code)
    selectors = [unquote(match[1]) for match in CALL.finditer(code)]
    if HARMLESS.sub("", CALL.sub("", code)) or not selectors:
        return None, "change the page with scripts, or are made by them"

    def near(address):
        return wpt.WPT / address[1:] if address.startswith("/") else path.parent / address

    def style(match):
        address = re.search(r"href=[\"']?([^\"' >]+)", match[0])[1]
        if address.startswith("/fonts/"):
            return ""
        return f"<style>{near(address).read_text('utf-8')}</style>"

    def image(match):
        address = re.search(r"\bsrc=[\"']?([^\"' >]*)", match[0])
        size = address and near(address[1]).is_file() and image_size(near(address[1]))
        return f'<img natural-size="{size[0]} {size[1]}"{match[0][4:]}' if size else match[0]
    page = re.sub(r"<link\b[^>]*\bstylesheet\b[^>]*>", style, page)
    page = re.sub(r"<img\b[^>]*>", image, page)
    if re.search(r"<img\b(?![^>]*natural-size)[^>]*\bsrc=[\"']?[^\"' >]", page):
        return None, "need images that are not PNG"
    # So that the example program can tell where it is used.
    page = re.sub(r"(?<![\w-])(?:-webkit-)?writing-mode\s*:\s*([\w-]+)", r"\g<0>;--writing-mode:\1", page)
    return SCRIPT.sub(lambda match: f"<script{match[1]}></script>", page), selectors


def run(pages):
    """What the example program measures, for each page and selector."""
    lines = [f"font {b'Ahem'.hex()} {(wpt.WPT / 'fonts/Ahem.ttf').read_bytes().hex()}"]
    for page, selectors in pages:
        lines.append(f"page {page.encode().hex()}")
        lines += [f"check {selector.encode().hex()}" for selector in selectors]
    result = subprocess.run(
        ["cargo", "run", "--quiet", "--locked", "--release", "-p", "otf-browser-page", "--example", "expected"],
        cwd=wpt.ROOT, input="\n".join(lines) + "\n", stdout=subprocess.PIPE, encoding="utf-8")
    # An empty line ends each answer.
    answers, one = [], []
    for line in result.stdout.split("\n")[:-1]:
        if line:
            one.append(line)
        else:
            answers.append("\n".join(one))
            one = []
    if result.returncode or len(answers) != sum(len(selectors) for _, selectors in pages):
        raise SystemExit(f"{sum(len(selectors) for _, selectors in pages)} questions, but {len(answers)} answers (exit {result.returncode})")
    return iter(answers)


def wrong(line):
    """What is not as expected in a test, by the tolerance that `checkLayout()` has."""
    if line.startswith("error"):
        return [line]
    found = []
    for check in filter(None, line.partition("|")[2].split(";")):
        name, expected, measured = check.split(" ", 2)
        try:
            exact = "padding" in name or "margin" in name
            good = abs(float(expected) - float(measured)) < (1 / 32 if exact else 1)
        except ValueError:
            good = expected == measured
        if not good:
            found.append(f"{name} is {measured}, not {expected}")
    return found


def known_failures():
    """The reason for each test in the list."""
    reasons, reason = {}, None
    for number, line in enumerate(KNOWN.read_text().splitlines(), 1):
        if line.startswith("#") or not line.strip():
            continue
        if line.startswith("["):
            reason = line.strip("[]")
            continue
        name, _, tests = line.partition(" ")
        if not reason or not tests:
            raise SystemExit(f"{KNOWN.name}:{number}: no reason, or no tests")
        for part in tests.split(","):
            first, _, last = part.partition("-")
            for test in range(int(first), int(last or first) + 1):
                if (name, test) in reasons:
                    raise SystemExit(f"{KNOWN.name}:{number}: {name} {test} is in it twice")
                reasons[name, test] = reason
    return reasons


def main():
    only = sys.argv[1] if len(sys.argv) > 1 else ""
    root = wpt.fetch()
    pages, names, left_out = [], [], Counter()
    for area_path, area in AREAS:
        for path in sorted((root / area_path).rglob("*.html")) + sorted((root / area_path).rglob("*.xht")):
            name = str(path.relative_to(root))
            if next(a for p, a in AREAS if name.startswith(p)) != area or name in {n for n, _ in names}:
                continue
            if only not in name or not re.search(r"check-layout(-th)?\.js", path.read_text("utf-8", "replace")):
                continue
            page, selectors = read(path)
            if page is None:
                left_out[selectors] += 1
            else:
                pages.append((page, selectors))
                names.append((name, area))
    answers = run(pages)
    known = known_failures()
    passed, failed, news, fixed = Counter(), Counter(), [], []
    for (name, area), (_, selectors) in zip(names, pages):
        number = 0
        for _ in selectors:
            for line in filter(None, next(answers).split("\n")):
                number += 1
                problems = wrong(line)
                (failed if problems else passed)[area] += 1
                reason = known.pop((name, number), None)
                if problems and (only or not reason):
                    uses = line.partition("|")[0]
                    news.append(f"✗ {name} {number}: {'; '.join(problems)}" + (f" (uses {uses})" if uses else "")
                                + (f" (known: {reason})" if reason else ""))
                if reason and not problems:
                    fixed.append(f"✓ {name} {number} passes now: take it off the list ({reason})")
    gone = [] if only else [f"? {name} {test} is in the list, but there is no such test" for name, test in known]
    print("\n".join(news + fixed + gone))
    for area in dict.fromkeys(area for _, area in AREAS):
        print(f"{area}: {passed[area]} of {passed[area] + failed[area]} position tests pass")
    for reason, count in sorted(left_out.items()):
        print(f"  {count} files left out: {reason}")
    sys.exit(bool(not only and news or fixed or gone))


main()
