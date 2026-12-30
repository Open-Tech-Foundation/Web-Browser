#!/usr/bin/env python3
"""Write the names of key symbols, and their characters, from the header of libxkbcommon.

    scripts/make-keysyms.py
"""
import hashlib
import re
import urllib.request
from pathlib import Path

VERSION = "1.13.2"
URL = ("https://raw.githubusercontent.com/xkbcommon/libxkbcommon/"
       f"xkbcommon-{VERSION}/include/xkbcommon/xkbcommon-keysyms.h")
SHA256 = "13023369f65a17411606084e3e09557b4886aeb15f89affba4aaa86490a463f3"
OUT = Path(__file__).parent.parent / "crates/otf-browser-os/src/keyboard/names.rs"

with urllib.request.urlopen(URL, timeout=30) as reply:
    data = reply.read()
if hashlib.sha256(data).hexdigest() != SHA256:
    raise SystemExit(f"{URL} is not the header this script knows")
names, chars = {}, {}
for line in data.decode().splitlines():
    found = re.match(r"#define XKB_KEY_(\w+)\s+0x([0-9a-f]+)\s*(?:/\*(.*)\*/)?", line)
    if not found:
        continue
    name, number, note = found[1], int(found[2], 16), found[3] or ""
    names[name] = number
    # The characters of Latin-1 and of Unicode are in the number itself. A note in brackets
    # tells of a character that the symbol only resembles; it is typed all the same.
    char = re.match(r"\s*\(?U\+([0-9A-F]+)", note)
    if char and 0x100 <= number < 0xFD00:
        chars.setdefault(number, int(char[1], 16))
# The header names brackets that Unicode has given up. The library types the ones for mathematics.
chars |= {names["leftanglebracket"]: 0x27E8, names["rightanglebracket"]: 0x27E9}


def table(rows):
    return "\n".join(f"    {row}," for row in rows)


names_, chars_ = sorted(names.items()), sorted(chars.items())
OUT.write_text(f"""//! The names of key symbols, and the characters of the old ones. Written by `tsr keysyms`
//! from the header of libxkbcommon {VERSION}, whose licence is MIT:
//! <{URL}>. Do not edit.

/// Each name and its number. Sorted by name.
#[rustfmt::skip]
pub(super) static NAMES: [(&str, u32); {len(names_)}] = [
{table(f'("{name}", 0x{number:x})' for name, number in names_)}
];

/// Each symbol whose number does not hold its character, and the character. Sorted by number.
#[rustfmt::skip]
pub(super) static CHARS: [(u32, char); {len(chars_)}] = [
{table(f"(0x{number:x}, '{chr(92)}u{{{char:x}}}')" for number, char in chars_)}
];
""")
