# Stow

A file manager for Windows 11 that takes the place of File Explorer. One 9 MB program in Rust, drawn on the
graphics card in liquid glass, no web view and nothing online.

- **Home**: what just arrived, your places, shelves and drives.
- **Shelves**: every photo, video, song and document you have, wherever it lies, plus your code projects.
  Insides of projects, caches and game data are left out; search still finds them.
- **Folders format themselves**: pictures become a gallery, mixed folders fall into sections, downloads line up by
  day, names are shown clean ("IMG_20250103_142143.jpg" reads "3 Jan 2025, 2:21 PM"). Files keep their real names
  unless you ask for more.
- **Tidy up**: sorts a messy folder into Pictures, Documents and so on. You see the plan first, and Undo takes it back.
- **Space**: a map of what fills a drive.
- **Search** understands plain words: `big videos last week`, `.pdf invoice 2024`, `>2gb`.
- **Liquid glass slider** in Settings, from a little to super liquid, and six colours.
- **Pictures** open in Cut when it is installed.

## Build
`pwsh scripts\build.ps1` builds into `dist\`; add `-Install` to install for this user.
`python scripts\licenses.py assets\licences` rewrites LICENSES.txt. `cargo run --example icon` redraws the icon.

## Giving folders back to File Explorer
Settings > File Explorer > switch off "Open folders in Stow" and "Catch Show in folder", or run `stow --uninstall`
(also in Windows' installed apps). `stow --give-back` only resets the registry. Everything it sets is under HKCU.
