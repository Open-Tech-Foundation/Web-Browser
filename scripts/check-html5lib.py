#!/usr/bin/env python3
"""Run the html5lib tokeniser tests, with the input whole and in pieces of one,
two and three characters. Tokens and errors must match, with their places.

    scripts/check-html5lib.py

Downloads the tests once, at a pinned commit, to target/html5lib.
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
COMMIT = "c5495c539ca8a79c3c5107f5f14010bcff9a35d5"
SHA256 = "b900a3c3c4b942498a8d272aebef3c113b81b2f5c4ba36eb0333a642e937f622"
ARCHIVE = ROOT / f"target/html5lib/{COMMIT}.tar.gz"
MODES = {"Data state": "data", "RCDATA state": "rcdata", "RAWTEXT state": "rawtext",
         "Script data state": "script", "PLAINTEXT state": "plaintext",
         "CDATA section state": "cdata"}
SURROGATE = re.compile("[\ud800-\udfff]")

if not ARCHIVE.exists():
    url = f"https://codeload.github.com/html5lib/html5lib-tests/tar.gz/{COMMIT}"
    with urllib.request.urlopen(url, timeout=60) as reply:
        data = reply.read()
    ARCHIVE.parent.mkdir(parents=True, exist_ok=True)
    ARCHIVE.write_bytes(data)
data = ARCHIVE.read_bytes()
if hashlib.sha256(data).hexdigest() != SHA256:
    sys.exit(f"{ARCHIVE} is not what was expected; delete it and try again")

skipped = Counter()
corrected = 0
cases = []
with tarfile.open(fileobj=io.BytesIO(data)) as archive:
    for member in archive:
        path = Path(member.name)
        if path.parent.name != "tokenizer" or path.suffix != ".test":
            continue
        # The only member that is not "tests" is for parsers that make XML.
        for test in json.load(archive.extractfile(member)).get("tests", []):
            source, output = test["input"], test["output"]
            if test.get("doubleEscaped"):
                unescape = lambda text: re.sub(r"\\u([0-9A-Fa-f]{4})", lambda m: chr(int(m[1], 16)), text)
                source = unescape(source)
                output = json.loads(json.dumps(output), object_hook=lambda d: {unescape(k): v for k, v in d.items()})
                output = [[unescape(v) if isinstance(v, str) else v for v in token] for token in output]
            if SURROGATE.search(source):
                # Only a script could write one, and our text is UTF-8.
                skipped["half of a surrogate pair, which UTF-8 cannot hold"] += 1
                continue
            errors = [[e["code"], e["line"], e["col"]] for e in test.get("errors", [])]
            if errors == [["eof-in-processing-instruction", 1, 4]] and len(source) > 3:
                # `<?a` ends at column 4, and so, says the suite, does `<?a a`.
                # The place was copied from one to the other.
                errors[0][2] = len(source) + 1
                corrected += 1
            for state in test.get("initialStates", ["Data state"]):
                for size in (0, 1, 2, 3):
                    line = f"{MODES[state]} {test.get('lastStartTag', '-')} {size} {source.encode().hex()}"
                    cases.append((f"{path.name}: {test['description']} ({state}, pieces of {size or 'all'})",
                                  line, source, output, errors))

run = subprocess.run(
    ["cargo", "run", "--quiet", "--locked", "--release", "-p", "otf-browser-html", "--example", "tokens"],
    cwd=ROOT, input="".join(f"{case[1]}\n" for case in cases), stdout=subprocess.PIPE, encoding="utf-8")
if run.returncode:
    sys.exit(run.returncode)
results = run.stdout.split("\n")[:-1]
if len(results) != len(cases):
    sys.exit(f"{len(cases)} cases, but {len(results)} results")

failed = 0
for (name, _, source, output, errors), result in zip(cases, results):
    tokens, found = json.loads(result)
    joined = []
    for token in tokens:
        if token[0] == "Character" and joined and joined[-1][0] == "Character":
            joined[-1][1] += token[1]
        else:
            joined.append(token)
    if joined != output + [["EndOfFile"]] or sorted(found) != sorted(errors):
        failed += 1
        if failed <= 20:
            print(f"✗ {name}\n  input    {source!r}\n  expected {output} {errors}\n  found    {joined} {found}")

print(f"{len(cases) - failed} of {len(cases)} html5lib tokeniser cases pass")
for reason, count in skipped.items():
    print(f"  {count} tests left out: {reason}")
print(f"  {corrected} tests corrected: they give the end of `<?a a` as that of `<?a`")
sys.exit(bool(failed or not cases))
