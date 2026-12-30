#!/usr/bin/env python3
"""Run the tests of Web Platform Tests for the values of properties.

    scripts/check-values.py

They are calls with a property, a value, and what that comes to:

- `test_valid_value`: the value must be valid, and mean the same as how the test says it
  is to be written
- `test_invalid_value`: it must not be valid
- `test_computed_value`: it must come to what the test says. In a grid, that can be what
  layout makes of it
- `test_shorthand_value`: each property of the shorthand must come to what it says

Values that are made by loops, and pages with more than one element, are left out.
"""
import html
import re
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.dont_write_bytecode = True
import wpt
from wpt import STRING, normal, unquote, without_comments

# Tests that must fail, for now or on purpose: if one passes, it is to be taken out.
# Each is a kind of test, a property, what is in the value, and why. What must not be
# valid does not count at all then: we refuse it only because we do not know it.
LAYOUT = "ask for what layout makes of a value"
DIFFERENT = [(*(re.compile(pattern) for pattern in patterns), why) for *patterns, why in [
    (".*", ".*", r"cq\w\b", "need container queries, of stage 2"),
    (".*", ".*color", r"^(?!.*var\().*(color-mix|contrast-color|color-layers|alpha\(|\(from |light-dark|device-cmyk)",
     "make one colour of others, which comes later"),
    (".*", "display", r"ruby|run-in", "are about ruby and run-in boxes, which are not planned"),
    (".*", "list-style.*", r"symbols\(", "need `symbols()`, which comes with counters"),
    (".*", "list-style", r"url\(|gradient", "need images, which come next"),
    (".*", "background-(image|clip)|background|border-radius", r"light-dark", "make one colour or image of others, which comes later"),
    (".*", "background.*", r"url\(|image\(|image-set|cross-fade|element\(|paint\(", "need images of other files, which come next"),
    (".*", "background.*", r"conic-gradient", "need conic gradients, which 2D-Engine does not draw yet"),
    (".*", "background.*", r"gradient\([^#]*\bin (srgb|display|a98|pro|rec|lab|ok|xyz|hsl|hwb|lch)", "mix the colours of gradients in other spaces, which comes later"),
    ("computed", "background-position-[xy]", "^[xy]-(start|end)$", "want the word, where we have the side that it is"),
    (".*", "background.*", r"border-area|\btext\b", "cut backgrounds by text or borders, which comes later"),
    (".*", ".*", r"stretch\(", "are only drafts"),
    (".*", "word-break", "keep-hangul|auto-phrase|manual", "are only drafts"),
    (".*", "text-align", "justify-all", "are only drafts"),
    ("computed", "text-align-last", "match-parent", "want the keyword, where the standard has the side of the parent"),
    (".*", "(justify|place)-items", "legacy", "are for older pages, or for mathematics"),
    (".*", "text-(transform|justify)", "math-auto|distribute", "are for older pages, or for mathematics"),
    ("computed", "(margin|padding|(block|inline)-size).*", "%|auto|content", LAYOUT),
    ("computed", "min-(block|inline)-size", "auto", LAYOUT),
    ("computed in a grid.*", "grid-template-(columns|rows)", r"%|\dfr|content|auto|repeat|\[\]", LAYOUT),
    ("computed in a grid with items", "grid-template-(columns|rows)", r"^none$|min\(", LAYOUT),
    (".*", "grid-.*", r"sibling-index", "are only drafts"),
    ("computed", "line-height", "^[02]$", LAYOUT),
    ("computed", "background-color|border-.*color", "currentcolor", "ask for the colour that is drawn"),
]]


def different(kind, prop, value):
    return next((why for kinds, props, values, why in DIFFERENT
                 if kinds.fullmatch(kind) and props.fullmatch(prop) and values.search(value)), None)


def page(style, prop, value):
    value = html.escape(value)
    return f'<style>{style}</style><div id=container><div id=target style="{prop}: {value}"></div></div>'


def supports(prop, value):
    # What the end of a page closes must be closed here.
    value += ")" * (value.count("(") - value.count(")"))
    return ("--is", "#target", f"<style>@supports ({prop}: {value}) {{#target {{--is: valid}}}}</style><p id=target>")


left_out = Counter()
# Each is what to say of it, the questions, and whether the answers are right.
cases = []


def add(name, kind, prop, value, questions, check):
    cases.append((f"{name}: {kind} {prop}: {value}", kind, prop, value, questions, check))


