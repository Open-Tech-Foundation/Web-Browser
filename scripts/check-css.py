#!/usr/bin/env python3
"""Run css-parsing-tests, for the syntax of CSS.

    scripts/check-css.py

Downloads the tests once, at a pinned commit, to target/css.
"""
import hashlib
import io
import json
import re
import subprocess
import sys
import tarfile
import urllib.request
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).parent.parent.resolve()
COMMIT = "203ce36bffd617db7f118c551e32794561fb273d"
SHA256 = "54592ac53f24afd4fe3dab113b5d04a84fc524975419ca0ef7eeededd66e6144"
ARCHIVE = ROOT / f"target/css/{COMMIT}.tar.gz"
# Each file, and what to read its tests as.
FILES = {"component_value_list": "values", "one_component_value": "values",
         "declaration_list": "declarations", "blocks_contents": "contents",
         "one_declaration": "declaration", "one_rule": "rule", "rule_list": "stylesheet",
         "stylesheet": "stylesheet", "An+B": "nth"}

if not ARCHIVE.exists():
    url = f"https://codeload.github.com/SimonSapin/css-parsing-tests/tar.gz/{COMMIT}"
    with urllib.request.urlopen(url, timeout=60) as reply:
        data = reply.read()
    ARCHIVE.parent.mkdir(parents=True, exist_ok=True)
    ARCHIVE.write_bytes(data)
data = ARCHIVE.read_bytes()
if hashlib.sha256(data).hexdigest() != SHA256:
    sys.exit(f"{ARCHIVE} is not what was expected; delete it and try again")

# Tests of rules that have changed since, with what they must give now.
CHANGED = {
    ("component_value_list", "\\- red0 -red --red -\\-red\\ blue 0red -0red \0red _Red .red rêd r\\êd \x7f\x80\x81"):
        ("controls are no part of names", lambda old: [*old[:-1], "\x80", "\x81"]),
    ("one_declaration", "foo:;"): ("a declaration ends at `;`", lambda old: None),
    ("one_declaration", "foo:;bar:;"): ("a declaration ends at `;`", lambda old: None),
    ("rule_list", " /* CDO/CDC are not special */ <!-- --> {"):
        ("`<!--` and `-->` are skipped in every list of rules", lambda old: [["qualified rule", [], []]]),
}


def update(name, source, expected):
    """The expected result by the standard of today, and why it differs."""
    if (name, source) in CHANGED:
        reason, change = CHANGED[name, source]
        return change(expected), reason
    if name == "declaration_list":
        rest = [item for item in expected if item[0] != "at-rule"]
        if rest != expected:
            return rest, "at-rules among only declarations are dropped"
    if name == "one_declaration" and expected:
        value = expected[2][:]
        while value[:1] == [" "]:
            del value[0]
        while value[-1:] == [" "]:
            del value[-1]
        if value != expected[2]:
            return [*expected[:2], value, expected[3]], "white space around a value is dropped"
    return expected, None


def simplify(node):
    """The expected result without what we do not tell: errors that change nothing,
    how a number was written, and whether a percentage was an integer."""
    if not isinstance(node, list):
        return node
    if node[:1] in (["number"], ["percentage"], ["dimension"]):
        node = [node[0], *node[2:]]
    out = []
    for item in node:
        if isinstance(item, list) and item[:1] == ["error"] and item[1] in (
                "eof-in-string", "eof-in-url", "invalid", "empty", "extra-input"):
            continue
        if item in ("~=", "|=", "^=", "$=", "*=", "||"):
            # Tokens of their own until 2019.
            out += item
        else:
            out.append(simplify(item))
    return out


cases = []
changed = Counter()
with tarfile.open(fileobj=io.BytesIO(data)) as archive:
    for member in archive:
        path = Path(member.name)
        if path.suffix == ".json" and path.stem in FILES:
            tests = json.load(archive.extractfile(member))
            for source, expected in zip(tests[::2], tests[1::2]):
                kind = FILES[path.stem]
                if "unicode-range" in json.dumps(expected):
                    kind = "ranges"
                if expected and expected[0] == "error":
                    expected = None
                elif path.stem == "one_component_value":
                    expected = [expected]
                expected, reason = update(path.stem, source, simplify(expected))
                if reason:
                    changed[reason] += 1
                cases.append((path.stem, source, kind, expected))

run = subprocess.run(
    ["cargo", "run", "--quiet", "--locked", "--release", "-p", "otf-browser-css", "--example", "css"],
    cwd=ROOT, input="".join(f"{case[2]} {case[1].encode().hex()}\n" for case in cases),
    stdout=subprocess.PIPE, encoding="utf-8")
if run.returncode:
    sys.exit(run.returncode)
results = [json.loads(line) for line in run.stdout.splitlines()]
if len(results) != len(cases):
    sys.exit(f"{len(cases)} cases, but {len(results)} results")

failed = 0
for (name, source, _, expected), result in zip(cases, results):
    if name == "one_component_value":
        # The test asks for the only one there is.
        result = [item for item in result if item != " "]
        result = result if len(result) == 1 else None
    if result != expected:
        failed += 1
        print(f"✗ {name}: {source!r}\n  expected {json.dumps(expected, ensure_ascii=False)}\n"
              f"  found    {json.dumps(result, ensure_ascii=False)}")

print(f"{len(cases) - failed} of {len(cases)} CSS syntax cases pass")
for reason, count in changed.items():
    print(f"  {count} tests corrected, since the standard has changed: {reason}")
sys.exit(bool(failed or not cases))
