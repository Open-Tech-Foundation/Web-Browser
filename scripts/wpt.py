"""The files we use of Web Platform Tests, at a pinned commit, in target/wpt."""
import subprocess
from pathlib import Path

ROOT = Path(__file__).parent.parent.resolve()
COMMIT = "ec7edc53e50c2a4068c288a6149747d318341f7c"
WPT = ROOT / "target/wpt"
FOLDERS = ["css/selectors/parsing", "dom/nodes", "html/syntax/parsing/resources"]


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
