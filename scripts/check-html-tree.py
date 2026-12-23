#!/usr/bin/env python3
"""Run the tree-construction tests of Web Platform Tests, once html5lib's, with
the input whole and in pieces of one and three characters.

    scripts/check-html-tree.py

Downloads the tests once, at a pinned commit, to target/wpt.
"""
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).parent.parent.resolve()
COMMIT = "ec7edc53e50c2a4068c288a6149747d318341f7c"
WPT = ROOT / "target/wpt"
FOLDER = "html/syntax/parsing/resources"

# Tests that must fail, since we do something else on purpose or not yet. One that
# passes has to leave this list.
QUIRKS = "expects quirks mode, which we never have (SPEC §2)"
SELECTED = "needs <selectedcontent> to copy the chosen option (PLAN M11)"
DIFFERENT = {
    '<!DOCTYPE html SYSTEM "http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd"><p><table>': QUIRKS,
    '<!DOCTYPE html PUBLIC "html"><p><table>': QUIRKS,
    '<!DOCTYPE HTML PUBLIC "-//W3C//DTD HTML 3.2//EN"\n   "http://www.w3.org/TR/html4/strict.dtd"><p><table>': QUIRKS,
    "<p><table></p>": QUIRKS,
    "<p><table></table>": QUIRKS,
    "<select><button><selectedcontent></button><option>X": SELECTED,
    "<select><button><selectedcontent></button><option>x<i>i<b>ib</i>b": SELECTED,
    "<select><button><selectedcontent></button><option>X<option>Y": SELECTED,
    "<select><button><selectedcontent></button><option>X<option selected>Y": SELECTED,
}


def git(*args):
    subprocess.run(["git", "-C", WPT, *args], check=True, stdout=subprocess.DEVNULL)


# Git checks each file by its hash, up to the commit.
if not (WPT / ".done").exists() or (WPT / ".done").read_text() != COMMIT + FOLDER:
    if not (WPT / ".git").exists():
        WPT.mkdir(parents=True, exist_ok=True)
        git("init", "--quiet", "--object-format=sha1")
        git("remote", "add", "origin", "https://github.com/web-platform-tests/wpt.git")
    git("sparse-checkout", "set", FOLDER)
    git("fetch", "--quiet", "--depth=1", "--filter=blob:none", "origin", COMMIT)
    git("checkout", "--quiet", "--detach", COMMIT)
    (WPT / ".done").write_text(COMMIT + FOLDER)


def tests(path):
    """The tests of a file, each as its sections by name."""
    test, section = None, None
    for line in path.read_text(encoding="utf-8", newline="\n").split("\n"):
        if line in ("#data", "#description") and (test is None or "document" in test):
            if test:
                yield test
            test = {}
        if test is not None and re.fullmatch(
                r"#(description|data|errors|new-errors|document-fragment|document|script-(on|off))", line):
            section = line[1:]
            test[section] = []
        elif section:
            test[section].append(line)
    if test:
        yield test


left_out = Counter()
cases = []
for path in sorted((WPT / FOLDER).glob("*.dat")):
    for test in tests(path):
        source = "\n".join(test["data"])
        # An empty line ends each test.
        expected = "\n".join(test["document"]).rstrip("\n") + "\n"
        if path.name.startswith("scripted_"):
            left_out["needs scripts to run"] += 1
            continue
        try:
            data = source.encode().hex()
        except UnicodeEncodeError:
            left_out["half of a surrogate pair, which UTF-8 cannot hold"] += 1
            continue
        context = test["document-fragment"][0].replace(" ", ":") if "document-fragment" in test else "-"
        modes = ["on"] if "script-on" in test else ["off"] if "script-off" in test else ["off", "on"]
        for mode in modes:
            for size in (0, 1, 3):
                cases.append((path.name, source, f"{mode} {context} {size} {data}", expected))

run = subprocess.run(
    ["cargo", "run", "--quiet", "--locked", "--release", "-p", "otf-browser-page", "--example", "tree"],
    cwd=ROOT, input="".join(f"{case[2]}\n" for case in cases), stdout=subprocess.PIPE, encoding="utf-8")
if run.returncode:
    sys.exit(run.returncode)
results = run.stdout.split("\n")[:-1]
if len(results) != len(cases):
    sys.exit(f"{len(cases)} cases, but {len(results)} results")

failed = 0
different = {}
for (name, source, line, expected), result in zip(cases, results):
    found = bytes.fromhex(result).decode()
    same = found.rstrip("\n") == expected.rstrip("\n")
    if source in DIFFERENT:
        different[source] = DIFFERENT[source]
        if same:
            failed += 1
            print(f"✗ {name}: passes, so take it off the list: {source!r}")
    elif not same:
        failed += 1
        if failed <= 20:
            print(f"✗ {name} ({' '.join(line.split()[:3])})\n{source!r}\nexpected\n{expected}found\n{found}")

for source in DIFFERENT.keys() - different.keys():
    failed += 1
    print(f"✗ on the list, but not a test: {source!r}")

total = sum(case[1] not in DIFFERENT for case in cases)
print(f"{total - failed} of {total} tree-construction cases pass")
for reason, count in Counter(different.values()).items():
    print(f"  {count} tests differ, as they must: {reason}")
for reason, count in left_out.items():
    print(f"  {count} tests left out: {reason}")
sys.exit(bool(failed or not cases))
