# Cut

A snipping tool that replaces Win + Shift + S, and the picture viewer that goes with it. Windows 11, written in Rust,
drawn with Direct3D and Direct2D. It wears the same glass as Stow and Reel, and follows the colours set in Stow.

| Command | What it does |
| --- | --- |
| `cut` | opens the library; starts Cut first if needed |
| `cut picture.jpg` | opens a picture, with the rest of its folder a key press away. Runs without administrator rights |
| `cut --background` | the part that is always running (tray, shortcut) |
| `cut --snip` | takes a snip |
| `cut --install` / `--uninstall` | needs administrator. Snips and bugs are never touched |

`scripts/build.ps1` builds into `dist/`; add `-Install` to install (Windows asks once).

## Where things are

- Program: `C:\Program Files\Cut`. Settings and the snip list: `%LOCALAPPDATA%\Cut` (`CUT_DATA` uses another folder).
- Snips: `Pictures\Cut`. Bugs: `Documents\Cut Bugs\BUGS.md`, with one picture per bug.
- Pictures open in Cut from Stow at once. For every other program Windows wants the choice made by hand, once:
  Cut > Settings > "Open pictures in Cut".
- Nothing goes online. Reading the words in a picture uses Windows' own text recognition, on this PC.

## Testing

- `cargo test`
- `scripts/shots.sh <folder>` renders every screen to PNG without opening a window (steps: `src/dev.rs`).
- `scripts/live.ps1 -Prof <folder>` presses the real shortcut and pastes into a throwaway window. It moves the mouse and shows windows.
- `scripts/speed.ps1 -Prof <folder>` times the overlay and idle use. It shows windows.
- `scripts/window.ps1` checks the window buttons, maximise, full screen and closing. Run it through Stow's
  `scripts/hidden.ps1`, which uses an invisible desktop. **Never open test windows on the real screen.**

Fonts: Figtree (SIL Open Font License 1.1). Icons: Phosphor (MIT).
