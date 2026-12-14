<p align="center"><img src="public/elvane-port.png" width="112" alt="Elvane Port logo"></p>

<h1 align="center">Elvane Port</h1>

<p align="center">Put apps on your iPhone from a Windows PC, with your own free Apple ID.<br>Made by Elvane Software.</p>

<p align="center"><a href="https://github.com/elvanesoftware/elvane-port/releases/latest"><b>Download for Windows</b></a></p>

---

## What it does

- **Installs apps:** drag an app file (.ipa) onto the window and it goes onto your iPhone.
- **Keeps your data:** reinstalling an app keeps everything you had in it.
- **Guides you through setup:** a "Set up your iPhone" guide walks you through every step, with pictures, and ticks each step off when it's done.
- **Counts down the 7 days:** apps installed with a free Apple ID stop opening after 7 days. Elvane Port shows how long each app has left and reminds you before it runs out.
- **Refreshes in one click:** press **Refresh all** with your iPhone plugged in, or use the tray icon.
- **Explains errors in plain words:** when something goes wrong, it tells you what to do next.

## Getting started

1. **Install iTunes from Apple's website**, not the Microsoft Store: https://www.apple.com/itunes/. It adds the driver Windows needs to talk to your iPhone.
2. **Download and run** the Elvane Port installer (`.msi`) from [Releases](https://github.com/elvanesoftware/elvane-port/releases/latest). If Windows says "Windows protected your PC", click **More info**, then **Run anyway**.
3. **Open Elvane Port and follow "Set up your iPhone"**. It covers the cable, the Trust step, signing in, adding your app, Trusting your Apple ID and Developer Mode.

**Free Apple ID limits:** up to 3 apps on one iPhone, 10 new app IDs a week, and apps last 7 days before they need a refresh.

## Your Apple ID stays yours

- Your password only goes to Apple. If you tick "Remember me", it is saved in Windows Credential Manager on your own PC, never in a plain file and never in the logs.
- Elvane Port only uses your own Apple ID. It uses no shared certificates, no enterprise certificates and no VPN profiles.

## Build from source

Requirements: Windows 10/11, Node.js 20+, Rust (stable) and the Visual Studio C++ Build Tools.

```powershell
npm ci
npm run tauri build
```

The installer is written to `src-tauri/target/release/bundle/msi/`.

Tests: run `npm test` for the frontend and `cargo test` in `src-tauri` for the backend.

## Credits

Elvane Port is built on [iloader](https://github.com/nab138/iloader) by nab138, which is MIT licensed. It also uses [isideload](https://github.com/nab138/isideload), [idevice](https://github.com/jkcoxson/idevice) and other open-source libraries. Their licences are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and in the app's About screen.

## Licence

MIT. See [LICENSE](LICENSE).
