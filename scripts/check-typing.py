#!/usr/bin/env python3
"""Press keys on a desktop that nobody sees, and check what a window of ours types.

    scripts/check-typing.py [--built]

Needs KWin, the one desktop that lets a test press keys without a plugin of its own. The
layouts are German and Russian, with Alt and Shift to switch between them. --built takes the program as it is, for a container without Rust.
"""
import os
import select
import socket
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
sys.dont_write_bytecode = True
desktop_of = __import__("check-window")

SHIFT, ALT, ALTGR, CONTROL, CAPS, ESCAPE = 42, 56, 100, 29, 58, 1
Y, Q, E, C, S, THREE = 21, 16, 18, 46, 31, 4
# Keys that are down together, and what the last one types.
STEPS = [
    ([Y], "z"), ([SHIFT, Y], "Z"), ([ALTGR, Q], "@"), ([ALTGR, E], "€"), ([SHIFT, THREE], "§"),
    ([CONTROL, C], "\x03"), ([CAPS], ""), ([S], "S"), ([SHIFT, S], "s"), ([CAPS], ""), ([S], "s"),
    ([ALT, SHIFT], None), ([S], "ы"), ([SHIFT, S], "Ы"), ([CONTROL, C], "\x03"),
    ([ALT, SHIFT], None), ([S], "s"),
]


class Hand:
    """Presses keys, through a protocol that KWin has for tests. It speaks Wayland by itself,
    so that the test does not depend on the code that it tests."""

    def __init__(self, path):
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.connect(path)
        self.send(1, 1, struct.pack("I", 2))  # wl_display.get_registry
        self.send(1, 0, struct.pack("I", 3))  # wl_display.sync
        data, name = b"", None
        while name is None:
            data += self.socket.recv(65536)
            while len(data) >= 8:
                sender, word = struct.unpack_from("II", data)
                size = word >> 16
                if len(data) < size:
                    break
                body, data = data[8:size], data[size:]
                if sender == 2 and body[8:8 + struct.unpack_from("I", body, 4)[0] - 1] == b"org_kde_kwin_fake_input":
                    name = struct.unpack_from("I", body)[0]
                if sender == 3 and name is None:
                    sys.exit("✗ this KWin lets no test press keys")
        interface = b"org_kde_kwin_fake_input\0"
        self.send(2, 0, struct.pack("II", name, len(interface)) + interface + struct.pack("II", 4, 4))
        text = struct.pack("I", 5) + b"test\0\0\0\0"
        self.send(4, 0, text + text)  # authenticate

    def send(self, target, request, body):
        self.socket.sendall(struct.pack("II", target, (8 + len(body)) << 16 | request) + body)

    def key(self, code, is_down):
        self.send(4, 10, struct.pack("II", code, is_down))

    def press(self, *codes, hold=0.0):
        for code in codes:
            self.key(code, 1)
        time.sleep(hold)
        for code in reversed(codes):
            self.key(code, 0)


def check(folder, program, env):
    (hand, end) = Hand(f"{folder}/test"), time.monotonic() + 15
    run = subprocess.Popen([program], env=env | {"WAYLAND_DISPLAY": "test"}, stdout=subprocess.PIPE, text=True)
    lines = []

    def read(until):
        while time.monotonic() < end and not any(until(line) for line in lines):
            if select.select([run.stdout], [], [], 0.2)[0]:
                line = run.stdout.readline()
                if not line:
                    return
                lines.append(line.rstrip("\n"))
    try:
        read(lambda line: line == "ready")
        for codes, _ in STEPS:
            hand.press(*codes)
        hand.press(E, hold=1.2)
        hand.press(ESCAPE)
        read(lambda line: line.startswith("1 "))
    finally:
        run.kill()
        run.wait()
    # Rust writes text with escapes, as in "\u{3}".
    def quoted(text):
        return '"' + "".join(f"\\u{{{ord(c):x}}}" if c < " " else c for c in text) + '"'
    found = [line for line in lines[1:] if " Down " in line]
    wanted = []
    for codes, text in STEPS:
        wanted += [f'{code} Down ""' for code in codes[:-1]]
        wanted.append(f"{codes[-1]} Down {quoted(text or '')}")
    wanted += [f'{E} Down "e"', f"{ESCAPE} Down {quoted(chr(27))}"]
    repeated = [line for line in lines if " Repeated " in line]
    problems = [f"{one!r}, not {other!r}" for one, other in zip(found, wanted) if one != other]
    if len(found) != len(wanted):
        problems.append(f"{len(found)} keys, not {len(wanted)}")
    if len(repeated) < 5 or set(repeated) != {f'{E} Repeated "e"'}:
        problems.append(f"repeated: {repeated}")
    return problems


def main():
    if "--built" not in sys.argv:
        subprocess.run(["cargo", "build", "-q", "--locked", "-p", "otf-browser-os", "--example", "typing"],
                       cwd=ROOT, check=True)
    commands = [command for name, command in desktop_of.desktops() if name == "KWin at 1×"]
    if not commands:
        sys.exit("✗ needs KWin")
    with tempfile.TemporaryDirectory(prefix="otf-typing-") as folder:
        env = {"PATH": os.environ["PATH"], "HOME": folder, "XDG_RUNTIME_DIR": folder, "LANG": "C.UTF-8",
               "XDG_CONFIG_HOME": folder, "QT_QPA_PLATFORM": "offscreen", "KWIN_COMPOSE": "Q",
               "KWIN_WAYLAND_NO_PERMISSION_CHECKS": "1"}
        Path(folder, "bus.conf").write_text(desktop_of.BUS)
        Path(folder, "kxkbrc").write_text("[Layout]\nUse=true\nLayoutList=de,ru\nVariantList=,\n"
                                          "ResetOldOptions=true\nOptions=grp:alt_shift_toggle\n")
        Path(folder, "kcminputrc").write_text("[Keyboard]\nKeyRepeat=repeat\nRepeatDelay=300\nRepeatRate=20\n")
        with open(f"{folder}/log", "w+") as log:
            desktop = subprocess.Popen(commands[0], env=env, stdout=log, stderr=log, cwd=folder,
                                       start_new_session=True)
            try:
                end = time.monotonic() + 20
                while not os.path.exists(f"{folder}/test") and desktop.poll() is None and time.monotonic() < end:
                    time.sleep(0.05)
                problems = check(folder, ROOT / "target/debug/examples/typing", env)
            finally:
                try:
                    os.killpg(desktop.pid, 15)
                except ProcessLookupError:
                    pass
                desktop.wait(10)
    for problem in problems:
        print(f"    {problem}")
    print(f"{'✗' if problems else '✓'} typing on KWin, in German and Russian")
    sys.exit(bool(problems))


if __name__ == "__main__":
    main()
