# Source code and building

## Where things are

| Folder | Content |
| --- | --- |
| `shell/src` | The app in Rust: window, library, guide, downloads, player, and the server for devices (`serve/`) |
| `shell/*.js`, `shell/*.css` | Additions to the screens: player, subtitles, connection guard, source health |
| `hosted` | Touch gestures and the phone remote of the web app |
| `player` | The small external player (`mpv.exe`) |
| `installer` | The Windows installer and uninstaller |
| `migration` | Import from the first, unpublished versions. Not part of the downloads |
| `checks` | Tests, and the patches that adapt the screens (`angular.cjs`, `ui-patch.cjs`, `player-patch.cjs`, `host-input.cjs`) |
| `release` | Packaging |
| `backend` | The former Node.js backend. Not shipped, only the reference for `checks/compare.cjs` |
| `probe` | A small test of the build tools |

## What it is built with, and why

| Part | Technology | Reason |
| --- | --- | --- |
| App, library, guide, downloads, server | **Rust** | Small and quick, and needs no separate runtime |
| Window | **Tauri 2** with **WebView2** | Uses the browser engine Windows already has, so none is shipped |
| Database, network, encryption | **Windows** itself (SQLite, WinHTTP, Schannel) | Nothing extra to download |
| Screens | **Angular** and TypeScript | One interface for the PC and for the browser |
| Playback | **MPV** (libmpv) | Plays nearly every format, with hardware decoding |
| Conversion for browsers | **FFmpeg** | Runs only while a device needs it |

The app itself is one 17 MB file. Nearly all the rest is MPV and FFmpeg.

## Can I build it myself?

**Not completely from this repository yet.** The screens are not compiled here. The build takes the
finished screens of IPTVnator 0.26.0 from an older package of this project, checks its SHA-256 and
applies the patches in `checks`. That package (426 MB), the web files, MPV and FFmpeg are not in the
repository, and some scripts expect them in the folder above it.

You can read and reuse all of the code, and compile the player and the uninstaller part of the installer on their own (set
`IPTVCRAFT_VERSION` to a version such as `0.0.1` for the installer).

## What the build uses

- Windows 10 or 11, 64-bit
- Rust 1.90 with the MSVC build tools and the Windows SDK. `env.ps1` shows the expected setup, change its
  paths to yours
- Node.js for the scripts. They need no npm packages

## Order of a full build

```powershell
. .\env.ps1
node checks/angular.cjs       # screens for the PC
node checks/host-input.cjs    # web app for devices
node backend/pin.cjs          # checksums of the web, player and converter files
node checks/integrity.cjs
.\release\shell.ps1           # IPTVCraft.exe
node release/build.cjs v0.0.1 # ZIP packages
node release/setup.cjs v0.0.1 # installer
```

All tests use disposable profiles and local test servers. Never use a real library or login for a test.
