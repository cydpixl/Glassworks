# Glint

Your phone as a webcam. The phone opens a web page, so there is nothing to install on it; Windows gets a webcam that every
program can choose.

## How to use it

1. Open Glint on the PC and scan its code with the phone's camera.
2. Allow the camera. The picture is there about a second later.
3. Choose **Glint** as the camera in Zoom, Teams, Discord, OBS, a browser or anything else.

Add the page to the phone's home screen and it opens like an app, and finds the PC again by itself. Phone and PC have to be
on the same network.

## What it does

- **Every lens** the browser gives out: ultra wide, main, telephoto, front. They get names by themselves, and you can give
  them your own.
- **From either side:** zoom, light, exposure, lens, quality, photo, film, hide. Pinch on the phone, or use the PC.
- **17 looks**, shown live on your own picture, with light, contrast, colour, warmth, sharpness, smooth skin and grain.
- **Frame:** follow a face, zoom, tilt, turn, mirror; wide, upright or square, 720p to 4K, up to 60 pictures a second.
- **Background:** blur it, or put a colour or a picture behind you. A logo or a frame goes on top.
- **Scenes** keep all of that under a name, and can come by themselves when a program starts to use the webcam.
- **Photos and films** with the microphone of the PC.
- **Freeze** and **hide**, also as shortcuts that work everywhere in Windows.
- Opens when the phone connects, tells you when a program waits for it, and lets the phone rest when nobody looks.

## How it works

The code on the screen holds the PC's address in your network, the fingerprint of its certificate and a secret. All of that
is behind the `#`, which browsers do not send to the web server. The phone calls the PC directly over WebRTC, encrypted;
no server introduces them, and the picture never leaves your network. **Forget them all** in the settings makes a new code.

| Part | What it is |
| --- | --- |
| `web/` | the page on the phone, in plain JavaScript |
| `src/net.rs` | the PC's end of the line, on [str0m](https://github.com/algesten/str0m) |
| `src/engine.rs`, `picture.hlsl` | decoding, looks, framing, on the graphics card |
| `src/mind.rs` | finds people and faces, on this PC |
| `cam/` | the webcam, which Windows' camera service loads |
| `shared/lane.rs` | the memory through which the pictures get there |

## Commands

| Command | What it does |
| --- | --- |
| `glint` | opens it |
| `glint --background` | starts hidden, as it does with Windows |
| `glint --install` / `--uninstall` | puts it in Program Files with the webcam and a firewall rule for this program and the local network, or takes all of it out |

`cargo build --release --workspace` builds it; `glint.exe`, `glintcam.dll` and `LICENSES.txt` belong together.
Windows 11 is needed: older versions have no webcams of this kind.

What a web page cannot do: stay open while the phone is locked or in another app, or be a microphone in Windows.
