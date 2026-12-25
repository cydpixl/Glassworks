# Reel Media Player

A liquid-glass video and music player for Windows 11, written in Rust. Playback runs on mpv/FFmpeg.

One program, three jobs:

| Command | What it does |
| --- | --- |
| `reel [files or links]` | the player and the library |
| `reel --background` | the tray helper that notices new downloads (about 3 MB of memory) |
| `reel --detected files` | identifies new files and shows the pop-up; the helper starts it |
| `reel --install` / `--uninstall` | sets up, or removes, for this user only. Media is never touched |
| `reel --identify files` | prints what it makes of a file, adds nothing |

## Build

`scripts/build.ps1` builds the release version and puts it in `dist/`. `scripts/build.ps1 -Install` also installs it.
The engine (`vendor/mpv/libmpv-2.dll`, 104 MB) is not in git: it is the LGPL build
`mpv-dev-lgpl-x86_64-20261224-git-af4a2cd749.7z` from github.com/zhongfly/mpv-winbuild.

## Where things are kept

- Program: `%LOCALAPPDATA%\Programs\Reel`
- Library, settings, covers: `src/db.rs`, `data_dir()`. Set `REEL_DATA` to use a separate profile.
- Captions and lyrics it found or wrote: `captions\` beside the library. The listening engine: `listen\`
- If the window ever stops answering: `freezes.txt` beside the library says what it was doing
- Saved frames: `Pictures\Reel`

## What goes online

Only when "Look titles up online" is on: the cleaned-up title goes to Cinemeta (films), TVmaze (shows),
iTunes Search (songs), and TikTok/YouTube's public embed lookup (clips). Artwork comes from Metahub and TVmaze.
With "Find captions and lyrics online" on: the title and episode number go to OpenSubtitles (through Stremio's add-on),
and artist, title and length go to LRCLIB. No accounts, no keys, no file names or paths.

## Captions

The CC button uses a good track already in the file, else finds the best release online and checks its timing against
the speech in the file (shifting or re-timing it), else offers to write captions by listening. Listening uses
whisper.cpp on this PC, downloaded once (about 200 MB, checksums pinned in `src/captions.rs`). Sound never leaves the PC.

## Testing without the mouse

`REEL_SCRIPT="wait 2;click 100 200;shot out.png;quit"` drives the real window. Steps are listed in `src/dev.rs`.
