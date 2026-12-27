"""Check publishable files for common secrets, local artifacts and broken Markdown links."""

import re
import subprocess
import sys
from pathlib import Path
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]
PATTERNS = {
    "private key": re.compile(
        r"-----BEGIN (?:RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----"
    ),
    "GitHub token": re.compile(
        r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{30,})\b"
    ),
    "cloud access key": re.compile(r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b"),
    "JWT": re.compile(
        r"\beyJ[A-Za-z0-9_-]{12,}\.eyJ[A-Za-z0-9_-]{12,}\.[A-Za-z0-9_-]{12,}"
    ),
    "secret assignment": re.compile(
        r"""(?i)(?:api[_-]?secret|password|access[_-]?token|signing[_-]?key)\s*[:=]\s*["']([^"'\s]{20,})["']"""
    ),
    "machine path": re.compile(r"(?i)[A-Z]:[/\\](?:Users[/\\][^/\\\s]+|Projects)[/\\]"),
}
BAD_SUFFIXES = (".pem", ".key", ".p12", ".pfx", ".sqlite", ".sqlite3", ".db", ".log")


def main() -> int:
    raw = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"],
        cwd=ROOT,
    )
    files = [p.decode("utf-8") for p in raw.split(b"\0") if p]
    problems = []
    for name in files:
        path = ROOT / name
        if not path.is_file():
            continue
        if (
            path.name == ".env"
            or path.name.startswith(".env.")
            and path.name != ".env.example"
            or name.lower().endswith(BAD_SUFFIXES)
            or any(
                part in {"node_modules", "target", ".venv", ".toolchain"}
                for part in path.parts
            )
        ):
            problems.append(f"{name}: prohibited local artifact")
            continue
        try:
            content = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        for label, pattern in PATTERNS.items():
            for match in pattern.finditer(content):
                line = content.count("\n", 0, match.start()) + 1
                problems.append(f"{name}:{line}: possible {label}")
        if path.suffix.lower() == ".md":
            for target in re.findall(r"\[[^\]\n]+\]\(([^)\s]+)\)", content):
                url = urlsplit(target)
                if url.scheme or url.netloc or not url.path:
                    continue
                if not (path.parent / unquote(url.path)).exists():
                    problems.append(f"{name}: missing link target {url.path}")
    for problem in problems:
        print(problem)
    print(f"Checked {len(files)} publishable files; {len(problems)} findings.")
    return bool(problems)


if __name__ == "__main__":
    sys.exit(main())
