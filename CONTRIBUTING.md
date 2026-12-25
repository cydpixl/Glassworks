# Contributing

Bug reports, ideas and code are welcome. For anything large, open an issue first, so that nobody works for nothing.

## The rules of the house

- **Few words.** No sentence under a switch that repeats what the switch says. If a control needs explaining, change it.
- **Never open test windows on somebody's screen.** Every app can be driven by a script, off the screen (below).
- **Nothing flickers.** Film a change that moves things (`film` in the test script) before you send it.
- **Nothing is destroyed in silence.** Moving, cleaning and ending things can be undone, or is asked first.
- **Nothing goes online unasked.**

## Testing

`cargo test` in the app's folder. Pulse's tests read the real PC and end only processes they started themselves.

| App | Drive it like this |
| --- | --- |
| Stow | `STOW_SCRIPT="wait 1;click 100 80;shot out.png;quit" stow.exe <folder>` |
| Reel | `REEL_SCRIPT="..."` with `REEL_DATA=<empty folder>` |
| Glint | `GLINT_SCRIPT="..."` with `GLINT_DATA=<empty folder>` and `GLINT_LANE=<any word>`; `GLINT_PAGE` names the page the code leads to, such as a local copy of `web/`. It prints its link |
| Pulse | `PULSE_SCRIPT="..."` with `PULSE_DATA=<empty folder>`; `PULSE_DEMO=1` shows a made-up PC |
| Glassworks | `GLASSWORKS_SCRIPT="..."` |
| Cut | `cut --dev view=editor in=some.png out=shot.png` |

The steps are listed at the top of each `src/dev.rs`. A scripted run changes nothing for real.

`film` and `film end` report flicker: places that jumped and came straight back. Text sliding past also counts, so
look at the frames before you worry.

`apps/pulse/scripts/hidden.ps1` runs a script, and every window it opens, on an invisible Windows desktop.

## Pictures

Only made-up names, files and programs. Never your own library or process list.

## Sending a change

Keep it to one thing, say what you tested, and add a line to `CHANGELOG.md`.
