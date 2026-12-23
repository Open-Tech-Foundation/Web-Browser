#!/usr/bin/env python3
"""Write the table of named character references from the HTML Standard's own
list, which the standard says will never change.

    scripts/make-entities.py
"""
import hashlib
import json
import urllib.request
from pathlib import Path

URL = "https://html.spec.whatwg.org/entities.json"
SHA256 = "d741d877ac77c4194c4ad526b5b4a19aef8dfe411ab840a466891cdbb9f362e6"
OUT = Path(__file__).parent.parent / "crates/otf-browser-html/src/entities.rs"

with urllib.request.urlopen(URL, timeout=30) as reply:
    data = reply.read()
if hashlib.sha256(data).hexdigest() != SHA256:
    raise SystemExit(f"{URL} is not the list this script knows")
rows = sorted((name.removeprefix("&"), entry["codepoints"]) for name, entry in json.loads(data).items())
lines = [f'    ("{name}", "{"".join(f"\\u{{{c:x}}}" for c in codes)}"),' for name, codes in rows]
OUT.write_text(f"""//! Named character references. Written by `tsr entities` from
//! <{URL}>. Do not edit.

/// Each name without its `&`, and what it stands for. Sorted by name.
#[rustfmt::skip]
pub(crate) static ENTITIES: [(&str, &str); {len(rows)}] = [
{chr(10).join(lines)}
];
""")
