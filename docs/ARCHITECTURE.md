# How it is put together

```
apps/
  cut/         Rust, Direct3D 11, Direct2D, HLSL
  stow/        Rust, egui, OpenGL
  reel/        Rust, egui, OpenGL, libmpv
  pulse/       Rust, egui, OpenGL
  glassworks/  the installer and launcher; carries the others inside, packed with zstd
scripts/       build.ps1 builds all of it
```

Each app is its own crate with its own lock file, so one can be built, changed and released without the others.

## The glass

`glass.rs` and `shaders/glass.frag` (in Cut `gfx.rs` and `glass.hlsl`) draw panels as drops of liquid: a signed distance
field that bends what lies behind it, with blur, thickness and a coloured rim. Drops that come close melt together.

The backdrop is copied **once per frame**, before any glass is drawn. Copying it per panel is what made overlapping
panels flicker.

`look.rs` holds the backgrounds and colours, `ui.rs` the controls. The files are the same in Stow, Reel, Pulse, Glint and
Glassworks except for names. If you fix one, fix the others.

## Cut

One process stays resident and holds the shortcut and the tray icon. It never opens pictures from disk; the viewer is a
separate process with fewer rights. Every action goes through `App::act` on one thread.

## Stow

`walk.rs` reads folders on worker threads. `ops.rs` copies, moves and undoes. Everything it registers is under
`HKEY_CURRENT_USER`, so removing it needs no administrator.

## Reel

mpv renders into a texture that the interface is drawn over. `identify.rs` turns file names into titles, `captions.rs`
finds or writes captions, `db.rs` is a SQLite library. A small tray helper watches for downloads.

## Pulse

`probe.rs` asks the kernel for the whole process table in one call, once a second, which takes about ten
milliseconds. Graphics, disk and clock speed come from Windows' performance counters, temperatures from NVIDIA's own
library if it is there. `trail.rs` remembers, `guard.rs` watches, `act.rs` does. `know.rs` is the list of what common
processes are: additions are very welcome.

## Glint

The phone's page (`web/`) knows from the code where the PC is, its certificate and a secret, so it writes the PC's WebRTC
answer itself and calls; `net.rs` answers. The real offer for the picture goes over the data channel that this opens.
`engine.rs` is one thread that decodes, draws with Direct3D and hands the result on; `hub.rs` is what goes on while the
window is hidden. `cam/` is a Media Foundation source that Windows' camera service loads. It makes a piece of shared
memory (`shared/lane.rs`) only while a program looks, which is how the app knows that it is wanted.

## Glassworks

`payload.bin` holds one zstd stream per app (`examples/pack.rs` makes it). The window runs without special rights. If an
app needs them it starts itself once more, as administrator, for just that part.