def from_file(name, text):
    script = without_comments("\n".join(re.findall(r"<script[^>]*>(.*?)</script>", text, re.S)))
    style = "".join(re.findall(r"<style>(.*?)</style>", text, re.S))
    if inline := re.search(r'id="target" style="([^"]*)"', text):
        style += f"#target {{ {inline[1]} }}"
    read = 0
    in_grid = "display: grid" in style
    has_items = in_grid and len(re.findall("<div", text)) > 1
    for kind, *strings, end in re.findall(
            rf"\btest_(valid|invalid|computed)_value\(\s*{STRING}\s*,\s*{STRING}\s*(?:,\s*{STRING}\s*)?([,)])", script):
        if end == "," and not strings[2]:
            continue  # What is expected is not written here.
        read += 1
        prop, value, expected = (unquote(string) if string else None for string in strings)
        expected = value if expected is None else expected
        if kind == "invalid":
            add(name, kind, prop, value, [supports(prop, value)], lambda found: found[0] == "initial")
        elif kind == "valid":
            pages = [(prop, "#target", page("", prop, one)) for one in (value, expected)]
            add(name, kind, prop, value, [supports(prop, value), supports(prop, expected), *pages],
                lambda found: found[0] == found[1] == "valid" and found[2] == found[3])
        else:
            kind += " in a grid" * in_grid + " with items" * has_items
            questions = [supports(prop, value), *((prop, "#target", page(style, prop, one)) for one in (value, expected))]

            def check(found, value=value, expected=expected):
                # Where the test says no more than that it is kept, it must be as it was.
                # Those of a shorthand are more than one, which cannot be compared to it.
                is_same = normal(found[1]) == normal(expected).replace("oblique 14deg", "oblique")
                is_other = value != expected or " | " in found[1]
                return found[0] == "valid" and (is_same or found[1] == found[2] and is_other)
            add(name, kind, prop, value, questions, check)
    for prop, value, longhands in re.findall(
            rf"\btest_shorthand_value\(\s*{STRING}\s*,\s*{STRING}\s*,\s*\{{(.*?)\}}", script, re.S):
        read += 1
        prop, value = unquote(prop), unquote(value)
        for name_of, expected in re.findall(rf"{STRING}\s*:\s*{STRING}", longhands):
            one = unquote(name_of)
            # Without a line, a border has no width.
            line = "; border-style: solid" if one.startswith("border-") and one.endswith("-width") else ""
            questions = [(one, "#target", page("", prop, value + line)),
                         (one, "#target", page("", one, unquote(expected) + line))]
            add(name, f"{one} of", prop, value, [supports(prop, value), *questions],
                lambda found: found[0] == "valid" and found[1] == found[2])
    calls = len(re.findall(r"\btest_(?:valid|invalid|computed|shorthand)_value\(", script))
    left_out["are made by a loop, or need more than this can read"] += calls - read


root = wpt.fetch() / "css"
for path in sorted(root.glob("*/parsing/*.html")):
    if path.parent.parent.name not in ("selectors", "css-cascade", "css-variables"):
        if "tentative" in path.name:
            left_out["are only proposals"] += 1
        else:
            from_file(path.name, path.read_text(encoding="utf-8"))

answers = iter(wpt.styles([question for case in cases for question in case[4]]))
names = sorted({prop for _, _, prop, *_ in cases})
is_known = dict(zip(names, wpt.styles([(prop, "p", "<p>") for prop in names])))
failed = passed = 0
unknown = Counter()
for title, kind, prop, value, questions, check in cases:
    found = [next(answers) for _ in questions]
    if "?" in found or is_known[prop] == "?":
        unknown[prop] += 1
        continue
    is_right, reason = check(found), different(kind, prop, value)
    if reason and is_right and kind != "invalid":
        failed += 1
        print(f"✗ {title}\n  passes now, so DIFFERENT is to be changed")
    elif reason:
        left_out[reason] += 1
    elif is_right:
        passed += 1
    else:
        failed += 1
        print(f"✗ {title}\n  found {found}")

print(f"{passed} of {passed + failed} value cases pass")
left_out[f"are for {len(unknown)} properties that we do not have yet"] = sum(unknown.values())
for reason, count in left_out.items():
    if count:
        print(f"  {count} tests left out: {reason}")
sys.exit(bool(failed or not passed))
