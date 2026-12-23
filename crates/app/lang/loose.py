#!/usr/bin/env python3
"""Lists text in the app that is not translated yet. A guess: some of it is not for people.

Usage: python3 crates/app/lang/loose.py [file.rs ...]
"""
import pathlib, re, sys

here = pathlib.Path(__file__).resolve().parent.parent / "src"
files = [pathlib.Path(f) for f in sys.argv[1:]] or sorted(here.rglob("*.rs"))
for f in files:
    if f.name in ("tests.rs", "shots.rs", "lang.rs"):
        continue
    for n, line in enumerate(f.read_text().splitlines(), 1):
        if line.strip().startswith("//") or "expect(" in line:
            continue
        for m in re.finditer(r'"((?:[^"\\]|\\.)*)"', line):
            text, before = m[1], line[:m.start()]
            if not re.search(r"[A-Z][a-z]|[a-z]{2} [a-z]|^[a-z]{3,}$", text):
                continue
            if re.search(r"(\bt|\bk|\btx|\btf!|\bsay|id_salt|unique|\bwith|include_str!|\.edit)\($", before) or re.search(r"\btx\(\"[^\"]*\", $", before):
                continue
            print(f"{f.relative_to(here) if f.is_absolute() else f}:{n}: {text}")
