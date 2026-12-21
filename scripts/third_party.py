"""Writes assets/app/THIRD_PARTY.txt: every crate the Windows build links, with its licence.

usage: cargo metadata --format-version 1 --filter-platform x86_64-pc-windows-msvc > meta.json
       python scripts/third_party.py meta.json assets/app/THIRD_PARTY.txt
"""
import json
import sys

ASSETS = [
    "assets/heads — heads made from MakeHuman system assets (makehumancommunity.org) with scripts/heads — CC0-1.0",
]

meta = json.load(open(sys.argv[1], encoding="utf-8"))
root = meta["resolve"]["root"]
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
pkgs = {p["id"]: p for p in meta["packages"]}

# normal and build dependencies reachable from the program; dev-only ones are not shipped
seen = set()
stack = [root]
while stack:
    i = stack.pop()
    if i in seen:
        continue
    seen.add(i)
    for d in nodes[i]["deps"]:
        if any(k["kind"] in (None, "build") for k in d["dep_kinds"]):
            stack.append(d["pkg"])
seen.discard(root)

rows = sorted((pkgs[i]["name"], pkgs[i]["version"], pkgs[i].get("license") or pkgs[i].get("license_file") or "?") for i in seen)
with open(sys.argv[2], "w", encoding="utf-8", newline="\n") as f:
    f.write("# crate version licence; written by scripts/third_party.py from cargo metadata\n")
    for n, v, lic in rows:
        f.write(f"{n} {v} — {lic}\n")
    f.write("# other works shipped in assets\n")
    for line in ASSETS:
        f.write(line + "\n")
print(len(rows))
