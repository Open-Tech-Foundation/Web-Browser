"""The files we use of Web Platform Tests, at a pinned commit, in target/wpt."""
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).parent.parent.resolve()
COMMIT = "ec7edc53e50c2a4068c288a6149747d318341f7c"
WPT = ROOT / "target/wpt"
FOLDERS = [
    "css/css-cascade",
    "css/css-variables",
    "css/mediaqueries",
    "css/selectors/parsing",
    "dom/nodes",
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
