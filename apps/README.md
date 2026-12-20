# Phoenix Connect apps

Desktop apps for **Windows, macOS and Linux** and mobile apps for **Android and iOS**, from one
codebase built with [Tauri 2](https://tauri.app). Each one is a small native shell (it uses the system's
web view instead of bundling a browser) around your Phoenix server's web app, plus the things a browser can't do.

| | Windows | macOS | Linux | Android | iOS |
|---|:-:|:-:|:-:|:-:|:-:|
| Pick any Phoenix server on first run | ✓ | ✓ | ✓ | ✓ | ✓ |
| System notifications | ✓ | ✓ | ✓ | ✓ | ✓ |
| Unread badge on the app icon | | ✓ | some desktops | | ✓ |
| `phoenix://` links | ✓ | ✓ | ✓ | | |
| Tray icon, keeps running when closed | ✓ | ✓ | ✓ | | |
| Game detection ("Playing ...") | ✓ | ✓ | ✓ | | |
| Rich presence from games (local RPC) | ✓ | ✓ | ✓ | | |
| In-game overlay (Shift+`) | ✓ | ✓ | ✓ | | |

Because Phoenix is self-hosted, **one app works with every Phoenix server**: people type their
server's address once, and the app remembers it (tray menu > *Switch server…* to change it). Your
server needs no changes for the app; it just loads `https://your-server/app`. Updates to your
server's web app reach app users instantly, with no app update.

## How it fits together

```
apps/
  ui/index.html          the "enter your server address" page, bundled in the app
  src-tauri/src/
    lib.rs               commands the server's pages can call, plugins, startup
    instance.rs          the chosen server, the main window, the tray
    games.rs             game detection (process names vs. the server's game list)
    rpc.rs               local rich presence server (Discord IPC protocol)
    overlay.rs           the in-game overlay window and hotkey
web/lib/native.ts        the page side: detects the app and talks to it
web/components/Activity.tsx  activity settings, the bridge, and the overlay feed
web/app/overlay/page.tsx     what the overlay window shows
```

**Security.** Only pages from the server you chose can call the app's commands (they get a
capability for that one origin at runtime), the main window refuses to navigate anywhere else
(other links open in your browser), and the commands are narrow: show a notification, set the
badge, open an `http(s)` link, read which games are running.

### Game detection and rich presence

Every 15 seconds the desktop app compares running programs with the server's game list
(`GET /api/v1/applications/detectable`, about 75 popular games; edit `server/src/detectable.json`
to add more) and the games people add themselves in **Settings > Activity & games**. Matches show as
"Playing ..." for friends and server members while **Share my activity** is on.

Games can also report details through the **local rich presence server**. It speaks Discord's IPC
protocol (the one the Discord Game SDK and `discord-rpc` libraries use) on a pipe named
`phoenix-ipc-0`:

- Windows: `\\.\pipe\phoenix-ipc-0`
- macOS and Linux: `$XDG_RUNTIME_DIR/phoenix-ipc-0` (or `$TMPDIR`, or `/tmp`)

A game or library that lets you set the pipe name works as is. To also catch games that only know
Discord's pipe, set `"rpc_discord_compat": true` in the app's `settings.json` (in the app's config
folder: `%APPDATA%\app.phoenixconnect.client` on Windows, `~/Library/Application Support/app.phoenixconnect.client`
on macOS, `~/.config/app.phoenixconnect.client` on Linux). Phoenix then answers on `discord-ipc-N`
only when Discord isn't running.

### The overlay

