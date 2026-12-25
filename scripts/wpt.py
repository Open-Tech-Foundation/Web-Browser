"""The files we use of Web Platform Tests, at a pinned commit, in target/wpt."""
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).parent.parent.resolve()
COMMIT = "ec7edc53e50c2a4068c288a6149747d318341f7c"
WPT = ROOT / "target/wpt"
FOLDERS = [
    "css/CSS2/floats",
    "css/CSS2/floats-clear",
    "css/CSS2/linebox",
    "css/CSS2/normal-flow",
    "css/CSS2/positioning",
    "css/css-align",
    "css/css-backgrounds/parsing",
    "css/css-borders/parsing",
    "css/css-box",
    "css/css-cascade",
    "css/css-color/parsing",
    "css/css-display/parsing",
    "css/css-flexbox",
    "css/css-fonts/parsing",
    "css/css-grid/abspos",
    "css/css-grid/alignment",
    "css/css-grid/grid-definition",
    "css/css-grid/grid-items",
    "css/css-grid/grid-model",
    "css/css-grid/implicit-grids",
    "css/css-grid/layout-algorithm",
    "css/css-grid/parsing",
    "css/css-grid/placement",
    "css/css-grid/support",
    "css/css-inline",
    "css/css-lists/parsing",
    "css/css-logical/parsing",
    "css/css-overflow",
    "css/css-position",
    "css/css-sizing",
    "css/css-tables/parsing",
    "css/css-text/line-breaking",
    "css/css-text/overflow-wrap",
    "css/css-text/parsing",
    "css/css-text/text-indent",
    "css/css-text/white-space",
    "css/css-ui/parsing",
    "css/css-variables",
    "css/css-writing-modes/parsing",
    "css/mediaqueries",
    "css/selectors/parsing",
    "css/support",
    "dom/nodes",
    "fonts",
    "html/syntax/parsing/resources",
]
# A string of JavaScript, without anything calculated in it.
STRING = r"""("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\$])*`)"""


def git(*args):
    subprocess.run(["git", "-C", WPT, *args], check=True, stdout=subprocess.DEVNULL)


def fetch():
    """Downloads them, once. Git checks each file by its hash, up to the commit."""
    done, state = WPT / ".done", " ".join([COMMIT, *FOLDERS])
    if done.exists() and done.read_text() == state:
        return WPT
    if not (WPT / ".git").exists():
        WPT.mkdir(parents=True, exist_ok=True)
        git("init", "--quiet", "--object-format=sha1")
        git("remote", "add", "origin", "https://github.com/web-platform-tests/wpt.git")
    git("sparse-checkout", "set", *FOLDERS)
    git("fetch", "--quiet", "--depth=1", "--filter=blob:none", "origin", COMMIT)
    git("checkout", "--quiet", "--detach", COMMIT)
    done.write_text(state)
    return WPT


def unquote(text):
    """The value of a string of JavaScript."""
    text = text[1:-1]
    simple = {"n": "\n", "t": "\t", "r": "\r", "f": "\f", "b": "\b", "v": "\v", "0": "\0", "\n": ""}

    def one(match):
        code = match[1] or match[2]
        return chr(int(code, 16)) if code else simple.get(match[3], match[3])
    return re.sub(r"\\(?:u([0-9a-fA-F]{4})|x([0-9a-fA-F]{2})|(.|\n))", one, text)


def without_comments(text):
    return re.sub(rf"{STRING}|//[^\n]*|/\*.*?\*/", lambda m: m[1] or "", text, flags=re.S)


def styles(questions):
    """Asks the example program for values. Each question is a property, a selector and a page."""
    lines = [f"800 600 {prop} {selector.encode().hex()} {page.encode().hex()}" for prop, selector, page in questions]
    run = subprocess.run(
        ["cargo", "run", "--quiet", "--locked", "--release", "-p", "otf-browser-page", "--example", "style"],
        cwd=ROOT, input="\n".join(lines) + "\n", stdout=subprocess.PIPE, encoding="utf-8")
    results = run.stdout.split("\n")[:-1]
    if run.returncode or len(results) != len(questions):
        raise SystemExit(f"{len(questions)} questions, but {len(results)} results; the next was {questions[len(results)]}")
    return results


def normal(value):
    """What a value comes to, however it was written, as far as the tests need it."""
    value = re.sub(r"/\*.*?\*/", " ", value).strip().lower()
    value = re.sub(r"\s*([,()])\s*", r"\1", re.sub(r"\s+", " ", value))
    for colour, name in {"0,128,0": "green", "255,0,0": "red", "0,0,255": "blue", "255,255,0": "yellow", "0,0,0": "black"}.items():
        value = value.replace(f"rgb({colour})", name)
    return re.sub(r"\d+(\.\d+)?e[+-]?\d+", lambda number: f"{float(number[0]):.15g}", value)
