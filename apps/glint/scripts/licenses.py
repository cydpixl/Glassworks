"""Writes LICENSES.txt: who made what Glint is built from, with the licence texts that must travel with it."""
import json, subprocess, sys, pathlib
lic = pathlib.Path(sys.argv[1])
m = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"]))
used = {n["id"] for n in m["resolve"]["nodes"]}
o = ["""GLINT: THIRD-PARTY NOTICES

Figtree typeface, Copyright 2022 The Figtree Project Authors. SIL Open Font License 1.1.
Phosphor Icons, Copyright (c) 2023 Phosphor Icons. MIT License.
MediaPipe Selfie Segmentation, Copyright The MediaPipe Authors. Apache License 2.0 (its text is below). The model in the
ONNX form of huggingface.co/onnx-community/mediapipe_selfie_segmentation; changed: the version of the file format it states.
VCamSample by Simon Mourier, MIT License, was a guide for the webcam.

RUST LIBRARIES
"""]
crates = sorted((p for p in m["packages"] if p["id"] in used and p["name"] not in ("glint", "glintcam")), key=lambda p: p["name"])
o += [f'  {p["name"]} {p["version"]}  ({p["license"]})  {p.get("repository") or ""}' for p in crates]
# one copy of each distinct licence text the libraries ship
seen = {}
for p in crates:
    d = pathlib.Path(p["manifest_path"]).parent
    for f in sorted(d.iterdir()):
        if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT")):
            t = f.read_text("utf8", "replace").strip()
            seen.setdefault(" ".join(t.split()), [t, []])[1].append(p["name"])
for t, names in seen.values():
    o.append("\n" + "=" * 78 + "\n" + ", ".join(sorted(set(names))) + "\n" + "=" * 78 + "\n\n" + t)
for name, f in [("Figtree", "ofl")]:
    o.append("\n" + "=" * 78 + f"\n{name}\n" + "=" * 78 + "\n\n" + (lic / f"{f}.txt").read_text("utf8"))
pathlib.Path("LICENSES.txt").write_text("\n".join(o), "utf8")
