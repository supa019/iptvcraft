<p align="center">
  <img src="docs/images/icon.png" width="128" height="128" alt="IPTVCraft icon: an engraved peacock on a teal tile">
</p>

<h1 align="center">IPTVCraft: free IPTV player for Windows 10 and 11</h1>

<p align="center">
  <b>A light, fast IPTV player for Windows that also streams to the other screens in your home.</b><br>
  Bring your own M3U playlist, Xtream Codes account or Stalker portal. Watch on the PC,<br>
  or open your library in the browser of a phone, tablet or TV.
</p>

<p align="center">
  <img alt="Windows 10 and 11, 64-bit" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078d4?style=flat-square">
  <img alt="Built with Rust and Tauri 2" src="https://img.shields.io/badge/Rust-Tauri%202-b7410e?style=flat-square&logo=rust">
  <img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-3a3a3a?style=flat-square">
  <img alt="Status: early release" src="https://img.shields.io/badge/status-early%20release-d69e2e?style=flat-square">
</p>

<p align="center">
  <a href="https://github.com/supa019/iptvcraft/releases/latest"><b>Download</b></a> ·
  <a href="#is-it-for-you">Is it for you?</a> ·
  <a href="#features">Features</a> ·
  <a href="#why-an-app-and-not-just-a-server">Why an app?</a> ·
  <a href="#watch-on-your-other-devices">Other devices</a> ·
  <a href="#light-and-fast">Speed</a> ·
  <a href="#questions">Questions</a> ·
  <a href="#tip-a-coffee">Tip a coffee</a>
</p>

<p align="center">
  <img src="docs/images/movies.webp" width="100%" alt="Movies page of IPTVCraft with categories on the left and posters with ratings and progress bars">
  <br>
  <sub>All pictures on this page show invented demo content.</sub>
</p>

> [!IMPORTANT]
> IPTVCraft is only a **player**. It does not provide, host or sell channels, films, series or
> playlists. Add only sources that you are allowed to use.

## Highlights

<table>
  <tr><td nowrap>⚡ <b>Fast</b></td><td>The main screen is ready in about half a second. A page of 67,000 films opens in under a second.</td></tr>
  <tr><td nowrap>🪶 <b>Light</b></td><td>A 71 MB installer with the video player and converter included. No Electron, no Node.js.</td></tr>
  <tr><td nowrap>📱 <b>One library, every screen</b></td><td>Turn on sharing, scan a code and watch in the browser of another device. Nothing to install there.</td></tr>
  <tr><td nowrap>🔁 <b>Pick up anywhere</b></td><td>Move a film from the PC to the tablet and back, at the same position.</td></tr>
  <tr><td nowrap>🔒 <b>Yours</b></td><td>No IPTVCraft account and no cloud library. Your sources and history stay in a folder on your PC.</td></tr>
</table>

## Is it for you?

**A good fit if you**

- have your own playlist or IPTV account and want one clean place for live TV, films and series
- have a large library that makes other players slow
- want to watch on a phone, tablet or TV browser too, without setting up a server
- have an account that allows only one or two streams at a time
- want a portable app that runs from a folder

**Look elsewhere if you**

- need a native app for macOS, Linux, Android or iOS. IPTVCraft runs on Windows, and other devices
  use the browser while your PC is on
- want a server that runs all day on a NAS or in Docker
- are looking for channels. None are included

## Download

