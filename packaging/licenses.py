#!/usr/bin/env python3
"""Collects the licenses of everything that is built into Lichtwerk.

Usage: licenses.py FILE. Run it after a build, so that all sources are there:
it downloads nothing itself. (`cargo fetch` gets those of the other systems.)
"""
import json, pathlib, subprocess, sys

meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version=1", "--locked", "--offline"], check=True, capture_output=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
ours = set(meta["workspace_members"])
todo, seen = [i for i in ours if packages[i]["name"] in ("lichtwerk-app", "lichtwerk-cli")], set()
while todo:
    i = todo.pop()
    if i not in seen:
        seen.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

WORDS = ("license", "licence", "copying", "notice", "copyright", "ofl")
texts, bare = {}, []
for p in sorted((packages[i] for i in seen - ours), key=lambda p: (p["name"], p["version"])):
    name = f'{p["name"]} {p["version"]} ({p["license"] or "see below"})'
    found = [f for f in pathlib.Path(p["manifest_path"]).parent.rglob("*")
             if f.is_file() and f.name.lower().startswith(WORDS) and f.suffix.lower() in ("", ".txt", ".md")
             or f.is_file() and f.parent.name == "fonts" and f.suffix == ".txt"]
    for f in sorted(found):
        texts.setdefault(f.read_text("utf-8", "replace").strip(), []).append(name)
    if not found:
        bare.append(f'{name} {p["repository"] or ""}')

line = "=" * 78
with open(sys.argv[1], "w", encoding="utf-8") as out:
    out.write("Lichtwerk is made with the work of many others. Thank you!\n")
    if bare:
        out.write("\nThese come without a license text of their own:\n\n" + "".join(f"  {b}\n" for b in bare))
    for text, names in texts.items():
        out.write(f"\n{line}\n" + "".join(f"{n}\n" for n in dict.fromkeys(names)) + f"{line}\n\n{text}\n")
print(f"{len(seen - ours)} packages, {len(texts)} license texts, {len(bare)} without one")
