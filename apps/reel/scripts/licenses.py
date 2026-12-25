"""Writes LICENSES.txt: who made what Reel is built from, with the licence texts that must travel with it."""
import json, subprocess, sys, pathlib
lic = pathlib.Path(sys.argv[1])
m = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"]))
used = {n["id"] for n in m["resolve"]["nodes"]}
o = ["""REEL MEDIA PLAYER: THIRD-PARTY NOTICES

mpv (libmpv-2.dll), including FFmpeg and other libraries
  https://mpv.io  https://ffmpeg.org
  LGPL build by zhongfly/mpv-winbuild, version 20261224-git-af4a2cd749. Source: https://github.com/mpv-player/mpv
  at commit af4a2cd749, and the build scripts at https://github.com/zhongfly/mpv-winbuild
  Used unmodified under the GNU Lesser General Public License. It is a separate file: you may replace it with your own build.

Figtree typeface, Copyright 2022 The Figtree Project Authors. SIL Open Font License 1.1.
Phosphor Icons, Copyright (c) 2023 Phosphor Icons. MIT License.
Show details: TVmaze.com, CC BY-SA 4.0. Film details: Cinemeta. Song details: iTunes Search API.
Artwork: Metahub. Captions: OpenSubtitles, through Stremio's add-on. Lyrics: LRCLIB.

Fetched only if you ask Reel to write captions by listening:
  whisper.cpp, Copyright (c) 2023-2026 The ggml authors. MIT License. https://github.com/ggml-org/whisper.cpp
  Whisper model, Copyright (c) 2022 OpenAI. MIT License. https://github.com/openai/whisper
  Silero VAD model, Copyright (c) 2020-present Silero Team. MIT License. https://github.com/snakers4/silero-vad

RUST LIBRARIES
"""]
crates = sorted((p for p in m["packages"] if p["id"] in used and p["name"] != "reel"), key=lambda p: p["name"])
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
for name, f in [("Figtree", "ofl"), ("mpv and FFmpeg: LGPL 2.1", "lgpl"), ("LGPL 3", "lgpl3"), ("GPL 3 (referred to by LGPL 3)", "gpl3")]:
    o.append("\n" + "=" * 78 + f"\n{name}\n" + "=" * 78 + "\n\n" + (lic / f"{f}.txt").read_text("utf8"))
pathlib.Path("LICENSES.txt").write_text("\n".join(o), "utf8")
