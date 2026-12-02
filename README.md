<div align="center">

<img src="site/icon.png" width="112" alt="Piron app icon">

# Piron

**Tiny and fast, so you can focus on agentic work.**

A lightweight, native Rust app for coding agents on Mac, Linux, and Windows — ready right after install.<br>
Full window by project, floating quick window on <kbd>⌃</kbd><kbd>⌥</kbd><kbd>Space</kbd>, and an end-to-end encrypted phone app.

[![Latest release](https://img.shields.io/github/v/release/iyazerski/piron?color=2563eb)](https://github.com/iyazerski/piron/releases/latest)
[![Mac · Linux · Windows](https://img.shields.io/badge/Mac%20·%20Linux%20·%20Windows-black)](#get-started)
[![License: MIT](https://img.shields.io/badge/license-MIT-green)](LICENSE)
[![Buy me a coffee](https://img.shields.io/badge/buy%20me%20a%20coffee-FFDD00?logo=buymeacoffee&logoColor=black)](https://buymeacoffee.com/iyazerski)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/assets/hero-dark.png">
  <img src="site/assets/hero-light.png" width="840" alt="Piron desktop window grouped by project alongside the end-to-end encrypted phone web app">
</picture>

</div>

## Why Piron

Most desktop coding agent apps ship a full browser runtime and pack in features nobody uses. Piron is a tiny, fast native alternative to Codex Desktop, Claude Desktop, T3 Code, Paseo, and other Electron ADEs — built to stay out of your way and run smoothly on any machine.

- **Ready right after install.** No terminal prep required. On first launch, a guided setup installs [pi](https://pi.dev) (with Node.js if needed), connects your model provider (Anthropic, OpenAI, Google, and more), and lets you toggle built-in tools.
- **Native Rust on Apple Metal.** Built on [Rune](https://github.com/anomalyco/rune) — GPU-accelerated directly on Apple Metal on macOS, native on Linux and Windows, with no Electron and no web view. Under 30 MB background engine, ~0% idle CPU, and idle agent processes stop automatically after 5 minutes.
- **Focused, not bloated.** Three clean ways to steer agents: a full window grouped by project, a floating quick window on <kbd>⌃</kbd><kbd>⌥</kbd><kbd>Space</kbd>, and a phone web app with push notifications. Auto-titles chats and keeps only the five newest per project in view.
- **Lean, cost-efficient harness under the hood.** Drives [pi](https://pi.dev) through its RPC mode with no extra agent framework in between — one of the leanest, most token- and cost-efficient coding harnesses available, with zero vendor lock-in.
- **Local sessions, zero duplication.** Reads pi's own session files directly and keeps only a tiny index beside them, so you never have a second copy of your chats, and anything you start in terminal pi shows up too.
- **Your phone, privately.** Connects through a small relay with passkey sign-in and end-to-end AES-256-GCM encryption. Your computer dials out, so no VPN or open ports are needed, and you can [host the relay yourself](crates/relay/README.md).

## Built for speed, not bloat

<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/assets/resources-dark.png">
  <img src="site/assets/resources-light.png" width="840" alt="Approximate RAM and idle CPU comparison of Piron vs MonoCode, Zeron, T3 Code, Paseo, Claude Desktop, and Codex Desktop">
</picture>

</div>

## Get started

Install Piron and open it — the guided tour walks you through installing pi, signing in to a model provider, and enabling optional agent tools.

Download from the [website](https://iyazerski.github.io/piron/), or install directly:

**Mac (macOS 13+, Apple silicon)**

- **Download:** get [Piron.dmg](https://github.com/iyazerski/piron/releases/latest/download/Piron.dmg), open it, and drag Piron into Applications.
- **Terminal** (skips the first-launch warning and checks SHA-256 + release signature):

  ```sh
  curl -fsSL https://raw.githubusercontent.com/iyazerski/piron/main/install.sh | sh
  ```

- **Homebrew:**

  ```sh
  brew install --cask iyazerski/tap/piron
  ```

**Windows (with WSL)**

- Run [Piron-Setup.exe](https://github.com/iyazerski/piron/releases/latest/download/Piron-Setup.exe) and open Piron from the Start menu. It guides WSL setup, installs its bundled engine and pi after you approve, and walks you through signing in and enabling agent tools.

**Linux (x86_64 & ARM64)**

- Run the Terminal command above. It installs `piron` to `~/.local/bin`. Run `piron` to open it.

The Mac and Windows apps aren't notarized by Apple or signed by Microsoft yet:

- **Mac (`.dmg` or Homebrew):** open Piron once, then go to **System Settings → Privacy & Security → Open Anyway**.
- **Windows:** click **More info → Run anyway** if SmartScreen warns you.

Every release is built from this repository by GitHub Actions ([verify a download](SECURITY.md#check-a-download)).

## Use

- **Chats:** lists your pi sessions by project, whichever tool started them, so you can start, follow, and steer chats from one place. Right-click a chat to rename it, delete it, or open it in the other window.
- **Quick window:** press <kbd>⌃</kbd><kbd>⌥</kbd><kbd>Space</kbd> for a floating window over any app. Record another shortcut in Settings (<kbd>⌘</kbd><kbd>,</kbd>).
- **Phone:** choose **Link new phone** in Settings and scan the QR code with your phone's camera to open the phone app and sign in with a passkey. One phone can follow several computers, and a computer can link several phones.
- **Agent tools:** Settings can turn on tools that Piron loads into the chats it runs: **Tool routing**, **Second opinion** (asks a reviewer from another model family), and **Browser use** / **Computer use** (delegate Chrome or Mac app tasks to [browse](https://opencode.ai/browse) or [Cua Driver](https://cua.ai) after you confirm). Terminal pi doesn't get these tools.
- **In the background:** the app starts its engine, which keeps running after you close the window so agents and the phone stay connected until you log out. Nothing starts at login unless you enable **Open at login** in Settings.

Ideas and questions are welcome in [Discussions](https://github.com/iyazerski/piron/discussions).

## FAQ

<details>
<summary><b>Why is Piron powered by pi?</b></summary>

[pi](https://pi.dev) is a minimal, open-source coding harness with a tiny system prompt, strong multi-provider support (Claude, OpenAI, Gemini, and more), and plain local JSONL session files. Driving pi directly over RPC keeps token overhead low and avoids wrapping another heavy framework around your models.

</details>
<details>
<summary><b>How does the phone app stay private?</b></summary>

Everything sent between your phone and your computer is end-to-end encrypted with AES-256-GCM using a per-phone 256-bit key the relay never sees. The relay stores only passkeys, sessions, machine tokens, and push subscriptions. See [docs/relay.md](docs/relay.md) for the full trust model.

</details>
<details>
<summary><b>Is it safe to install an unsigned app?</b></summary>

Every release is built from this repository by GitHub Actions and attested with GitHub Artifact Attestations. You can verify any download with the [GitHub CLI](https://cli.github.com):

```sh
gh attestation verify Piron.dmg --repo iyazerski/piron
```

See [SECURITY.md](SECURITY.md#check-a-download) for SHA-256 checksums and release certificate verification.

</details>
<details>
<summary><b>What's different on Linux and Windows?</b></summary>

Linux and Windows get a smaller app: no macOS dictation, Computer use, or Open at login. On Windows, the engine and pi run in WSL, and you can pick project folders in WSL (`\\wsl.localhost\...`) or on a drive.

</details>
<details>
<summary><b>How do I update or uninstall Piron?</b></summary>

- **Update:** Settings notifies you when a new release is out. On Mac and Windows, click **Update** to install and relaunch. On Linux, re-run the Terminal install command.
- **Uninstall (Mac):** run `/Applications/Piron.app/Contents/MacOS/piron uninstall` to stop the engine and remove the login item, then delete the app. Piron's files are in `~/Library/Application Support/Piron`. Your chats belong to pi, so they stay.

</details>

## Privacy

Piron has no accounts, no analytics, and no crash reporting. Your chats stay in pi's own session files, and optional phone traffic through the relay is end-to-end encrypted. See [PRIVACY.md](PRIVACY.md) for details.

## Host your own relay

By default, linked phones use the public relay at `piron.iyazerski.dev`. To run your own with Docker or Kubernetes, see [crates/relay/README.md](crates/relay/README.md).

## Build from source

Requires [Rust](https://rustup.rs) and [Bun](https://bun.sh) (for extensions and phone UI tests).

```sh
make test
make engine    # run a development engine in target/dev
make app       # run the windows against it, beside installed Piron
make install   # build Piron.app and put it in /Applications
```

See [CONTRIBUTING.md](.github/CONTRIBUTING.md) for details and pre-commit hooks (`prek install`).

## License

[MIT](LICENSE) © Ihar Yazerski. Third-party licenses in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). Issues and pull requests welcome ([CONTRIBUTING.md](.github/CONTRIBUTING.md)). By contributing, you agree to the [Code of Conduct](.github/CODE_OF_CONDUCT.md).

[Privacy policy](PRIVACY.md) · [Security](SECURITY.md)
