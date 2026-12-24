# Hosted service for x64

Open the library with Ctrl+Shift+L and expand Hosted server. Start explicitly, using loopback by default. Choose a local private IPv4 address for LAN access. HTTP sends data in plaintext. For HTTPS supply the hostname and a matching certificate.pem and key.pem under the active profile's Hosted directory. The service validates the listener Host and Origin. Keep keys and the service database private.

Use Invite, open the one-time link in a browser, refresh the device list and compare confirmation codes before approval. Use the same browser origin for /remote/. Use the separate TV access code for /api/tv/setup. Revoke devices in the desktop list. The generated TV code changes on restart unless the access token environment override is configured.

Refresh devices and sources before transferring. Sharing a source includes its provider credentials. Share creates a server source. Replace updates a server source with the last observed revision. Import creates a local source. Refresh local source from server replaces its connection and fetches the playlist. Match source IDs for Xtream favorites and history. Publish writes each namespace conditionally. Merge adds server references to the local lists. Resolve a conflict by refreshing and reviewing before publishing again. Transfers are manual. The hosted database is separate from desktop storage.

The optional Cloudflare Access listener binds loopback on port 4335. It requires the HTTPS hostname, team and audience. A separately provided x64 Runtime/Hosted/cloudflared.exe enables the managed connector. Start only when intentionally publishing a service. Connector credentials use Windows account protection. Stop the connector before forgetting its saved token. A running process alone does not demonstrate public reachability.

## Local build inputs

checks/host-input.cjs verifies the optimized ZIP, extracts only the web pages (hosted-pwa, remote-control-web, tv-setup) and the test MPV DLL, then applies asserted edits. The server itself is shell/src/serve, started and stopped by shell/src/work/host.rs. The debug shell runs it without a window: iptvcraft-shell.exe --check-host <Runtime/Hosted folder>, one JSON message per line. The remote API sends a fixed set of playback commands.

Run node.exe checks/hosted.cjs, checks/media.cjs, checks/browser-media.cjs and checks/hostile.cjs from tauri-x64 after the debug build. checks/far.cjs tests this PC as a device of another server.


## Browser conversion and screen reports

Use Runtime/FFmpeg/ffmpeg.exe beside Runtime/Hosted, or set IPTVCRAFT_FFMPEG_DIR to the absolute directory of a trusted, compatible x64 ffmpeg.exe before launching the desktop. The override takes precedence. Include the original license and README when bundling. Without it, direct browser playback remains available. Conversion needs an FFmpeg build with H.264, AAC and HLS support. The desktop does not run converters at startup.

Hosted server controls enable screen reporting for 24 hours or disable it immediately. Reports contain approved device, player and layout fields. The active profile's Diagnostics directory holds the opt-in flag and logs. Disabling stops collection and leaves previous records private. Temporary conversion sessions live under the active profile's Temp directory. Expiry checks run only while sessions exist. Shutdown closes input relays, terminates children and waits for output cleanup.

Run node.exe checks/media.cjs then node.exe checks/browser-media.cjs in the x64 environment after the debug build. The first adapts the optimized local stream and screen checks to the server of the debug shell, which allows a local origin only with IPTVCRAFT_MEDIA_LOCAL=1 in debug builds. The second runs an isolated WebView2 window using the staged browser engines. Only the test server exposes the Video.js factory for direct testing. Keep this harness out of release builds.
