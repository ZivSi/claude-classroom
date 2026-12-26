#!/usr/bin/env python3
"""Collects the licences of everything that the programs are built from. Usage, in the main folder: scripts/licenses.py > LICENSES.txt"""
import json, pathlib, subprocess
data = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], check=True, capture_output=True, text=True).stdout)
own = set(data["workspace_members"])
print("Claude Classroom contains the following works of others.\n")
texts = {}
for p in sorted(data["packages"], key=lambda p: p["name"]):
    if p["id"] in own: continue
    print(f"{p['name']} {p['version']}: {p.get('license') or 'see its licence file'}")
    folder = pathlib.Path(p["manifest_path"]).parent
    for f in sorted(folder.glob("LICENSE*")) + sorted(folder.glob("COPYING*")):
        if f.is_file(): texts.setdefault(f.read_text(errors="replace").strip(), []).append(p["name"])
for f in sorted(pathlib.Path("crates/gfx/fonts").glob("*.txt")):
    print(f"Inter typeface: {f.name}")
    texts.setdefault(f.read_text(errors="replace").strip(), []).append("Inter typeface")
for text, names in texts.items():
    print("\n" + "=" * 80 + "\n" + ", ".join(sorted(set(names))) + "\n\n" + text)
