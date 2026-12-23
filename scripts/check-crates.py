#!/usr/bin/env python3
"""Check the crates against docs/ARCHITECTURE.md: what may depend on what (§3
and §7.2), and where `unsafe` may be (R7).

    scripts/check-crates.py [root]

A crate not named here fails, so a new one is placed on purpose.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).parent.parent).resolve()

# The process each crate runs in. `shared` crates run in all of them.
GROUPS = {
    "browser": ["otf-browser", "otf-browser-core", "otf-browser-app", "otf-browser-ui",
                "otf-browser-ui-macros", "otf-browser-store"],
    "network": ["otf-browser-net"],
    "page": ["otf-browser-page", "otf-browser-html", "otf-browser-dom", "otf-browser-css",
             "otf-browser-style", "otf-browser-layout", "otf-browser-paint",
             "otf-browser-script"],
    "shared": ["otf-browser-ipc", "otf-browser-os"],
}
GROUP = {name: group for group, names in GROUPS.items() for name in names}
# These do no I/O and know nothing of processes.
PURE = {"otf-browser-html", "otf-browser-dom", "otf-browser-css", "otf-browser-style",
        "otf-browser-layout", "otf-browser-paint"}
# Which engines an engine may use (§7.2), directly or not. `page` runs them all.
ENGINES = {
    "html": set(), "css": set(), "dom": set(),
    "style": {"css", "dom"},
    "layout": {"css", "dom", "style"},
    "paint": {"css", "dom", "style", "layout"},
    "script": {"dom"},
}
ENGINES = {f"otf-browser-{name}": {f"otf-browser-{used}" for used in uses}
           for name, uses in ENGINES.items()}
MAY_BE_UNSAFE = "otf-browser-os"

errors = []
meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version=1", "--locked", "--all-features"],
    cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout)
packages = {p["id"]: p for p in meta["packages"]}
members = set(meta["workspace_members"])
# What ships: normal and build dependencies, not those of tests.
edges = {
    node["id"]: [d["pkg"] for d in node["deps"]
                 if any(k["kind"] in (None, "build") for k in d["dep_kinds"])]
    for node in meta["resolve"]["nodes"]
}


def reached(start):
    seen, todo = set(), [start]
    while todo:
        for package in edges[todo.pop()]:
            if package not in seen:
                seen.add(package)
                todo.append(package)
    return seen


for member in sorted(members):
    package = packages[member]
    name = package["name"]
    folder = Path(package["manifest_path"]).parent
    found = []

    group = GROUP.get(name)
    if group is None:
        found.append("not in ARCHITECTURE §3; add it there and to this script")
    else:
        for other in sorted(packages[p]["name"] for p in reached(member) & members):
            to = GROUP.get(other)
            if to not in (group, "shared"):
                found.append(f"runs in the {group} process, so it cannot depend on {other} ({to})")
            elif name in PURE and to == "shared":
                found.append(f"does no I/O, so it cannot depend on {other}")
            elif to == "page" and name in ENGINES and other not in ENGINES[name]:
                found.append(f"cannot depend on {other} (ARCHITECTURE §7.2)")

    manifest = (folder / "Cargo.toml").read_text()
    if not re.search(r"^\[lints\]\nworkspace = true$", manifest, re.M):
        found.append("does not inherit the workspace lints")

    if name != MAY_BE_UNSAFE:
        for target in package["targets"]:
            if set(target["kind"]) & {"test", "bench", "example"}:
                continue
            path = Path(target["src_path"])
            if not re.search(r"^#!\[forbid\(unsafe_code\)\]$", path.read_text(), re.M):
                found.append(f"{path.relative_to(folder)}: no #![forbid(unsafe_code)]")
        # Tests, benchmarks and examples are under `deny`, which an attribute
        # could lift.
        for path in sorted(folder.rglob("*.rs")):
            if re.search(r"\b(allow|expect|warn)\s*\([^)]*\bunsafe_code\b", path.read_text()):
                found.append(f"{path.relative_to(folder)}: lifts the ban on `unsafe`")

    print(f"{'✗' if found else '✓'} {name}")
    errors += [f"{name}: {e}" for e in found]

if errors:
    print("\n".join(errors), file=sys.stderr)
sys.exit(bool(errors))
