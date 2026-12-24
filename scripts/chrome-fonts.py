#!/usr/bin/env python3
"""Measure what Chrome makes of the ascent and descent of a font.

It sets a letter in many sizes, with fonts of known metrics, and compares the top and the
bottom of its inline box, seen from the baseline, with the exact values and with those
rounded to whole pixels. Needs Chrome, like `check-chrome.py`.
"""
import importlib.util
import math
import sys
from pathlib import Path

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("chrome", Path(__file__).parent / "check-chrome.py")
chrome = importlib.util.module_from_spec(spec)
spec.loader.exec_module(chrome)

SIZES = [size / 4 for size in range(32, 161)]
METRICS = [(1.069, 0.293), (0.8, 0.2), (0.905, 0.212), (0.75, 0.45), (1.0, 0.0)]


def main():
    program = chrome.find_chrome()
    plain, ways = chrome.FONT, {"exact": 0, "rounded": 0, "rounded, with the shift": 0}
    total, normal = 0, {"sum of rounded": 0, "sum rounded": 0, "exact": 0}
    for ascent, descent in METRICS:
        chrome.FONT = chrome.with_metrics(plain, ascent, descent)
        # The box without a height stands on the baseline.
        pages = [
            f'<!DOCTYPE html><html style="{chrome.TEXT}"><body id=body style="margin:0">'
            f'<div id=line style="font-size:{size}px;line-height:normal"><span id=x>x</span>'
            '<i id=base style="display:inline-block;width:1px;height:0"></i></div></body></html>'
            for size in SIZES]
        for size, found in zip(SIZES, chrome.chrome(program, pages)):
            baseline = found["base"][1]
            up, down = baseline - found["x"][1], found["x"][1] + found["x"][3] - baseline
            exact = ascent * size, descent * size
            half_up = [math.floor(part + 0.5) for part in exact]
            total += 1
            close = lambda values: all(abs(a - b) < 0.02 for a, b in zip((up, down), values))
            ways["exact"] += close(exact)
            ways["rounded"] += close(half_up)
            # If that makes the descent smaller, Chrome takes a pixel from the ascent for it.
            shift = half_up[1] < exact[1] - 1e-6 and half_up[0] >= 1
            shifted = [half_up[0] - shift, half_up[1] + shift]
            ways["rounded, with the shift"] += close(shifted)
            height = found["line"][3]
            normal["sum of rounded"] += abs(height - sum(half_up)) < 0.02
            normal["sum rounded"] += abs(height - math.floor(sum(exact) + 0.5)) < 0.02
            normal["exact"] += abs(height - sum(exact)) < 0.02
            if not close(shifted):
                print(f"size {size}, metrics {ascent} and {descent}: {up} and {down}, not {shifted}")
    print(f"{total} cases. Ascent and descent are: " + ", ".join(f"{k} in {v}" for k, v in ways.items()))
    print("With line-height: normal the line is: " + ", ".join(f"{k} in {v}" for k, v in normal.items()))


main()
