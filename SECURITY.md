# Security

Ludolph runs coding agents that can read and change files and run commands on your computer. It can also link your computer to a relay, so you can reach those agents from your phone. Please report anything that could let someone else control your agents or read your chats.

## Report a vulnerability

Report it privately through [GitHub's vulnerability reporting](https://github.com/iyazerski/ludolph/security/advisories/new). Please don't open a public issue.

Include what you found, how to reproduce it, and the Ludolph version (shown in Settings → About). You'll get an answer within a week.

## Supported versions

Only the latest release gets fixes. On Mac and Windows, Ludolph updates itself from Settings. On Linux, re-run the install script.

## Phone and relay

Everything sent between your phone and your computer over the relay is end-to-end encrypted with AES-256-GCM using a per-phone 256-bit secret the relay never sees. Messages are bound to their call and stream position, and the engine rejects replayed or stale (>5 min) calls. The relay does serve the phone web app's code, so host it yourself or trust whoever runs it. See [docs/relay.md](docs/relay.md) for the full trust model.

## How releases are protected

- Every release is built by [GitHub Actions](.github/workflows/release.yml) from the public source. The workflow attests each download, so anyone can check which commit and workflow run built it.
- Every macOS release is signed with the same certificate. Ludolph's updater and `install.sh` refuse a download that isn't signed with it.
- Every Windows update publishes a signed manifest (`windows-update.json` + `windows-update.sig`) verified against the RSA public key built into Ludolph (`assets/update-public-key.der`).
- Every release includes `.sha256` checksums for `Ludolph.dmg`, `Ludolph.zip`, `Ludolph-Setup.exe`, and the Linux `.tar.gz` archives.
- Ludolph isn't notarized by Apple or Authenticode-signed on Windows yet.

## Check a download

With the [GitHub CLI](https://cli.github.com), check that a file came from this repository's release workflow:

```sh
gh attestation verify Ludolph.dmg --repo iyazerski/ludolph
```

This works for `Ludolph.dmg`, `Ludolph.zip`, `Ludolph-Setup.exe`, `ludolph-linux-x86_64.tar.gz`, and `ludolph-linux-aarch64.tar.gz` on attested releases and prints the commit and workflow run that built the file.

Without the GitHub CLI, compare the file's SHA-256 with the release's `.sha256` file:

```sh
# macOS
shasum -a 256 -c Ludolph.dmg.sha256

# Linux
sha256sum -c ludolph-linux-x86_64.tar.gz.sha256
```

On Windows, compare `Get-FileHash Ludolph-Setup.exe` in PowerShell with `Ludolph-Setup.exe.sha256`.

You can also check that an installed `Ludolph.app` on macOS is signed with Ludolph's release certificate:

```sh
codesign --verify --strict -R '=identifier "dev.iyazerski.ludolph" and certificate leaf = H"7c6d7b2fa7382af0dd7f9f3e31f6e016fbe2fd46"' /Applications/Ludolph.app
```
