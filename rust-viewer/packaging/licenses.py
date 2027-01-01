#!/usr/bin/env python3
"""Gather the licence files every package of the viewer carries.

Usage: licenses.py OUT TARGET...

Writes into the folder OUT:
  COPYING, COPYING.GPL-3, LICENSING.md  the viewer's own, from the repository
  THIRD-PARTY.txt                       the Rust libraries built into the
                                        viewer for the TARGETs (such as
                                        x86_64-unknown-linux-gnu), each with
                                        its version, licence, source address
                                        and licence texts

A library published without its licence's text gets the standard text of
the licence it declares. It fails if it has none for it, so that no
package misses one. Needs cargo and Python 3.7, nothing else.
"""
import json
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
NAMES = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")
MIT = """Copyright (c) {holder}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""
# Licences without an author's name in them: a phrase that finds their text
# among the other libraries' files.
SHARED = {"Apache-2.0": "TERMS AND CONDITIONS FOR USE, REPRODUCTION", "BSL-1.0": "Boost Software License - Version 1.0"}


def libraries(target):
    """The packages the viewer links for `target`: not its build or test
    dependencies."""
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
    data = json.loads(subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout)
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    todo = [i for i, p in packages.items() if p["name"] == "rexuiz-viewer"]
    seen = set(todo)
    while todo:
        for dep in nodes[todo.pop()]["deps"]:
            if dep["pkg"] not in seen and any(k["kind"] is None for k in dep["dep_kinds"]):
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    # Ours have no source.
    return {i: packages[i] for i in seen if packages[i]["source"]}


def texts(package):
    """Its licence files' texts, its bundled fonts' included."""
    folder = pathlib.Path(package["manifest_path"]).parent
    files = [f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(NAMES)]
    files += (folder / "fonts").glob("*.txt")
    if package["license_file"]:
        files.append(folder / package["license_file"])
    found = (f.read_text(encoding="utf-8", errors="replace") for f in sorted(set(files)))
    return ["\n".join(line.rstrip() for line in t.strip().splitlines()) for t in found if t.strip()]


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    out, targets = pathlib.Path(sys.argv[1]), sys.argv[2:]
    found = {}
    for target in targets:
        found.update(libraries(target))
    packages = sorted(found.values(), key=lambda p: (p["name"], p["version"]))
    if not packages:
        sys.exit("error: no library found")
    own = {p["id"]: texts(p) for p in packages}
    shared = {name: next((t for ts in own.values() for t in ts if phrase in t), None) for name, phrase in SHARED.items()}
    # Each text once, with the libraries it goes with.
    users = {}
    for p in packages:
        declared = p["license"] or ""
        label = f"{p['name']} {p['version']}"
        # A bundled font's licence says nothing of the library's own.
        folder = pathlib.Path(p["manifest_path"]).parent
        if not any(f.name.upper().startswith(NAMES) for f in folder.iterdir()) and not p["license_file"]:
            holder = ", ".join(p["authors"]) or f"the {p['name']} authors"
            words = declared.replace("/", " ").replace("(", " ").replace(")", " ").split()
            text = MIT.format(holder=holder) if "MIT" in words else next((shared[w] for w in words if shared.get(w)), None)
            if text is None:
                sys.exit(f"error: no licence text for {label} ({declared})")
            own[p["id"]].append(text)
        for text in own[p["id"]]:
            users.setdefault(text, []).append(label)

    rule = "=" * 78
    lines = ["Libraries built into the Rexuiz viewer", "", "Each is under its own licence. Its source is at the address given.", ""]
    for p in packages:
        lines.append(f"{p['name']} {p['version']}: {p['license'] or 'see its text below'}")
        lines.append(f"    https://crates.io/crates/{p['name']}/{p['version']}")
    lines += ["", "The Rust standard library is under MIT OR Apache-2.0:", "    https://github.com/rust-lang/rust"]
    users.setdefault(MIT.format(holder="The Rust Project contributors"), []).append("the Rust standard library")
    for text, names in users.items():
        lines += ["", rule, "For " + ", ".join(names) + ":", rule, "", text]

    out.mkdir(parents=True, exist_ok=True)
    for name in ("COPYING", "COPYING.GPL-3", "LICENSING.md"):
        shutil.copyfile(ROOT / name, out / name)
    (out / "THIRD-PARTY.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"{len(packages)} libraries, {len(users)} licence texts in {out}")


main()