Press **Shift+`** (change it with `overlay_hotkey` in `settings.json`) to show the overlay over your
game: who's in your voice channel and who's talking, mute and deafen buttons, and new DMs and
mentions. Press it again and it stays on screen but lets clicks through to the game while a game is
running.

The overlay is a transparent always-on-top window, so it shows over games in **windowed or
borderless fullscreen** mode (the default in most modern games). Games in exclusive fullscreen hide
every other window; covering those would mean injecting code into the game, which anti-cheat
systems flag, so Phoenix doesn't.

## Building

You need [Rust](https://rustup.rs) and Node.js 20+, plus:

- **Linux**: `sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev`
- **Windows**: the Visual Studio C++ build tools (WebView2 is already in Windows 10 and 11)
- **macOS**: Xcode command line tools (`xcode-select --install`)

```sh
cd apps
npm install
npm run dev        # run it
npm run build      # installers in src-tauri/target/release/bundle/
```

That makes `.msi` and `.exe` installers on Windows, a `.dmg` and `.app` on macOS, and `.deb`,
`.rpm` and `.AppImage` on Linux. Each OS builds its own installers, so the easy way to get all of
them is the GitHub workflow below.

**Android** (needs Android Studio, or the Android SDK, NDK 27 and Java 17):

```sh
npm run android:init    # once; creates src-tauri/gen/android
npm run android:build   # .apk and .aab in src-tauri/gen/android/app/build/outputs/
```

**iOS** (needs a Mac with Xcode and an Apple developer account):

```sh
npm run ios:init
npm run ios:build
```

### Automatic builds (GitHub Actions)

`.github/workflows/apps.yml` tests the app on every change. To build installers, push a tag like
`app-v0.1.0` or run **Actions > Apps > Run workflow**. Windows, macOS (one universal app for Intel
and Apple Silicon) and Linux installers land in a **draft release**, and Android packages in the
run's artifacts. Publish the draft when you're happy with it.

## Publishing: what you need to do yourself

The code is ready; these steps need your accounts, money or identity, so only you can do them.
Everything works unsigned for testing; signing removes the security warnings people see.

### Windows

- **Unsigned** builds work, but SmartScreen shows "Windows protected your PC" until enough people
  have installed it. People click *More info > Run anyway*.
- **To sign**: buy a code signing certificate (an OV or EV certificate from a provider such as
  Sectigo or DigiCert, or use Azure Trusted Signing, which is cheaper), then follow
  [Tauri's Windows signing guide](https://v2.tauri.app/distribute/sign/windows/) and add the
  signing step to the workflow.
- **Microsoft Store** (optional): register as a developer at
  [partner.microsoft.com](https://partner.microsoft.com) (one-time fee) and upload the `.msi`.

### macOS

- **Unsigned** builds open only after right-click > *Open* (or *System Settings > Privacy &
  Security > Open anyway*).
- **To sign and notarize**: join the [Apple Developer Program](https://developer.apple.com/programs/)
  (yearly fee), create a *Developer ID Application* certificate, export it as a `.p12`, and add these
  repository secrets: `APPLE_CERTIFICATE` (the `.p12`, base64), `APPLE_CERTIFICATE_PASSWORD`,
  `APPLE_SIGNING_IDENTITY` (e.g. `Developer ID Application: Your Name (TEAMID)`), `APPLE_ID`,
  `APPLE_PASSWORD` (an [app-specific password](https://support.apple.com/en-us/102654)) and
  `APPLE_TEAM_ID`. The workflow signs and notarizes when they're there.
- The overlay uses a macOS private API for transparent windows, which the **Mac App Store** doesn't
  allow. Distribute the `.dmg` directly (from your website or GitHub releases).

### Linux

Nothing to sign. Publish the `.deb`, `.rpm` and `.AppImage` from the release. Optional: submit to
[Flathub](https://flathub.org) or the [Snap Store](https://snapcraft.io).

### Android

- **Sideloading**: the workflow's debug `.apk` installs on any phone with *Install unknown apps*
  allowed. Good for testing.
- **Google Play**: create a [Play Console](https://play.google.com/console) account (one-time
  fee). Make an upload key once:
  `keytool -genkey -v -keystore upload.jks -keyalg RSA -keysize 2048 -validity 10000 -alias upload`,
  keep it safe, and add the repository secrets `ANDROID_KEYSTORE` (`base64 -w0 upload.jks`),
  `ANDROID_KEYSTORE_PASSWORD` and `ANDROID_KEY_ALIAS` (`upload`). The workflow then signs the `.aab`;
  upload it in the Play Console and turn on Play App Signing. Play also asks for a privacy policy
  URL, screenshots and a content rating.
- Push notifications while the app is closed need Firebase Cloud Messaging, which Phoenix doesn't
  send yet; notifications show while the app is open or in the background.

### iOS

- Needs a Mac and the [Apple Developer Program](https://developer.apple.com/programs/) (the same
  membership as macOS signing).
- In App Store Connect, create the app with bundle id `app.phoenixconnect.client` (or change
  `identifier` in `src-tauri/tauri.conf.json` to one you own: do this before the first release,
  since it can't change later).
- For automatic builds, add the repository variable `IOS_BUILDS = true` and the secrets
  `IOS_CERTIFICATE` (an *Apple Distribution* `.p12`, base64), `IOS_CERTIFICATE_PASSWORD`,
  `APPLE_TEAM_ID`, `APPLE_API_ISSUER`, `APPLE_API_KEY_ID` and `APPLE_API_KEY_P8` (an
  [App Store Connect API key](https://developer.apple.com/documentation/appstoreconnectapi/creating-api-keys-for-app-store-connect-api)).
  Upload the `.ipa` with Transporter, then submit through TestFlight and App Review.
- Apple's review requires apps with user content to have reporting and blocking (Phoenix has both)
  and a way to delete your account (*Settings > My account*). Reviewers need a working server
  address and a test account, so put those in the review notes.

### Your identifier and name

Before publishing, change `identifier` (`app.phoenixconnect.client`), `productName` and `publisher`
in `src-tauri/tauri.conf.json` to your own, and run `npm run icons` after replacing `icon.png`
(1024×1024) if you want a different icon.

### Auto-updates (optional)

Tauri has a built-in updater. To use it, make a signing key with `npx tauri signer generate`, add
the `tauri-plugin-updater` plugin with your release URL, and pass the key to the workflow as
`TAURI_SIGNING_PRIVATE_KEY`. See [Tauri's updater guide](https://v2.tauri.app/plugin/updater/).
Until then, people download new versions from your releases page. Most changes don't need an app
update anyway, because the app shows your server's live web app.
