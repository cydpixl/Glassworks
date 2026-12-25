<p align="center"><img src="docs/images/banner.webp" alt="Cut, Stow, Reel and Pulse"></p>

<p align="center">
  <a href="../../releases/latest"><b>Download for Windows 11</b></a> ·
  <a href="#the-apps">The apps</a> ·
  <a href="#install">Install</a> ·
  <a href="#build-it-yourself">Build</a> ·
  <a href="docs/PRIVACY.md">Privacy</a> ·
  <a href="CHANGELOG.md">Changes</a>
</p>

Five Windows apps that replace the ones you use every day, drawn in liquid glass and written in Rust.
No Electron, no web view, no account, no telemetry.

| | Takes the place of | In one line |
| --- | --- | --- |
| <img src="apps/glassworks/assets/cut.png" width="40"> **[Cut](apps/cut)** | Snipping Tool, Photos | Snips that improve themselves, and a picture viewer |
| <img src="apps/glassworks/assets/stow.png" width="40"> **[Stow](apps/stow)** | File Explorer | Folders that lay themselves out, and tidy themselves if you ask |
| <img src="apps/glassworks/assets/reel.png" width="40"> **[Reel](apps/reel)** | Media Player | Films, shows and music, with artwork, captions and lyrics |
| <img src="apps/glassworks/assets/pulse.png" width="40"> **[Pulse](apps/pulse)** | Task Manager | Everything Task Manager does, in plain words, and a lot it does not |
| <img src="apps/glassworks/assets/glint.png" width="40"> **[Glint](apps/glint)** | A webcam | Your phone as a webcam: scan a code, nothing to install on the phone |

## Install

1. Download **`Glassworks.exe`** from the [latest release](../../releases/latest).
2. Open it, choose the apps you want, press **Install**.
3. Windows asks once for permission if you chose Cut, Pulse or Glint. They go into Program Files: Cut and Pulse so that they
   can work above windows that run as administrator, Glint because Windows' camera service loads its webcam.

The same window later opens, updates and removes the apps. You find it in the Start menu as *Glassworks*.

<img src="docs/images/glassworks.webp" alt="The installer with the five apps" width="640">

> [!NOTE]
> The program is not code-signed, so SmartScreen may say *Windows protected your PC*. Choose **More info**, then
> **Run anyway**. Every release lists SHA-256 checksums. To check yours: `Get-FileHash .\Glassworks.exe`

**Needs:** Windows 11, 64-bit, and a graphics card with OpenGL 3.3 and Direct3D 11 (any from the last ten years).

## The apps

### Cut

<p>
<img src="docs/images/cut-snip.webp" alt="Taking a snip" width="49%">
<img src="docs/images/cut-editor.webp" alt="The editor, with a password and a card number covered" width="49%">
</p>

- Opens with <kbd>Win</kbd> <kbd>Shift</kbd> <kbd>S</kbd>, <kbd>Print Screen</kbd> or a shortcut of your own.
- Straightens edges to what is on the screen, and shows the colour under the pointer.
- Finds passwords, keys and card numbers in a snip and covers them. Check the result: it is a help, not a promise.
- Reads the words in every snip on your PC, so you can search for them later.
- Arrows, numbers, text, highlighter, crop and blur.
- Sends a snip to a bug list in Markdown, or into the AI app you have open.
- Opens pictures, moving GIF and WebP files included, with the rest of the folder one key away.

### Stow

<img src="docs/images/stow.webp" alt="A folder of holiday photos in Stow">

- Pictures become a gallery, mixed folders fall into sections, downloads line up by day.
- Shelves collect every photo, video, song and document you have, wherever it lies.
- Search understands `big videos last week`, `.pdf invoice 2024` and `>2gb`.
- *Tidy up* shows its plan first, and *Undo* takes it back.
- *Space* maps what fills a drive.
- Opens in the place of File Explorer, and gives folders back with one switch.

### Reel

<p>
<img src="docs/images/reel-home.webp" alt="Reel's home page" width="49%">
<img src="docs/images/reel-lyrics.webp" alt="A song with its lyrics" width="49%">
<img src="docs/images/reel-movies.webp" alt="Films" width="49%">
<img src="docs/images/reel-music.webp" alt="Music" width="49%">
</p>

- Plays nearly everything, through [mpv](https://mpv.io).
- Notices new downloads, works out what they are and gives them a title and artwork.
- Lyrics that follow the song. Captions from the file, from the internet, or written on your PC by listening.
- Finds a film again after you moved it.

### Pulse

<p>
<img src="docs/images/pulse-home.webp" alt="Pulse's home page" width="49%">
<img src="docs/images/pulse-apps.webp" alt="Running apps, with one open at the side" width="49%">
<img src="docs/images/pulse-cores.webp" alt="Every processor core" width="49%">
<img src="docs/images/pulse-clean-up.webp" alt="Clean up" width="49%">
</p>

- Opens with <kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>Esc</kbd>. One switch puts it in Task Manager's place everywhere, and back.
- Says what a process is and whether you can safely end it.
- *The last hour* shows when the PC was busy, and which app it was.
- Watch an app: get told when it uses too much or closes, or have it started again.
- Pause an app, slow it down, put it first, or make it start that way every time.
- *Who is using this file?* Drop the file that will not delete.
- Clean up, startup apps, services, connections, users, 30 days of history, and a small view that stays on top.

### Glint

<p>
<img src="docs/images/glint-looks.webp" alt="Glint with its looks open" width="74%">
<img src="docs/images/glint-phone.webp" alt="The page on the phone" width="23%">
</p>

- Scan the code on the screen, and every program on the PC has the phone's camera. Nothing to install on the phone.
- Ultra wide, main, telephoto and front, each with a name of your own. Zoom, light and exposure from phone or PC.
- 17 looks shown live, face following, a blurred or changed background, a logo on top, 720p to 4K.
- Scenes that come by themselves when a program starts to use the webcam.
- Photos, films, freeze and hide, with shortcuts that work everywhere.
- The picture goes straight from phone to PC, encrypted, and never leaves your network.

## Make them yours

Six themes, true black for OLED screens among them. Nine backgrounds, some of which follow the pointer. Your own
colours, speed and strength, the size of everything, and a slider from a little glass to *super liquid*.

<img src="docs/images/looks.webp" alt="Backgrounds and colours in the settings">

## Build it yourself

You need [Rust](https://rustup.rs) with the MSVC tools and PowerShell 7.

```powershell
git clone <this repository>
cd Glassworks
pwsh scripts/build.ps1            # everything, ends in dist\Glassworks.exe
pwsh scripts/build.ps1 -Only pulse   # one app, ends in apps\pulse\dist
```

The script fetches the LGPL build of mpv for Reel (30 MB) and checks its SHA-256.
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) says how the apps are put together, and
[CONTRIBUTING.md](CONTRIBUTING.md) how to test without a window ever opening on your screen.

## Remove

Open Glassworks and press the bin, or use *Installed apps* in Windows. File Explorer, Snipping Tool and Task Manager
come back at once. Your files, snips and media stay where they are.

## Licence

[MIT](LICENSE). What others made and we use is in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md); mpv is LGPL.
Windows, File Explorer and the other names belong to their owners. This project is not connected to Microsoft.

*The people, films, songs, shops and programs in the pictures are made up.*
