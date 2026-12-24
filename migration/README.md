# P05 offline development checks

Use the PowerShell commands in the workspace AGENTS.md. Run `node.exe checks/profile.cjs` from tauri-x64 after building. It stages separate synthetic Electron and WebView2 profiles, including a PIN fixture. The fixture switch is for disposable debug copies only. Allow about 1 GB of free space per run.

## Named profiles

Use a disposable copy of the debug executable with its sibling import-runtime folder. Start with `--profile NAME`. Names accept letters, numbers, hyphens and underscores. Each profile has an exclusive session lock. Close it before maintenance. Omit maintenance options to open Angular. Ctrl+Shift+F opens SQLite search. Closing the search dialog relocks the library. The existing PIN is checked against the legacy app_state record. Locked rows without a valid PIN remain unavailable.

Use these options after `--profile NAME` only with synthetic inputs.

| Option | Behavior |
|---|---|
| `--import DIRECTORY` | Read a closed legacy root containing databases/iptvcraft.db or, from older versions, databases/iptvnator.db and optional Profile. Reject nonempty WAL or journal files. Copy before opening SQLite or Chromium. |
| `--backup` | Create a private local snapshot and SHA-256 sidecar. Prints the backup ID. |
| `--restore backup-ID` | Validate the named snapshot including its browser files before switching. |
| `--reset` | Cancel without changing the active profile. |
| `--reset-confirmed` | Publish a new empty library and retain the previous directory. |
| `--rollback` | Restore the previous directory from a staged copy. |

Snapshots include private state and must stay local. These are full profile snapshots, separate from the legacy playlist export format. Interrupted directory swaps recover the previous profile on next startup. Older generations and incomplete stages remain available for inspection. Only the active directory is opened.

The helper reads file-origin Chromium local storage and JSON-compatible IndexedDB records from staged copies. Unsupported record types fail export. The first WebView2 launch restores and checks values before starting Angular. A failed restore leaves pending.json for retry. Keep the previous generation until launch succeeds. Electron config.json is preserved separately. Browser storage remains Angular's settings source. Native state keys are restricted to settings, liveTv and windowZoom.

This is a development path. The migration helper uses the local pinned Electron runtime. The normal shell uses Windows SQLite with FTS5 trigram support. Retest both dependencies on other machines before release.

## Optional compact x64 helper

Run node.exe migration/prepare.cjs --compact to stage target/compact/import-runtime from the same local inputs. Only the noninteractive Chromium helper uses a single UI locale (en-US). Its window is hidden, network requests are blocked and the same Unicode profile data is exported. The main IPTVCraft UI and its translations are independent. Both helper layouts have separate integrity pins. Keep all notices. Test each layout with checks/profile.cjs and checks/runtime-x64.cjs, passing --compact for the smaller layout. Ship at most one import-runtime tree when including this optional component.