Get the latest version from [Releases](https://github.com/supa019/iptvcraft/releases/latest).

| File | Size | Choose it when |
| --- | --- | --- |
| `IPTVCraft_v0.0.1_x64_setup.exe` | 71 MB | You want a normal installation with a Start menu entry. No administrator rights needed. |
| `IPTVCraft_v0.0.1_x64.zip` | 92 MB | You want a portable copy. Extract it to a folder you can write to and open `IPTVCraft.exe`. |

You need 64-bit Windows 10 or 11 and the Microsoft Edge WebView2 Runtime, which is part of Windows 11
and most Windows 10 PCs.

> [!NOTE]
> The files are not signed, so Windows may show "Windows protected your PC". Download only from this
> page and compare the file with `SHA256SUMS.txt`. To continue, choose **More info**, then **Run anyway**.

**First steps**

1. Open IPTVCraft and choose **Add source**.
2. Enter a playlist address or file, an Xtream login or a Stalker portal.
3. Wait for the import. A very large account can take a little while the first time.
4. Pick something and press play.

## Features

### The basics

- **Sources:** M3U and M3U8 playlists (address, file or pasted text), Xtream Codes, Stalker / Ministra portals
- **Live TV and radio:** channel groups, channel numbers, search and favorites
- **Films and series:** posters, seasons, episodes, watched marks and automatic next episode
- **Programme guide:** timeline for one channel or a full grid for many, from XMLTV or your provider
- **Carry on watching:** history and resume positions for films and episodes
- **Subtitles and audio tracks:** choose a track, load your own subtitle file, change size, colour and timing
- **Your look:** light, dark, black OLED and high contrast themes, accent colours and 21 languages

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/guide.webp" width="100%" alt="Programme guide with ten channels and a line at the current time"><br>
      <sub><b>Guide:</b> every channel in one grid, with programme search.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/live.webp" width="100%" alt="Live TV with a channel list, the running programme of each channel and the player"><br>
      <sub><b>Live TV:</b> see what is on before you switch.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/details.webp" width="100%" alt="Page of a film with plot, cast, a Continue button and a download button"><br>
      <sub><b>Films:</b> continue where you stopped, or download for later.</sub>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/player.webp" width="100%" alt="Player with the Picture and sound panel open"><br>
      <sub><b>Player:</b> picture and sound options while the film runs.</sub>
    </td>
  </tr>
</table>

### For everyday use

- **Search everything** across your sources with `Ctrl+F`, or jump anywhere with the command palette (`Ctrl+K`)
- **Favorites in order:** folders for channels, lists for films and series
- **Catch-up TV** where your provider offers an archive
- **Downloads:** films, episodes or a whole season for offline viewing, with pause and resume
- **Recording** of live TV to a folder you choose
- **Multiview:** a second stream beside the first
- **Other players:** open a stream in MPV (included), VLC or another player installed on your PC
- **Film details:** plot, cast, ratings, trailers and recommendations from TMDB (optional, with your own free key)
- **Backup and restore** of your sources, favorites and history

### Advanced

- **Continue on another device:** send what you are watching to another screen, at the same position
- **Connection guard:** knows how many streams your Xtream account allows. Before you go over the limit
  it tells you who is watching and offers to take over
- **Source health:** answer time, expiry date, streams in use and the last problem of every source, with
  a warning before an account expires
- **Picture and sound:** audio delay, clearer speech, night mode, deinterlacing and sharper upscaling
- **Refresh only what changed:** an update writes only new, changed and removed titles. A failed update
  leaves your library as it was
- **Phone as remote** for the player on the PC
- **Family:** profiles with their own favorites and history, kids profiles and a parental PIN for categories
- **Conversion for browsers:** formats that a browser cannot play are converted on the PC while you watch
- **Self-check:** the app verifies its own player and server files when it starts

## Why an app and not just a server?

A web server can only send video to a browser, and a browser plays only some formats. An app on your
PC can do more, and it can still be the server. IPTVCraft does both in one program.

| | Only a server | IPTVCraft |
| --- | --- | --- |
| Set up | Docker or a command line, plus a machine that is always on | Install it like any app |
| Playback on the PC | In the browser, which may need conversion | Built-in MPV player, plays most formats directly |
| Downloads, recording, external players | Limited in a browser | Built in |
| Phone, tablet, TV | In the browser | In the browser, turned on when you want it |
| When you do not share | Still running | No server is running |

The trade-off: other devices can watch only while the PC and IPTVCraft are running.

## Watch on your other devices

```text
 Your IPTV source  ──►  IPTVCraft on your PC  ──►  phone, tablet or TV browser
                        library, player,
                        converter and server
```

1. On the PC open **Settings → Connectivity**, choose **Share on home network** and start the server. It is **off by default**.
2. Choose **Connect device** and scan the code with the other device, or open the link in its browser.
3. Approve the device on the PC. You can remove it there at any time.

You choose what is shared: sources, favorites, history and watch progress each have their own switch.
On an iPhone or iPad you can add the page to the Home Screen and use it like an app, with touch gestures.

Sharing is made for your **home network**. Plain HTTP is not encrypted, so do not open the port to the
internet. HTTPS works with your own certificate.

<table>
  <tr>
    <td width="72%" valign="top"><img src="docs/images/tablet-home.webp" width="100%" alt="Start page on a tablet with Continue watching"></td>
    <td width="28%" valign="top"><img src="docs/images/phone-movies.webp" width="100%" alt="Movies page on a phone"></td>
  </tr>
</table>

<sub>The same library in the browser of a tablet and a phone (emulated screens).</sub>

## Light and fast

The first versions of this project used Electron and Node.js. Everything behind the screens was then
rewritten in Rust, and the difference is easy to see:

| | First version (Electron) | Now (Rust) |
| --- | --- | --- |
| Portable ZIP | 426 MB | 92 MB |
| Extracted | 1,100 MB | 231 MB |

*The first version also contained VLC. IPTVCraft now uses the VLC you have installed.*

| Measured | Result |
| --- | --- |
| Main screen ready | 0.5 s |
| First posters shown | 1.0 s |
| Movies page with 67,000 films | 0.8 s |
| First import of 100,000 titles | 9 s |
| Processor use at rest | about 0 % |
| Memory at rest | 11 MB for the app, about 350 MB for the WebView2 screens |

*Measured on one development PC with a local test library. Your provider and your PC change the
numbers.*

**What it is built with, and why**

| Part | Technology | Reason |
| --- | --- | --- |
| App, library, guide, downloads, server | **Rust** | Small and quick, and needs no separate runtime |
| Window | **Tauri 2** with **WebView2** | Uses the browser engine Windows already has, so none is shipped |
| Database, network, encryption | **Windows** itself (SQLite, WinHTTP, Schannel) | Nothing extra to download |
| Screens | **Angular** and TypeScript | One interface for the PC and for the browser |
| Playback | **MPV** (libmpv) | Plays nearly every format, with hardware decoding |
| Conversion for browsers | **FFmpeg** | Runs only while a device needs it |

The app itself is one 17 MB file. Nearly all the rest is MPV and FFmpeg.

## Privacy and safety

- No account, advertising or tracking. The app contacts your sources and the picture addresses they
  contain, plus TMDB and YouTube trailers if you use them.
- Your library is in the `Data` folder beside the app. **It contains your provider logins in readable
  form.** Never share a used folder, only the original download.
- The server is off until you start it, and other devices must be approved first.
- Removing the app keeps your library unless you choose to delete it.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| `?` | Show all shortcuts |
| `Ctrl+K` | Command palette: jump to any page, setting or search |
| `Ctrl+F` | Search all sources |
| `Ctrl+,` | Settings |
| `F10` / `F11` | Menu / full screen |
| `Space` or `K` | Play or pause |
| `M` | Mute |
| `←` `→` | Jump back or forward |

## Status

Version 0.0.1 is an early release of a personal, non-commercial hobby project.

- Tested on a Windows 11 PC. Windows 10 and a freshly installed Windows are not tested yet.
- iPhone, iPad and Android layouts are tested mainly in emulation. Reports from real devices are welcome.
- Stalker portals are tested with a simulated portal only.
- There is no automatic update. Run a newer installer over the old version to keep your library.

**Ideas for later, without a date:** an Android app that connects to your PC, Linux, macOS.

## Questions

<details>
<summary><b>Does it include channels?</b></summary>

No. You need your own playlist or account.
</details>

<details>
<summary><b>Do I need VLC or another player?</b></summary>

No. The player is built in. VLC is only an extra choice if you have it installed.
</details>

<details>
<summary><b>Can I watch while the PC is off?</b></summary>

No. Other devices get their video through the PC.
</details>

<details>
<summary><b>A second device does not start. Why?</b></summary>

Many accounts allow only one stream at a time. The connection guard shows who is watching and lets you
take over.
</details>

<details>
<summary><b>Windows Firewall asks about IPTVCraft. What should I choose?</b></summary>

It asks when you first share with other devices. Allow **private networks** only.
</details>

<details>
<summary><b>How do I move my library to another PC?</b></summary>

Close IPTVCraft and copy its `Data` folder beside the app on the new PC. Saved server and tunnel codes
must be entered again.
</details>

<details>
<summary><b>Can I use my own build of the MPV library?</b></summary>

Yes. Close IPTVCraft, replace `Runtime\MPV\libmpv-2.dll` with your 64-bit file and run
`Tools\Use own MPV.cmd`. Without that step the app refuses a changed file.
</details>

## Report a problem

Open an [issue](https://github.com/supa019/iptvcraft/issues) with your Windows version, the IPTVCraft
version and the steps. **Remove playlist addresses, user names and passwords** from text and screenshots.

## Source code

[docs/BUILDING.md](docs/BUILDING.md) explains the folders and how the app is built. A full build from a fresh copy
is not possible yet, because the screens come from an older package that is not in this repository.

## License

The IPTVCraft source code is available under the [MIT License](LICENSE). It is based in part on
[IPTVnator](https://github.com/4gray/iptvnator) by 4gray (MIT). IPTVCraft is an independent project and is
not affiliated with or endorsed by it.

The downloads also contain software with its own licenses, including FFmpeg (GPLv3) and MPV (LGPL). See
[THIRD-PARTY.md](THIRD-PARTY.md) and the `Notices` folder in each download.

This product uses the TMDB API but is not endorsed or certified by TMDB.

## Tip a coffee

IPTVCraft is free. If you like it, you can support it with a coffee. This is voluntary and unlocks nothing.

<p align="center">
  <a href="https://ko-fi.com/supa019"><img src="docs/images/kofi.svg" width="230" height="44" alt="Support me on Ko-fi"></a>
</p>
