#!/usr/bin/env python3
"""Compare what our keymap reader says of each key with what libxkbcommon says.

    scripts/check-keymaps.py [--built] [--all] [layout[:variant[:option]]]...

Needs libxkbcommon.so.0 and the layouts of xkb-data, which every Linux desktop has. The library
compiles real layouts, writes them out as a desktop would, and tells what each key means with
each modifier and in each layout. Only this test uses it, never the browser.

--built takes the program as it is, for a container without Rust. --all takes every layout and variant that is installed.
"""
import ctypes as c
import multiprocessing
import subprocess
import sys
import xml.etree.ElementTree
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROGRAM = ROOT / "target/debug/examples/keys"
LAYOUTS = [
    "us", "de", "fr", "us,ru::grp:alt_shift_toggle", "us:altgr-intl", "us:intl", "fr:bepo", "de:neo",
    "us:dvorak", "gb", "ch:fr", "br", "ca:multix", "cz", "pl", "se", "tr", "gr", "bg:phonetic", "ua", "il", "ara", "ir",
    "in:tam", "in:ben", "th", "jp", "kr", "am", "ge",
    "us,de,fr,ru::grp:caps_toggle,lv3:ralt_switch,compose:rctrl", "us::ctrl:nocaps,numpad:mac",
    "us::caps:shiftlock,altwin:swap_alt_win", "us,il::grp:win_space_toggle,grp_led:scroll,shift:both_capslock",
]


class Names(c.Structure):
    _fields_ = [(name, c.c_char_p) for name in ("rules", "model", "layout", "variant", "options")]


def library():
    x = c.CDLL("libxkbcommon.so.0")
    p, u = c.c_void_p, c.c_uint32
    for name, result, *arguments in (
        ("context_new", p, c.c_int), ("keymap_new_from_names", p, p, c.POINTER(Names), c.c_int),
        ("context_set_log_level", None, p, c.c_int),
        ("keymap_get_as_string", p, p, c.c_int), ("keymap_new_from_string", p, p, c.c_char_p, c.c_int, c.c_int),
        ("keysym_to_upper", u, u), ("keymap_num_layouts", u, p), ("keymap_key_repeats", c.c_int, p, u),
        ("keymap_min_keycode", u, p), ("keymap_max_keycode", u, p),
        ("state_new", p, p), ("state_update_mask", c.c_int, p, u, u, u, u, u, u),
        ("state_key_get_syms", c.c_int, p, u, c.POINTER(c.POINTER(u))),
        ("state_key_get_one_sym", u, p, u), ("state_key_get_utf8", c.c_int, p, u, c.c_char_p, c.c_size_t),
    ):
        function = getattr(x, "xkb_" + name)
        function.restype, function.argtypes = result, arguments
    return x


def has_unicode(x):
    """Whether the library goes by Unicode for capitals, as we do. It does since 1.8."""
    return x.xkb_keysym_to_upper(0x100017F) == ord("S")


def compiled(x, context, layout):
    """The text of a layout, as a desktop sends it."""
    name, variant, options = (layout.split(":", 2) + ["", ""])[:3]
    names = Names(None, None, name.encode(), variant.encode(), options.encode())
    keymap = x.xkb_keymap_new_from_names(context, c.byref(names), 0)
    return keymap and c.string_at(x.xkb_keymap_get_as_string(keymap, 1))


