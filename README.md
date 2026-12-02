<div align="center">

<img src="site/icon.png" width="112" alt="Ludolph app icon">

# Ludolph

**Follow and steer pi agents anywhere.**

A fast, native app for [pi](https://pi.dev) coding agents on Mac, Linux, and Windows.<br>
Full window by project, floating quick window on <kbd>⌃</kbd><kbd>⌥</kbd><kbd>Space</kbd>, and an end-to-end encrypted phone web app.

[![Latest release](https://img.shields.io/github/v/release/iyazerski/ludolph?color=2563eb)](https://github.com/iyazerski/ludolph/releases/latest)
[![Mac · Linux · Windows](https://img.shields.io/badge/Mac%20·%20Linux%20·%20Windows-black)](#get-started)
[![License: MIT](https://img.shields.io/badge/license-MIT-green)](LICENSE)
[![Buy me a coffee](https://img.shields.io/badge/buy%20me%20a%20coffee-FFDD00?logo=buymeacoffee&logoColor=black)](https://buymeacoffee.com/iyazerski)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/assets/hero-dark.png">
  <img src="site/assets/hero-light.png" width="840" alt="Ludolph desktop window grouped by project alongside the end-to-end encrypted phone web app">
</picture>

</div>

## Why Ludolph

- **Made for pi only.** Drives pi through pi's RPC mode with no extra agent framework in between.
- **Light and native.** Written in Rust on [Rune](https://github.com/anomalyco/rune), with no Electron and no web view. Idle agents don't keep a process running.
- **pi's sessions are the history.** Reads pi's own session files and keeps only a small index beside them, so it never holds a second copy of your chats.
- **Three ways to follow agents.** A full window with chats grouped by project, a floating quick window on <kbd>⌃</kbd><kbd>⌥</kbd><kbd>Space</kbd>, and a phone web app with push notifications.
- **Tidy by default.** Titles new chats with a small model after your first message and shows each project's five newest chats, with **Show more** for the rest.
- **Your phone, privately.** Connects through a small relay with passkey sign-in and end-to-end AES-256-GCM encryption. Your computer dials out, so no VPN or open ports are needed, and you can [host the relay yourself](crates/relay/README.md).

## Get started

Ludolph runs [pi](https://pi.dev) agents. On first launch it guides you through installing pi (with Node.js if needed), signing in to a model provider, and enabling agent tools.

Download from the [website](https://iyazerski.github.io/ludolph/), or install directly:

**Mac (macOS 13+, Apple silicon)**

- **Download:** get [Ludolph.dmg](https://github.com/iyazerski/ludolph/releases/latest/download/Ludolph.dmg), open it, and drag Ludolph into Applications.
- **Terminal** (skips the first-launch warning and checks SHA-256 + release signature):

  ```sh
  curl -fsSL https://raw.githubusercontent.com/iyazerski/ludolph/main/install.sh | sh
  ```

- **Homebrew:**

  ```sh
  brew install --cask iyazerski/tap/ludolph
  ```

**Windows (with WSL)**

- Run [Ludolph-Setup.exe](https://github.com/iyazerski/ludolph/releases/latest/download/Ludolph-Setup.exe) and open Ludolph from the Start menu. It guides WSL setup, installs its bundled engine and pi after you approve, and walks you through signing in and enabling agent tools.

**Linux (x86_64 & ARM64)**

- Run the Terminal command above. It installs `ludolph` to `~/.local/bin`. Run `ludolph` to open it.

The Mac and Windows apps aren't notarized by Apple or signed by Microsoft yet:

- **Mac (`.dmg` or Homebrew):** open Ludolph once, then go to **System Settings → Privacy & Security → Open Anyway**.
- **Windows:** click **More info → Run anyway** if SmartScreen warns you.

Every release is built from this repository by GitHub Actions ([verify a download](SECURITY.md#check-a-download)).

## Use

- **Chats:** lists your pi sessions by project, whichever tool started them, so you can start, follow, and steer chats from one place. Right-click a chat to rename it, delete it, or open it in the other window.
- **Quick window:** press <kbd>⌃</kbd><kbd>⌥</kbd><kbd>Space</kbd> for a floating window over any app. Record another shortcut in Settings (<kbd>⌘</kbd><kbd>,</kbd>).
- **Phone:** choose **Link new phone** in Settings and scan the QR code with your phone's camera to open the phone app and sign in with a passkey. One phone can follow several computers, and a computer can link several phones.
- **Agent tools:** Settings can turn on tools that Ludolph loads into the chats it runs: **Tool routing**, **Second opinion** (asks a reviewer from another model family), and **Browser use** / **Computer use** (delegate Chrome or Mac app tasks to [browse](https://opencode.ai/browse) or [Cua Driver](https://cua.ai) after you confirm). Terminal pi doesn't get these tools.
- **In the background:** the app starts its engine, which keeps running after you close the window so agents and the phone stay connected until you log out. Nothing starts at login unless you enable **Open at login** in Settings.

Ideas and questions are welcome in [Discussions](https://github.com/iyazerski/ludolph/discussions).

## FAQ

<details>
<summary><b>Why the name?</b></summary>

π is also called Ludolph's number, after Ludolph van Ceulen, who spent years working out its first 35 digits by hand.

</details>
<details>
<summary><b>How does the phone app stay private?</b></summary>

Everything sent between your phone and your computer is end-to-end encrypted with AES-256-GCM using a per-phone 256-bit key the relay never sees. The relay stores only passkeys, sessions, machine tokens, and push subscriptions. See [docs/relay.md](docs/relay.md) for the full trust model.

</details>
<details>
<summary><b>Is it safe to install an unsigned app?</b></summary>

Every release is built from this repository by GitHub Actions and attested with GitHub Artifact Attestations. You can verify any download with the [GitHub CLI](https://cli.github.com):

```sh
gh attestation verify Ludolph.dmg --repo iyazerski/ludolph
```

See [SECURITY.md](SECURITY.md#check-a-download) for SHA-256 checksums and release certificate verification.

</details>
<details>
<summary><b>What's different on Linux and Windows?</b></summary>

Linux and Windows get a smaller app: no macOS dictation, Computer use, or Open at login. On Windows, the engine and pi run in WSL, and you can pick project folders in WSL (`\\wsl.localhost\...`) or on a drive.

</details>
<details>
<summary><b>How do I update or uninstall Ludolph?</b></summary>

- **Update:** Settings notifies you when a new release is out. On Mac and Windows, click **Update** to install and relaunch. On Linux, re-run the Terminal install command.
- **Uninstall (Mac):** run `/Applications/Ludolph.app/Contents/MacOS/ludolph uninstall` to stop the engine and remove the login item, then delete the app. Ludolph's files are in `~/Library/Application Support/Ludolph`. Your chats belong to pi, so they stay.

</details>

## Privacy

Ludolph has no accounts, no analytics, and no crash reporting. Your chats stay in pi's own session files, and optional phone traffic through the relay is end-to-end encrypted. See [PRIVACY.md](PRIVACY.md) for details.

## Host your own relay

By default, linked phones use the public relay at `ludolph.iyazerski.dev`. To run your own with Docker or Kubernetes, see [crates/relay/README.md](crates/relay/README.md).

## Build from source

Requires [Rust](https://rustup.rs) and [Bun](https://bun.sh) (for extensions and phone UI tests).

```sh
make test
make engine    # run a development engine in target/dev
make app       # run the windows against it, beside installed Ludolph
make install   # build Ludolph.app and put it in /Applications
```

See [CONTRIBUTING.md](.github/CONTRIBUTING.md) for details and pre-commit hooks (`prek install`).

## License

[MIT](LICENSE) © Ihar Yazerski. Third-party licenses in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). Issues and pull requests welcome ([CONTRIBUTING.md](.github/CONTRIBUTING.md)). By contributing, you agree to the [Code of Conduct](.github/CODE_OF_CONDUCT.md).

[Privacy policy](PRIVACY.md) · [Security](SECURITY.md)
