#!/usr/bin/env python3
"""Break each rule on purpose, in a copy of the repository, and see that the
checks notice. A check that never fails proves nothing.

    scripts/test-checks.py
"""
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).parent.parent.resolve()
KEEP = ["Cargo.toml", "Cargo.lock", "crates", "docs", "scripts", "LICENSE",
        *[p.name for p in ROOT.glob("*.md")]]


def edit(path, change):
    path.write_text(change(path.read_text()))


def add_crate(root, name, deps=(), body="#![forbid(unsafe_code)]\n"):
    folder = root / "crates" / name
    # In place of the real one, if there is one.
    shutil.rmtree(folder, ignore_errors=True)
    (folder / "src").mkdir(parents=True)
    source = (root / "crates/otf-browser-os/Cargo.toml").read_text()
    manifest = source.replace('name = "otf-browser-os"', f'name = "{name}"')
    (folder / "Cargo.toml").write_text(manifest)
    (folder / "src/lib.rs").write_text(f"//! Test.\n{body}")
    if f'"crates/{name}"' not in (root / "Cargo.toml").read_text():
        edit(root / "Cargo.toml", lambda t: t.replace("members = [", f'members = [\n    "crates/{name}",', 1))
    for dep in deps:
        depend(root, name, dep)


def depend(root, name, dep):
    edit(root / f"crates/{name}/Cargo.toml",
         lambda t: t.replace("[lints]", f'[dependencies.{dep}]\npath = "../{dep}"\n\n[lints]', 1))


def page_code_in_browser(root):
    add_crate(root, "otf-browser-html")
    depend(root, "otf-browser", "otf-browser-html")


def page_code_in_browser_indirectly(root):
    add_crate(root, "otf-browser-html")
    # The step between is a mistake as well; the browser must be named too.
    add_crate(root, "otf-browser-core", ["otf-browser-html"])
    depend(root, "otf-browser", "otf-browser-core")


def io_in_layout(root):
    add_crate(root, "otf-browser-layout", ["otf-browser-os"])


def engine_uses_wrong_engine(root):
    add_crate(root, "otf-browser-dom")
    add_crate(root, "otf-browser-html", ["otf-browser-dom"])


def unknown_crate(root):
    add_crate(root, "otf-browser-misc")


def no_forbid(root):
    edit(root / "crates/otf-browser/src/main.rs", lambda t: t.replace("#![forbid(unsafe_code)]", ""))


def forbid_in_comment(root):
    edit(root / "crates/otf-browser/src/main.rs",
         lambda t: t.replace("#![forbid(unsafe_code)]", "// #![forbid(unsafe_code)]"))


def lifted_in_test(root):
    folder = root / "crates/otf-browser/tests"
    folder.mkdir()
    (folder / "t.rs").write_text('//! Test.\n#![allow(dead_code, unsafe_code, reason = "x")]\n')


def no_lints(root):
    edit(root / "crates/otf-browser/Cargo.toml", lambda t: t.replace("[lints]\nworkspace = true\n", ""))


def allowed(root):
    """What must pass: a page crate on shared code, and tests that go further."""
    add_crate(root, "otf-browser-html")
    add_crate(root, "otf-browser-page", ["otf-browser-html", "otf-browser-os"])
    add_crate(root, "otf-browser-dom")
    add_crate(root, "otf-browser-style", ["otf-browser-dom"])
    add_crate(root, "otf-browser-layout", ["otf-browser-style"])
    edit(root / "crates/otf-browser/Cargo.toml", lambda t: t.replace(
        "[lints]", '[dev-dependencies.otf-browser-html]\npath = "../otf-browser-html"\n\n[lints]', 1))


def dead_link(root):
    edit(root / "README.md", lambda t: t + "\n[x](docs/NOPE.md)\n")


def dead_numbers(root):
    edit(root / "README.md", lambda t: t + "\nD999, Q999, M999, R999 and SPEC §99.\n")


CRATES, DOCS = "check-crates.py", "check-docs.py"
CASES = [
    (CRATES, page_code_in_browser, [r"otf-browser: .*cannot depend on otf-browser-html"]),
    (CRATES, page_code_in_browser_indirectly, [r"otf-browser: .*cannot depend on otf-browser-html"]),
    (CRATES, io_in_layout, [r"otf-browser-layout: does no I/O"]),
    (CRATES, engine_uses_wrong_engine, [r"otf-browser-html: cannot depend on otf-browser-dom"]),
    (CRATES, unknown_crate, [r"otf-browser-misc: not in ARCHITECTURE"]),
    (CRATES, no_forbid, [r"otf-browser: src/main\.rs: no #!\[forbid"]),
    (CRATES, forbid_in_comment, [r"otf-browser: src/main\.rs: no #!\[forbid"]),
    (CRATES, lifted_in_test, [r"tests/t\.rs: lifts the ban"]),
    (CRATES, no_lints, [r"otf-browser: does not inherit"]),
    (CRATES, allowed, None),
    (DOCS, dead_link, [r"no such file: docs/NOPE\.md"]),
    (DOCS, dead_numbers, [r"D999", r"Q999", r"M999", r"R999", r"no section 99"]),
]

failed = 0
for script, breaks, expected in CASES:
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        for name in KEEP:
            source = ROOT / name
            (shutil.copytree if source.is_dir() else shutil.copy)(source, root / name)
        breaks(root)
        if script == CRATES:
            subprocess.run(["cargo", "generate-lockfile", "--offline", "--quiet"], cwd=root, check=True)
        run = subprocess.run([sys.executable, "-I", ROOT / "scripts" / script, root],
                             capture_output=True, text=True)
        output = run.stdout + run.stderr
        if expected is None:
            ok = run.returncode == 0
        else:
            ok = run.returncode == 1 and all(re.search(e, output) for e in expected)
        print(f"{'✓' if ok else '✗'} {breaks.__name__}")
        if not ok:
            failed += 1
            print(output, file=sys.stderr)
sys.exit(bool(failed))
