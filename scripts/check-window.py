#!/usr/bin/env python3
"""Open real windows on a desktop that nobody sees, at several scales.

    scripts/check-window.py [--built]

Needs Weston or KWin. It starts one without a screen, in a folder of its own, so the desktop
of the user is never touched, and runs programs there: `examples/window.rs` of `otf-browser-os`,
and `examples/show.rs` of `otf-browser-page`, which shows pages. --built takes the programs
as they are, for a container without Rust.
"""
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# A bus that starts no services: those of the user's desktop would run on after the test.
BUS = """<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:tmpdir=.</listen><policy context="default">
<allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/>
</policy></busconfig>"""
# Each program, its crate, what it is started with, and what it prints.
PROGRAMS = [
    ("window", "otf-browser-os", [],
     ["connected", "has a size", *["is shown"] * 20, "is quiet", "is woken", "refuses a wrong size",
      "the second has a size", "the second is shown", "the first is closed", "done"]),
    ("show", "otf-browser-page", ["--check"],
     ["the page is shown", "it is scrolled", "a page that never ends holds up no window", "done"]),
]


def desktops():
    """How to start each one, and its name."""
    if shutil.which("weston"):
        for scale in ("1", "2"):
            yield f"Weston at {scale}×", ["weston", "--backend=headless", "--socket=test", "--idle-time=0",
                                          "--width=1280", "--height=800", f"--scale={scale}"]
    if shutil.which("kwin_wayland") and shutil.which("dbus-run-session"):
        for scale in ("1", "1.5"):
            yield f"KWin at {scale}×", ["dbus-run-session", "--config-file=bus.conf", "--", "kwin_wayland", "--virtual", "--socket", "test",
                                        "--no-lockscreen", "--no-global-shortcuts", "--width", "1280", "--height",
                                        "800", "--scale", scale]


def stop(desktop):
    """Ends a desktop, which leads a session of its own, and all that it started. Comes back when
    nothing of it is left to write into its folder."""
    for signal, seconds in ((15, 10), (9, 5)):
        end = time.monotonic() + seconds
        try:
            os.killpg(desktop.pid, signal)
            while time.monotonic() < end:
                # Its number is not given to others while one of the group is there.
                desktop.poll()
                os.killpg(desktop.pid, 0)
                time.sleep(0.02)
        except ProcessLookupError:
            return


def check(command, program, arguments, expected):
    with tempfile.TemporaryDirectory(prefix="otf-window-") as folder:
        env = {"PATH": os.environ["PATH"], "HOME": folder, "XDG_RUNTIME_DIR": folder, "LANG": "C.UTF-8",
               "XDG_CONFIG_HOME": folder, "QT_QPA_PLATFORM": "offscreen", "KWIN_COMPOSE": "Q"}
        Path(folder, "bus.conf").write_text(BUS)
        with open(f"{folder}/log", "w+") as log:
            desktop = subprocess.Popen(command, env=env, stdout=log, stderr=log, cwd=folder,
                                       start_new_session=True)
            try:
                end = time.monotonic() + 20
                while not os.path.exists(f"{folder}/test") and desktop.poll() is None and time.monotonic() < end:
                    time.sleep(0.05)
                run = subprocess.run([program, *arguments], env=env | {"WAYLAND_DISPLAY": "test"}, timeout=60,
                                     capture_output=True, text=True)
            finally:
                stop(desktop)
            if run.returncode == 0 and run.stdout.split("\n")[:-1] == expected:
                return None
            log.seek(0)
            return f"{run.stdout}{run.stderr}\n--- the desktop\n{log.read()[-2000:]}"


def main():
    if "--built" not in sys.argv:
        for name, crate, *_ in PROGRAMS:
            subprocess.run(["cargo", "build", "-q", "--locked", "-p", crate, "--example", name], cwd=ROOT, check=True)
    found = list(desktops())
    if not found:
        sys.exit("✗ needs Weston or KWin")
    failed = False
    for name, command in found:
        for program, _, arguments, expected in PROGRAMS:
            problem = check(command, ROOT / f"target/debug/examples/{program}", arguments, expected)
            print(f"{'✗' if problem else '✓'} {program} on {name}")
            if problem:
                failed = True
                print(problem)
    sys.exit(failed)


if __name__ == "__main__":
    main()