def check(layout):
    """What is wrong, how many meanings were compared, and the keys whose symbol has no known name."""
    x = library()
    context = x.xkb_context_new(0)
    x.xkb_context_set_log_level(context, 10)
    text = compiled(x, context, layout)
    if not text:
        return layout, None, 0, set()
    run = subprocess.run([PROGRAM], input=text + b"\0", capture_output=True)
    if run.returncode:
        return layout, [run.stderr.decode().strip()], 0, set()
    # As a program on that desktop would: from the text, not from the names.
    keymap = x.xkb_keymap_new_from_string(context, text, 1, 0)
    state = x.xkb_state_new(keymap)
    symbols, buffer = c.POINTER(c.c_uint32)(), c.create_string_buffer(64)
    groups = x.xkb_keymap_num_layouts(keymap) + 1
    lines = iter(run.stdout.decode().split("\n"))
    wrong, count, seen, unknown = [], 0, set(), set()
    has_capitals = has_unicode(x)
    for head in lines:
        if not head:
            break
        code, repeats = map(int, head.split())
        seen.add(code + 8)
        for group in range(groups):
            for modifiers in range(256):
                if modifiers & 2 and not has_capitals:
                    next(lines)
                    continue
                sets = [0, 0, 0]
                sets[modifiers % 3] = modifiers
                x.xkb_state_update_mask(state, *sets, 0, 0, group)
                number = x.xkb_state_key_get_syms(state, code + 8, c.byref(symbols))
                if number == 1:
                    ours = f"{x.xkb_state_key_get_one_sym(state, code + 8):x},"
                else:
                    ours = "".join(f"{symbols[at]:x}," for at in range(number))
                length = x.xkb_state_key_get_utf8(state, code + 8, buffer, 64)
                typed = buffer.raw[:length].decode()
                wanted = f"{ours} " + "".join(f"\\u{{{ord(char):x}}}" for char in typed)
                found = next(lines)
                count += 1
                if found == "unknown" and wanted == " ":
                    # Some versions of the library cut long names short, and then do not know them.
                    unknown.add(code)
                    continue
                if found.startswith("100a7e2,") and wanted.startswith("100027c,"):
                    # The capital of ɼ is newer than the tables of the library.
                    continue
                if found != wanted:
                    wrong.append(f"key {code}, layout {group}, modifiers {modifiers:#x}: {found!r}, not {wanted!r}")
        if code not in unknown and repeats != x.xkb_keymap_key_repeats(keymap, code + 8):
            wrong.append(f"key {code}: repeats is {repeats}")
    for code in range(x.xkb_keymap_min_keycode(keymap), x.xkb_keymap_max_keycode(keymap) + 1):
        if code not in seen and x.xkb_state_key_get_syms(state, code, c.byref(symbols)):
            wrong.append(f"key {code - 8} is missing")
    return layout, wrong, count, unknown


def installed():
    for base in ("/usr/share/X11/xkb", "/usr/share/xkeyboard-config-2"):
        rules = Path(base, "rules/evdev.xml")
        if rules.exists():
            for layout in xml.etree.ElementTree.parse(rules).iterfind("layoutList/layout"):
                name = layout.findtext("configItem/name")
                yield name
                for variant in layout.iterfind("variantList/variant/configItem/name"):
                    yield f"{name}:{variant.text}"
            return
    sys.exit("✗ needs xkb-data")


def main():
    arguments = [one for one in sys.argv[1:] if one != "--built"]
    everything = "--all" in arguments
    layouts = list(installed()) if everything else arguments or LAYOUTS
    if "--built" not in sys.argv:
        subprocess.run(["cargo", "build", "-q", "--locked", "-p", "otf-browser-os", "--example", "keys"],
                       cwd=ROOT, check=True)
    bad, total, absent, unknown = 0, 0, [], set()
    with multiprocessing.Pool(min(6, multiprocessing.cpu_count())) as pool:
        for layout, wrong, count, keys in pool.imap(check, layouts):
            total += count
            unknown |= keys
            if wrong is None:
                absent.append(layout)
            elif wrong:
                bad += 1
                print(f"✗ {layout}: {len(wrong)} wrong")
                print("\n".join(f"    {one}" for one in wrong[:6]))
    if absent:
        print(f"  the library cannot compile {', '.join(absent)}")
    if not has_unicode(library()):
        print("  without Caps Lock, as libxkbcommon before 1.8 has other rules for capitals")
    if unknown:
        print(f"  keys whose symbol neither of us knows: {', '.join(map(str, sorted(unknown)))}")
    good = len(layouts) - bad - len(absent)
    print(f"{'✗' if bad or not good else '✓'} keymaps: {good} of {len(layouts)} are right, {total} meanings of keys")
    sys.exit(bool(bad or not good))


if __name__ == "__main__":
    main()
