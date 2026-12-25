# Third-party notices

Each app carries the full list of its libraries and their licence texts:
[Cut](apps/cut/LICENSES.txt), [Stow](apps/stow/LICENSES.txt), [Reel](apps/reel/LICENSES.txt),
[Pulse](apps/pulse/LICENSES.txt), [Glint](apps/glint/LICENSES.txt), [Glassworks](apps/glassworks/LICENSES.txt). `scripts/licenses.py` in each app writes them.

| What | Used by | Licence |
| --- | --- | --- |
| [mpv](https://mpv.io) with [FFmpeg](https://ffmpeg.org), as an unmodified, separate `libmpv-2.dll` | Reel | LGPL 2.1 or later |
| [Figtree](https://github.com/erikdkennedy/figtree) typeface | all | SIL Open Font License 1.1 |
| [Phosphor](https://phosphoricons.com) icons | all | MIT |
| [Simple Icons](https://simpleicons.org) shapes | Cut | CC0 1.0 |
| [MediaPipe](https://github.com/google-ai-edge/mediapipe) selfie segmentation, in [this ONNX form](https://huggingface.co/onnx-community/mediapipe_selfie_segmentation), with its format version changed | Glint | Apache 2.0 |
| [str0m](https://github.com/algesten/str0m) | Glint | MIT or Apache 2.0 |
| T3 Code logo | Cut | MIT |

The mpv build is `20261224-git-af4a2cd749` from [zhongfly/mpv-winbuild](https://github.com/zhongfly/mpv-winbuild).
Its source is [mpv-player/mpv](https://github.com/mpv-player/mpv) at commit `af4a2cd749`. You may put your own build of
`libmpv-2.dll` in its place.

Services Reel can ask, if you let it: [TVmaze](https://www.tvmaze.com) (CC BY-SA 4.0), Cinemeta and Metahub, iTunes Search,
OpenSubtitles through Stremio, [LRCLIB](https://lrclib.net).

Logos of other products belong to their owners and only point to those products.
