#!/usr/bin/env python3
"""Run the selector tests of Web Platform Tests: which selectors are valid, and which
elements of a page they match.

    scripts/check-selectors.py

The tests are in JavaScript, which we cannot run, so this reads the lists in them.
"""
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.dont_write_bytecode = True
import wpt

STRING = r"""("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\$])*`)"""
SHADOW = "needs shadow trees, which only scripts make so far"
# What we do not support, by what is in a selector. All of it is then not valid, as
# the standard asks, so tests that expect that are kept.
UNSUPPORTED = [(re.compile(pattern), reason) for pattern, reason in [
    (r":host|:has-slotted|::slotted|::part|:state", SHADOW),
    (r":heading", "`:heading` is of Selectors 5"),
    (r"\.[\w-]*-\*", "class prefixes are only an idea so far"),
]]
SCRIPTED = "asks for elements that a script adds"

left_out = Counter()


def unquote(text):
    """The value of a string of JavaScript."""
    text = text[1:-1]
    simple = {"n": "\n", "t": "\t", "r": "\r", "f": "\f", "b": "\b", "v": "\v", "0": "\0", "\n": ""}

    def one(match):
        code = match[1] or match[2]
        return chr(int(code, 16)) if code else simple.get(match[3], match[3])
    return re.sub(r"\\(?:u([0-9a-fA-F]{4})|x([0-9a-fA-F]{2})|(.|\n))", one, text)


def without_comments(text):
    return re.sub(rf"{STRING}|//[^\n]*|/\*.*?\*/", lambda m: m[1] or "", text, flags=re.S)


# Each case is where it is from, a selector, and `invalid`, `valid` or what it matches.
cases = []
root = wpt.fetch()
for path in sorted((root / "css/selectors/parsing").glob("*.html")):
    calls = re.findall(rf"test_(invalid|valid|valid_forgiving)_selector\(\s*{STRING}",
                       without_comments(path.read_text(encoding="utf-8")))
    for kind, quoted in calls:
        selector = unquote(quoted)
        kind = "invalid" if kind == "invalid" else "valid"
        reason = next((why for what, why in UNSUPPORTED if what.search(selector)), None)
        if kind == "valid" and reason:
            left_out[reason] += 1
        else:
            cases.append((path.name, selector, kind))

text = without_comments((root / "dom/nodes/selectors.js").read_text(encoding="utf-8"))
page = (root / "dom/nodes/ParentNode-querySelector-All-content.html").read_text(encoding="utf-8")
ids = set(re.findall(r'\bid="?([^\s">]+)', page))
invalid, valid = text.split("var validSelectors")
valid = valid.split("var scopedSelectors")[0]
for quoted in re.findall(rf"selector:\s*{STRING}", invalid):
    cases.append(("selectors.js", unquote(quoted), "invalid"))
for line in valid.splitlines():
    match = re.search(rf"selector:\s*{STRING},\s*expect:\s*\[((?:[^\]\"]|{STRING})*)\]", line)
    if not match:
        continue
    if "TEST_QSA" not in line:
        # Not asked of a whole page.
        continue
    exclude = re.search(r"exclude:\s*(\[[^\]]*\])", line)
    if exclude and re.search('"(document|html)"', exclude[1]):
        # The same is asked again for documents such as ours.
        continue
    expected = [unquote(quoted) for quoted in re.findall(STRING, match[2])]
    selector = unquote(match[1])
    reason = next((why for what, why in UNSUPPORTED if what.search(selector)), None)
    # The script also gives an attribute with a namespace to one element.
    if not set(expected) <= ids or "namespace" in selector or "*|TiTlE" in selector:
        reason = SCRIPTED
    if reason:
        left_out[reason] += 1
        continue
    cases.append(("selectors.js", selector, " ".join(expected)))

lines = [f"page {page.encode().hex()}", f"target {b'target'.hex()}"]
lines += [f"select {selector.encode().hex()}" for _, selector, _ in cases]
run = subprocess.run(
    ["cargo", "run", "--quiet", "--locked", "--release", "-p", "otf-browser-page", "--example", "select"],
    cwd=wpt.ROOT, input="\n".join(lines) + "\n", stdout=subprocess.PIPE, encoding="utf-8")
if run.returncode:
    sys.exit(run.returncode)
results = run.stdout.split("\n")[:-1]
if len(results) != len(cases):
    sys.exit(f"{len(cases)} cases, but {len(results)} results")

failed = 0
for (name, selector, expected), result in zip(cases, results):
    if expected == "valid" and result != "invalid":
        continue
    if result != expected:
        failed += 1
        print(f"✗ {name}: {selector!r}\n  expected {expected!r}\n  found    {result!r}")

print(f"{len(cases) - failed} of {len(cases)} selector cases pass")
for reason, count in left_out.items():
    print(f"  {count} tests left out: {reason}")
sys.exit(bool(failed or not cases))
