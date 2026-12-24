#!/usr/bin/env python3
"""Run the media query tests of Web Platform Tests.

    scripts/check-media.py

The tests are in JavaScript, which we cannot run, so this reads the calls in them that
are simple enough. Our own tests in `crates/otf-browser-css/tests/media.rs` cover what
the loops in them do.
"""
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.dont_write_bytecode = True
import wpt
from wpt import STRING, unquote, without_comments

# What we do not support, by what is in a query. All of it is then unknown, as the
# standard asks.
UNSUPPORTED = [(re.compile(pattern), reason) for pattern, reason in [
    (r"nav-controls|navigation-controls|display-state|resizable|prefers-bold-text|unframed|window-controls-overlay",
     "features that are only drafts"),
    (r"custom-media|--", "`@custom-media` is a draft"),
]]
KNOWN, UNKNOWN, INVALID = {"Yes", "No"}, {"Unknown"}, {"Invalid"}
CHECKS = {
    "should_apply": {"Yes"},
    "should_not_apply": {"No", "Unknown", "Invalid"},
    "query_should_be_parseable": KNOWN | UNKNOWN,
    "query_should_not_be_parseable": INVALID,
    "query_should_be_known": KNOWN,
    # Some of these are not valid at all, such as one without its brackets.
    "query_should_be_unknown": UNKNOWN | {"No"},
    "query_should_be_css_parseable": KNOWN | UNKNOWN,
    "query_should_be_js_parseable": KNOWN | UNKNOWN,
    "query_should_not_be_css_parseable": INVALID,
    "query_should_not_be_js_parseable": INVALID,
    "expression_should_be_known": KNOWN,
    "expression_should_be_unknown": UNKNOWN,
}

left_out = Counter()
# Each is the file, the size of the window, queries, and what the answer may be: to
# all of them together, or a list with one for each.
cases = []


def add(name, size, query, expected):
    reason = next((why for what, why in UNSUPPORTED if what.search(name + query)), None)
    if reason:
        left_out[reason] += 1
    else:
        cases.append((name, size, query, expected))


def from_main_test(name, text):
    """Follows the calls in order, since the size of the window changes between them."""
    size, features = [800, 600], []
    text = text[text.index("function run()"):]
    call = re.compile(
        rf"""iframe_style\.(?P<side>width|height)\s*=\s*(?P<value>[^;]+);
        |features\s*=\s*\[(?P<features>[^\]]*)\]
        |(?P<choice>\(is_color\s*\?\s*(?P<yes>\w+)\s*:\s*\w+\)|\b(?:{"|".join(CHECKS)}))
         \((?P<argument>(?:{STRING}|[^()"'`])*)\);""", re.X)
    for match in call.finditer(text):
        if match["side"]:
            value = {"width_val": "117", "height_val": "76"}.get(match["value"].split(" ")[0], match["value"])
            size[match["side"] == "height"] = int(re.search(r"\d+", value)[0])
            continue
        if match["features"] is not None:
            features = [unquote(quoted) for quoted in re.findall(STRING, match["features"])]
            continue
        check, argument = match["yes"] or match["choice"], match["argument"].strip()
        whole = re.fullmatch(STRING, argument)
        each = re.fullmatch(rf"feature \+ {STRING}", argument)
        if whole and "${" not in argument:
            queries = [unquote(whole[1])]
        elif each and "${" not in argument:
            queries = [feature + unquote(each[1]) for feature in features]
        else:
            left_out["made by loops, which our own tests cover"] += 1
            continue
        for query in queries:
            if not any(size) and "device-" in query:
                left_out["ask for the screen in a frame, which we do not have yet"] += 1
                continue
            add(name, tuple(size), f"({query})" if check.startswith("expression") else query, CHECKS[check])


def from_page(name, text):
    """Reads the pages where a rule in `@media` makes a square green, or red."""
    if "<script" in text or name.startswith("prefers-color-scheme"):
        return
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    rules = re.findall(r"@media([^{]*)\{([^{}]*)\{[^{}]*background(?:-color)?:\s*(green|red)[^{}]*\}", text, re.I)
    for selector in dict.fromkeys(selector.strip() for _, selector, _ in rules):
        ours = [(query, colour.lower()) for query, other, colour in rules if other.strip() == selector]
        # What is green in the end needs only one of the rules that make it so.
        if green := [query for query, colour in ours if colour == "green"]:
            add(name, (800, 600), ", ".join(green), {"Yes"})
        while ours and ours[-1][1] == "red":
            add(name, (800, 600), ours.pop()[0], {"No", "Unknown", "Invalid"})


for path in sorted((wpt.fetch() / "css/mediaqueries").iterdir()):
    if path.suffix not in (".html", ".xht") or "-ref" in path.name:
        continue
    text = path.read_text(encoding="utf-8")
    from_page(path.name, text)
    if path.name == "test_media_queries.html":
        from_main_test(path.name, without_comments(text))
        continue
    if path.name == "match-media-parsing.html":
        for query, expected in re.findall(rf"^test_parsing\({STRING}, {STRING}\);", text, re.M):
            expected = [INVALID if part == "not all" else KNOWN for part in unquote(expected).split(", ")]
            add(path.name, (800, 600), unquote(query), expected if unquote(query).strip() else [])
    if path.name == "aspect-ratio-calc-negative.html":
        for query, expected in re.findall(rf"\[{STRING}, (true|false)\]", text.split("containerCases")[0]):
            add(path.name, (800, 600), unquote(query), {"Yes"} if expected == "true" else {"No", "Unknown"})
    for check, query in re.findall(rf"\b(query_should\w+)\(\s*{STRING}", without_comments(text)):
        add(path.name, (800, 600), unquote(query), CHECKS[check])

lines = [f"{size[0]} {size[1]} {query.encode().hex()}" for _, size, query, _ in cases]
run = subprocess.run(
    ["cargo", "run", "--quiet", "--locked", "--release", "-p", "otf-browser-css", "--example", "media"],
    cwd=wpt.ROOT, input="\n".join(lines) + "\n", stdout=subprocess.PIPE, encoding="utf-8")
if run.returncode:
    sys.exit(run.returncode)
results = run.stdout.split("\n")[:-1]
if len(results) != len(cases):
    sys.exit(f"{len(cases)} cases, but {len(results)} results")

failed = 0
for (name, size, query, expected), result in zip(cases, results):
    answers = result.split()
    if isinstance(expected, list):
        passes = len(answers) == len(expected) and all(a in e for a, e in zip(answers, expected))
    elif len(answers) == 1:
        passes = answers[0] in expected
    else:
        passes = ("Yes" if "Yes" in answers or not answers else "No") in expected
    if not passes:
        failed += 1
        print(f"✗ {name} at {size[0]}×{size[1]}: {query!r}\n  expected {expected}\n  found    {result!r}")

print(f"{len(cases) - failed} of {len(cases)} media query cases pass")
for reason, count in left_out.items():
    print(f"  {count} tests left out: {reason}")
sys.exit(bool(failed or not cases))
