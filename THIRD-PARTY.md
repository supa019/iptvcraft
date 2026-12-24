# Third-party software

The IPTVCraft source code in this repository is under the [MIT License](LICENSE). The downloads on the
Releases page also contain the software below, each under its own license. The full texts are in the
`Notices` folder of every download, and for FFmpeg in `Runtime/FFmpeg`.

| Software | Used for | License | Source |
| --- | --- | --- | --- |
| [IPTVnator](https://github.com/4gray/iptvnator) 0.26.0 by 4gray | Base of the screens and of the library logic | MIT | [v0.26.0](https://github.com/4gray/iptvnator/releases/tag/v0.26.0) |
| [MPV](https://mpv.io) (`libmpv-2.dll`), commit afd386480c, built by zhongfly | Playback | LGPL-2.1-or-later, with FFmpeg under LGPL-3.0 inside, as stated by the builder | [mpv](https://github.com/mpv-player/mpv/tree/afd386480c), [FFmpeg](https://github.com/FFmpeg/FFmpeg/tree/840e827cc), [build](https://github.com/zhongfly/mpv-winbuild/releases/tag/2026-12-09-afd386480c) |
| [FFmpeg](https://ffmpeg.org) 9.0.2 (`ffmpeg.exe`), essentials build | Conversion for browsers | GPL-3.0 | [ffmpeg.org](https://ffmpeg.org/download.html), [build by gyan.dev](https://www.gyan.dev/ffmpeg/builds/) |
| [Tauri](https://tauri.app) and other Rust libraries | Window and app | MIT, Apache-2.0, MPL-2.0 and others | Listed in `Notices/Rust.txt`, source of the MPL parts in `Notices/Source` |
| [Angular](https://angular.dev) and other JavaScript libraries | Screens | MIT and others | Listed in `Notices/Angular.txt` and `Notices/JavaScript.txt` |

The source code of MPV, FFmpeg and the build scripts is also attached to every version on the
[Releases](https://github.com/supa019/iptvcraft/releases) page (`third-party-source.zip`).

`mpv.exe` in the downloads is a small program of this project ([player](player)) that plays through
`libmpv-2.dll`. You may replace that library with your own build: put it in `Runtime\MPV` and run
`Tools\Use own MPV.cmd`.

WebView2 and SQLite are part of Windows and are not included.

IPTVCraft is an independent project. It is not affiliated with or endorsed by the projects above.
Names and logos belong to their owners.
