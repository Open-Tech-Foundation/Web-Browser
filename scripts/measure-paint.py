#!/usr/bin/env python3
"""How long one thread needs to cover a window of 2000 by 1500 pixels, by what it is covered with.

    scripts/measure-paint.py

Each is drawn 20 times over itself, and the time of an empty page is taken away. This is what
`EFFECT` in `otf-browser-paint` comes from.
"""
import subprocess
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
COUNT = 20
STYLES = {
    "plain colour": "background: red",
    "clear colour": "background: #f008",
    "linear gradient": "background: linear-gradient(red, blue)",
    "radial gradient": "background: radial-gradient(red, blue)",
    "inset shadow": "box-shadow: inset 0 0 90px red",
    "opacity": "background: red; opacity: .5",
    "cut by corners": "border-radius: 99px; overflow: hidden",
}


def seconds(html):
    program = ROOT / "target/release/examples/picture"
    times = []
    for _ in range(3):
        start = time.monotonic()
        subprocess.run([program, "2.5"], input=html.encode(), stdout=subprocess.DEVNULL, check=True)
        times.append(time.monotonic() - start)
    return min(times)


subprocess.run(["cargo", "build", "-q", "--release", "--locked", "-p", "otf-browser-page", "--example", "picture"],
               cwd=ROOT, check=True)
empty = seconds("<p>")
for name, style in STYLES.items():
    inside = "<p style='height: 999px; background: red'></p>" if "overflow" in style else ""
    one = f"<div style='position: absolute; inset: 0; {style}'>{inside}</div>"
    print(f"{name:16} {(seconds(one * COUNT) - empty) / COUNT * 1000:6.1f} ms")
