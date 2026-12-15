"""Checks that every quote in quotes/*.txt appears word for word in its Project Gutenberg source.

Each quote's source line ends with `[gutenberg <id>]`; the plain text of that book is downloaded
once into a cache folder. Both sides get the same typography normalization as claptap's text mode
(curly quotes, dashes) and whitespace collapsing, and `_italic_` markers are dropped, so a quote
only has to match the words and punctuation. Verse quotes join their lines with spaces.

Run from the repo root (plain Python 3, uses curl):
    python3 scripts/check_quotes.py [cache_dir]
"""

import pathlib
import re
import subprocess
import sys

SOURCE = re.compile(r"^-- (.+?) \[gutenberg (\d+)\]$")
TYPOGRAPHY = str.maketrans(
    {
        "‘": "'", "’": "'", "‚": "'", "‛": "'",
        "“": '"', "”": '"', "„": '"', "‟": '"', "«": '"', "»": '"',
        "‐": "-", "‑": "-", "‒": "-", "–": "-", "—": "-", "―": "-", "−": "-",
        "…": "...", "_": "", " ": " ",
    }
)


def normalize(text: str) -> str:
    text = text.translate(TYPOGRAPHY)
    # Footnote marks like `[330]`, and French spacing inside quotes and before marks.
    text = re.sub(r"\[\d+\]", "", text)
    text = " ".join(text.split())
    text = re.sub(r'" ', '"', text)
    text = re.sub(r' (["!?;:])', r"\1", text)
    return text


def quotes(path: pathlib.Path):
    entries = path.read_text(encoding="utf-8").split("\n\n")
    for entry in entries:
        lines = [l for l in entry.strip().splitlines() if not l.startswith("#")]
        if not lines:
            continue
        m = SOURCE.match(lines[-1])
        if not m or len(lines) < 2:
            yield None, " ".join(lines), None
            continue
        yield m.group(1), " ".join(lines[:-1]), int(m.group(2))


def book(cache: pathlib.Path, gid: int) -> str:
    path = cache / f"{gid}.txt"
    if not path.exists():
        url = f"https://www.gutenberg.org/cache/epub/{gid}/pg{gid}.txt"
        subprocess.run(["curl", "-sfL", "-o", str(path), url], check=True)
    return normalize(path.read_text(encoding="utf-8", errors="replace"))


def main() -> int:
    cache = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ".quotes-cache")
    cache.mkdir(exist_ok=True)
    bad = 0
    for path in sorted(pathlib.Path("quotes").glob("*.txt")):
        for source, text, gid in quotes(path):
            if gid is None:
                print(f"{path}: no `-- source [gutenberg <id>]` line: {text[:60]}")
                bad += 1
            elif normalize(text) not in book(cache, gid):
                print(f"{path}: not found in gutenberg {gid} ({source}): {text[:60]}")
                bad += 1
    print("all quotes found" if not bad else f"{bad} quote(s) not found")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
