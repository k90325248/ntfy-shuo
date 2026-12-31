# Ntfy Shuo

A desktop client for [ntfy](https://ntfy.sh) on macOS and Windows: it stays connected to your
servers, shows a notification for each message, and keeps the messages in a history you can search.

[繁體中文](README.zh-TW.md) · [Documentation](https://k90325248.github.io/ntfy-shuo/)

> **Status: preview.** Versions before 1.0 can be used, are not finished, and may still change how
> things work.

Ntfy Shuo is not affiliated with ntfy.

## What it does

- **Servers**: several at once, [ntfy.sh](https://ntfy.sh) or your own, signed in with a password,
  with an access token, or not at all. One connection per server, which reconnects by itself and
  catches up on what it missed.
- **Notifications**: with the message's image and its buttons (open a link, send an HTTP request,
  copy text). A message the sender updates, clears or deletes changes its notification too.
- **History**: read and unread, stars, full-text search, filters by priority and time, Markdown,
  attachments. Messages are kept for 30 days unless you choose otherwise.
- **In the background**: an icon in the menu bar (macOS) or the tray (Windows) shows the connection
  and what is unread. Closing the window does not stop the app; it can start when you log in.
- **Updates**: the app looks for a newer version and offers it. Nothing is installed until you say so.
- English and Traditional Chinese, following the system's language.

Not there yet: rules for notifications (quiet hours, thresholds, sounds), sending messages, and
desktop widgets on macOS. They are planned for the next versions.

## Requirements

| | System | Tested on |
| --- | --- | --- |
| macOS | 14 or later, Apple Silicon | macOS 27 by hand; macOS 15 and 26 by automated checks only |
| Windows | 10 or 11, x64 | Windows 11 by hand |

The automated checks install the app on a machine that has never seen it and confirm that the system
starts it. Nobody looks at the screen there.

## Install

Download the latest version from [Releases](https://github.com/k90325248/ntfy-shuo/releases/latest).

Ntfy Shuo is not signed with a certificate bought from Apple or Microsoft, so each system asks before
it opens the app for the first time. This happens once; updates do not ask again.

### macOS

1. Open the `.dmg` and drag Ntfy Shuo to Applications.
2. Open Ntfy Shuo. macOS says it cannot verify the app and does not open it.
3. Open **System Settings › Privacy & Security**, scroll down to **Security**, and click
   **Open Anyway** next to the line about Ntfy Shuo. Confirm with your password or Touch ID.
4. When the app asks, allow its notifications.

### Windows

1. Run the `-setup.exe`. If Microsoft Defender SmartScreen appears, click **More info**, then
   **Run anyway**.
2. The installer needs no administrator rights: it installs for your account only.
3. Windows may keep the app's icon among the hidden icons of the tray. Drag it next to the clock to
   keep it in view.

The first time it starts, the app walks you through adding a server, subscribing to a topic,
notifications, and starting at login.

## Updating

The app looks for a newer version when it starts and every six hours. When there is one, it shows a
notification and a button in the title bar; **Settings › About › Download and install** does the
rest and restarts the app. Every update is checked against a signature before it is installed.

## Security and privacy

- **No telemetry.** The app connects to the servers you add, to GitHub (to look for updates and to read the version history), and to
  the addresses of images and attachments in the messages you receive. Nothing else.
- **Sign-in details.** A password is exchanged for an access token at once and is not kept. Tokens
  are stored in the Windows Credential Manager, and on macOS in a file encrypted with a key tied to
  that Mac. The file protects against a copy leaking, in a backup for example; it does not protect
  against malware running as you.
- **Messages** are stored on your computer, unencrypted. Your account and disk encryption are what
  protect them.
- **Buttons in notifications.** A message can carry a button that sends an HTTP request to any
  address, including ones on your own network. On a topic that anyone can publish to, a stranger can
  prepare such a button and wait for you to press it. Subscribe to topics whose publishers you trust,
  or protect your topics with access control.
- **External images.** Loading an image tells its server your IP address. Settings › General turns
  this off.
- **`http://` servers** send everything unencrypted, sign-in details included. The app warns when
  you add one.
- **The unsigned app.** macOS builds are signed with the project's own certificate, which macOS does
  not trust but which keeps the app's identity from one version to the next. Windows installers are
  not signed. Both are built by GitHub Actions from this repository.

Found a security problem? Please report it privately through
[GitHub's security advisories](https://github.com/k90325248/ntfy-shuo/security/advisories/new).

## Removing it

Turn off **Start at login** in Settings › General first, and remove your servers there if you want
the app's access tokens revoked. Then:

- **macOS**: quit the app from its menu bar icon, move it to the Trash, and delete
  `~/Library/Application Support/com.k90325248.ntfy-shuo`.
- **Windows**: uninstall it from **Settings › Apps**. The history is in
  `%LOCALAPPDATA%\com.k90325248.ntfy-shuo`.

## Building it yourself

Needs Node 24, pnpm, Rust (stable) and, on macOS, Xcode's command line tools.

```bash
pnpm install
pnpm tauri dev      # run it
pnpm tauri build    # build the app
pnpm run lint && pnpm test
pnpm run ntfy:start && pnpm run test:core   # the core against a real ntfy server, in Docker
```

A development build keeps its data apart from an installed copy's, shows no notifications on macOS
and does not update itself.

## Documents

How to install and use the app is on the [documentation site](https://k90325248.github.io/ntfy-shuo/),
in English and Traditional Chinese. The documents below are about how it is built, in Traditional
Chinese for now.

- [Requirements](docs/requirements.md) and the [plan for 0.1](docs/plan-0.1.md)
- Design: [the core](docs/core.md), [the window and the shell](docs/app.md),
  [notifications](docs/notifications.md)
- [Releasing](docs/release.md) and [the documentation site](docs/site.md)
- [Verification builds](docs/verification.md): what was tested before 0.1 about running without paid
  code signing

## License

[MIT](LICENSE)
