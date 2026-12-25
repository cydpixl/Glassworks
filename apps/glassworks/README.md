# Glassworks

The window that installs, opens, updates and removes Cut, Stow, Reel, Pulse and Glint.

`pwsh ../../scripts/build.ps1` builds the apps, packs them into `payload.bin` and builds this around it. A plain
`cargo build` works too, but has no apps inside.

| Command | What it does |
| --- | --- |
| `glassworks` | the window |
| `glassworks --install` / `--uninstall` | puts this window in the Start menu, or takes it out. The apps stay |
