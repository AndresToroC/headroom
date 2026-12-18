# Headroom

[![Download for Windows](https://img.shields.io/badge/Download_for_Windows-Headroom--setup.exe-005FB8?style=for-the-badge)](https://github.com/AndresToroC/headroom/releases/latest/download/Headroom-setup.exe)

A Windows 11 desktop app that shows what is filling your disk and memory, and helps you free them safely. Every action is previewed first, runs only when you confirm, and is recorded in an activity log with undo where possible.

![Overview](docs/screenshots/overview.png)

> The screenshots use the sample data that `npm run dev` shows in the browser, not a real PC.

## Install

1. Download [Headroom-setup.exe](https://github.com/AndresToroC/headroom/releases/latest/download/Headroom-setup.exe) and run it. You do not need Node.js, Rust or any other development tool.
2. The installer is not code-signed, so Windows SmartScreen may warn you: choose **More info → Run anyway**. Smart App Control, when it is on, can block it.
3. Choose whether to install for the current user or for all users.

Requires Windows 11 x64.

## Features

### Disk
A navigable map of the drive and a list of known junk, measured on your PC. Without administrator rights it walks the folders it can read; with the helper service it reads the NTFS Master File Table (about 1.4 million files in under 10 seconds).

![Disk map](docs/screenshots/disk.png)

Cleanups are declarative recipes (temp files, npm and pip caches, browser caches, Recycle Bin, Docker and WSL virtual disks, Windows Update downloads, error reports, DISM component cleanup…). Each one shows exactly what will run, where, with which permissions and at what risk, and streams its output to a live console.

![Cleanup preview](docs/screenshots/cleanup-preview.png)

### Memory
Apps grouped with private memory, working set, the services inside each `svchost` and the user and session they belong to. Graceful close (`WM_CLOSE`) with an option to force it; WSL is shut down with `wsl --shutdown`. With the helper service you can also see and close processes from other sessions.

![Memory](docs/screenshots/memory.png)

### Startup and services
Turn startup entries on or off the same way Task Manager does, and switch third-party services between manual and automatic, with undo. Windows Security and the antivirus are locked.

![Startup and services](docs/screenshots/startup.png)

### Programs
Uninstalls with the official uninstaller (or winget, msiexec or the Microsoft Store), then searches for leftovers and classifies them as *safe*, *review* or *shared*. Before removing machine-wide leftovers, Headroom creates a restore point, exports registry keys to `.reg`, moves folders to a quarantine and sends user files to the Recycle Bin.

![Uninstall](docs/screenshots/uninstall.png)

### Activity log
Everything is saved to `%APPDATA%\Headroom\log.json`, including the console output of each action. Startup, service and leftover changes can be undone from here.

![Activity log](docs/screenshots/log.png)

### Also
- **"What is this?"**: a local knowledge base and, optionally, an explanation from Claude using your own API key (encrypted with DPAPI). You see exactly what will be sent first, with your user name removed from paths.
- **System tray**: closing the window destroys the UI (freeing WebView2) while Headroom stays in the tray. It can start with Windows, minimized.
- **Languages**: English, Spanish and Russian. Headroom follows the Windows language and can be changed in **Settings**.

## Safety rules

- Preview first; nothing runs until you confirm. Actions with consequences require explicit check boxes.
- Temp files: only files older than 7 days that no process has open.
- Critical processes and services are blocked (csrss, lsass, wininit, smss, services, winlogon, Defender, the antivirus…) in the UI, in the core and in the helper service.
- Protected paths (drive roots, Windows, Program Files, user profiles) are also checked in canonical form, so `..`, short names and links cannot get around them.
- Only vendor or product registry keys are deleted (`SOFTWARE\Vendor[\Product]`), never Windows keys or shared components.
- Shared components (VC++ runtimes, .NET, common vendor folders) are never marked as safe.
- The helper service only runs known recipes. Custom recipes (`%ProgramData%\Headroom\recipes`, writable only by administrators) ask for confirmation every time.

## Helper service

`HeadroomHelper` is the same executable started with `--service`, running as LocalSystem. It is installed only when Headroom is installed **for all users** (in Program Files), and it serves every session through the named pipe `\\.\pipe\HeadroomHelper`:

- The pipe ACL allows SYSTEM, Administrators and interactive users, and rejects remote clients.
- It only accepts the Headroom executable installed next to the service, and only from administrator accounts (even when not elevated).
- It has a closed list of operations: process users, forced close, machine-wide startup entries, third-party service start type, admin steps of recipes, MFT scan, restore points, and machine-wide leftovers and their restore.

The installer registers it with `headroom.exe --install-service` and removes it on uninstall (`--uninstall-service`).

## Updates

Headroom reads a JSON file `{ "version", "url", "notes" }` from the address in `HEADROOM_UPDATE_URL` or in `%ProgramData%\Headroom\update.json` (`{ "url": "https://…" }`). If no channel is configured it checks nothing, and it never downloads anything unless you ask.

## Building

Only needed to work on the code. To use Headroom, see [Install](#install).

Requirements:

- Windows 11 x64 with WebView2 (included in Windows 11).
- Node.js 20 or later and npm.
- Rust stable (`x86_64-pc-windows-msvc`) installed with rustup.
- Visual Studio 2022 Build Tools with the **Desktop development with C++** workload (includes the Windows SDK).
- Smart App Control turned off: when it is on, Windows blocks the build scripts Rust generates while compiling.

```powershell
npm install
npm run dev          # UI only, in the browser (http://localhost:1420), with sample data
npm run tauri dev    # the native app with hot reload
npm run check        # TypeScript type check
npm run tauri build  # build the app and the installer
```

The NSIS installer is written to `src-tauri\target\release\bundle\nsis\`. It asks whether to install **for the current user only** or **for all users** (needs administrator rights and adds the helper service).

Debug builds also accept `headroom.exe --dump <processes|drives|junk|startup|services|programs|recipes|scan|leftovers "Name">`, which prints a reading as JSON without opening the window.

To publish a new version, set the same number in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`, commit, and push a matching tag (for example `v1.0.1`). GitHub Actions builds the installer and publishes it in Releases.

## Project structure

```
src/
  App.tsx           state, memory sampling, scan, helper service and log
  api.ts            calls to the Rust core and actions with live output
  flows.tsx         each action: preview, confirmations, run, log and undo
  dialogs.tsx       action dialog with console, full uninstall and "What is this?"
  kb.ts             safety rules and local knowledge base
  logtext.ts        activity log texts
  pages/            Overview, Disk, Memory, Startup and services, Programs, Activity log, Settings
  ui.tsx            base components (buttons, dialogs, console, treemap…)
  i18n.tsx          language detection, number and date formatting, plurals
  locales/          es.ts (base), en.ts, ru.ts
  mock.ts           sample data to try the UI in the browser
src-tauri/
  recipes.json      known cleanup recipes
  windows/hooks.nsh installs and removes the helper service from the installer
  src/
    main.rs         commands, headless modes (--service, --install-service…), tray
    actions.rs      actions on a worker thread with live output events
    ops.rs          operations that change the system, block lists and protected paths
    helper.rs       helper service: install, pipe, client checks and closed operation list
    recipes.rs      known and custom recipes
    mft.rs          scan that reads the NTFS MFT (administrator)
    uninstall.rs    uninstall, leftover search, removal and restore
    logstore.rs     per-user persistent log
    appshell.rs     tray, start with Windows, updates
    ai.rs           optional explanation with the Claude API
    procs.rs, services.rs, disk.rs, junk.rs, startup.rs, programs.rs, inventory.rs, verinfo.rs, util.rs
```

## Settings and data

- Per-user settings: `%APPDATA%\Headroom\config.json`.
- Custom recipes, quarantine and backups: `%ProgramData%\Headroom`.
- One instance per Windows session.
