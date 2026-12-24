#!/usr/bin/env python3
"""Run the tests of Web Platform Tests for the cascade and for custom properties.

    scripts/check-cascade.py

Most are pages where some text or a square must be green in the end, or scripts that
ask for one value. This reads what they expect, and asks our cascade. The tests that
change a page with scripts cannot be read like this.
"""
import re
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
sys.dont_write_bytecode = True
import wpt
from wpt import STRING, normal, unquote, without_comments

# What we do not have yet, by what is in a page.
UNSUPPORTED = [(re.compile(pattern), reason) for pattern, reason in [
    (r"@import|<link rel=\"?stylesheet|href=[\"'][^\"']*\.css\b(?!wg)", "need style sheets from elsewhere"),
    (r"@scope", "`@scope` is not supported yet"),
    (r"@container|container-type", "container queries are of stage 2"),
    (r"@keyframes|animation|transition", "animations are of stage 2"),
    (r"@property|registerProperty", "`@property` is not supported yet"),
    (r"attachShadow|shadowrootmode", "need shadow trees"),
    (r"visited", "we never tell what was visited"),
    (r"@font-face|@counter-style", "need more than the cascade"),
]]
CHANGES = re.compile(r"createElement|innerHTML|\.style\b|setAttribute|setProperty|classList|insertRule|cssRules|"
                     r"adoptedStyleSheets|textContent|removeAttribute|\.append|replaceSync|\.disabled|focus\(")

OPEN = "an open question of the standard, csswg-drafts issue 13916"
# Tests that must fail, for now or on purpose: if one passes, it is to be taken out.
DIFFERENT = {
    ("variable-supports-32.html", "color"): "need `background`, which comes next",
    ("var-ident-function.html", "--var-with-ident-fn"): "`ident()` is only a draft",
    ("var-ident-function.html", "--unparsed"): "`ident()` is only a draft",
    ("revert-rule-cycle.tentative.html", "color"): OPEN,
    ("revert-rule-cycle.tentative.html", "margin-left"): OPEN,
    ("revert-rule-cycle.tentative.html", "--x"): OPEN,
}
left_out = Counter()
# Each is the file, a property, a selector, a page and the value expected.
cases = []


def add(name, prop, selector, page, expected):
    reason = next((why for what, why in UNSUPPORTED if what.search(page)), None)
    if reason:
        left_out[reason] += 1
    else:
        cases.append((name, prop, selector, page, expected))


def object_values(text, key):
    return [unquote(match) for match in re.findall(rf"{key}:\s*{STRING}", text)]


def from_file(name, page):
    script = without_comments("\n".join(re.findall(r"<script>(.*?)</script>", page, re.S)))
    if "script" not in page:
        if re.search(r"text must be green", page):
            add(name, "color", "p", page, "green")
        elif re.search(r"filled green square", page) and 'id="target"' in page:
            add(name, "background-color", "#target", page, "green")
        elif "ref" not in name:
            left_out["show more than one value"] += 1
        return
    if name in ("layer-basic.html", "layer-important.html"):
        for style in object_values(script, "style"):
            for target in (".first", ".second"):
                html = f"<style>{style}</style><target class=first></target><target class=second></target>"
                add(name, "color", target, html, "green")
        return
    if name == "layer-vs-inline-style.html":
        for style, inline in zip(object_values(script, "style"), object_values(script, "inlineStyle"), strict=True):
            add(name, "background-color", "#target", f'<style>{style}</style><div id=target style="{inline}">', "green")
        return
    if name == "variable-cycles.html":
        calls = re.findall(r"test_cycles\(\s*\[(.*?)\],\s*\[(.*?)\],\s*\[(.*?)\],", script, re.S)
        for declarations, invalid, valid in calls:
            declarations = [unquote(quoted) for quoted in re.findall(STRING, declarations)]
            page = f"<div style=\"{';'.join(declarations)};--sanity:valid\">"
            for expected, names in (("initial", invalid), ("anything", valid)):
                for quoted in re.findall(STRING, names):
                    add(name, unquote(quoted), "div", page, expected)
            add(name, "--sanity", "div", page, "valid")
        return
    if name in ("variable-substitution-basic.html", "variable-substitution-variable-declaration.html"):
        styles = "".join(re.findall(r"<style>.*?</style>", page, re.S))
        for template in re.findall(r"\{\s*testName:.*?\}", script, re.S):
            prop, expected, style = (object_values(template, key) for key in ("propertyName", "expectedValue", "style"))
            if prop and expected and style:
                add(name, prop[0], "#target", f'{styles}<div id=testArea><div id=target style="{style[0]}">', expected[0])
        return
    if CHANGES.search(script):
        left_out["change the page with a script"] += 1
        return
    found = re.findall(
        rf"assert_equals\((?:window\.)?getComputedStyle\((?:document\.getElementById\({STRING}\)|(\w+))\)"
        rf"(?:\.getPropertyValue\({STRING}\)|\.(\w+))(?:\.trim\(\))?,\s*{STRING}", script)
    for by_id, variable, quoted, prop, expected in found:
        prop = unquote(quoted) if quoted else re.sub("[A-Z]", lambda m: "-" + m[0].lower(), prop)
        target = unquote(by_id) if by_id else variable
        if re.search(rf"\bid=[\"']?{re.escape(target)}\b", page):
            add(name, prop, "#" + target, page, unquote(expected) or "initial")
        else:
            left_out["ask in a way that this cannot read"] += 1
    if not found:
        left_out["ask in a way that this cannot read"] += 1


root = wpt.fetch() / "css"
for path in [*sorted((root / "css-cascade").glob("*.html")), *sorted((root / "css-variables").glob("*.html"))]:
    if not re.search(r"-ref\.html|crash", path.name):
        from_file(path.name, path.read_text(encoding="utf-8"))

results = wpt.styles([(prop, selector, page) for _, prop, selector, page, _ in cases])

failed = passed = 0
for (name, prop, selector, page, expected), result in zip(cases, results):
    # Those of a shorthand are shown one by one.
    result = " | ".join(sorted(set(result.split(" | "))))
    if result == "?":
        left_out["are about properties that we do not have yet"] += 1
        continue
    if expected == "anything":
        passes = result != "initial"
    else:
        passes = normal(result) == normal(expected)
    if reason := DIFFERENT.get((name, prop)):
        if passes:
            failed += 1
            print(f"✗ {name}: {prop} passes now, so take it out of DIFFERENT")
        else:
            left_out[reason] += 1
        continue
    passed += passes
    if not passes:
        failed += 1
        print(f"✗ {name}: {prop} of {selector}\n  expected {expected!r}\n  found    {result!r}")

print(f"{passed} of {passed + failed} cascade cases pass")
for reason, count in left_out.items():
    print(f"  {count} tests left out: {reason}")
sys.exit(bool(failed or not cases))
