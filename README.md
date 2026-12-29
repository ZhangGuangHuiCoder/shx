<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="src/assets/slogan-dark.svg" />
    <img src="src/assets/slogan-light.svg" width="240" alt="Shell Xplore" />
  </picture>
</p>

<p align="center">
  Explore Beyond the Shell.
</p>

<p align="center">English · <a href="README.zh-CN.md">简体中文</a></p>

Shell Xplore is a desktop SSH client that brings everything you do with a remote host into one window:
terminal, files, tunnel, and more to come. No account, no cloud: everything is stored on your
machine.

## Features

- **Terminal** — xterm.js with search and multiple sessions; optional tmux keep-alive so programs
  survive a dropped connection; a command can run automatically after connecting.
- **Local terminal** — a shell on this computer alongside remote sessions, with an optional startup
  command and a file manager for local files.
- **Files** — an SFTP file manager that follows the terminal's `cd`: folder tree, favorites,
  permission editing, compress and extract, built-in Monaco editor with tabs and language services
  for JSON, CSS, HTML and TypeScript/JavaScript.
- **Transfers** — an upload and download queue with pause, resume and retry; folders can be
  packed on the server before downloading.
- **Command assistant** — nearly 300 built-in Linux commands and nearly 90 for Windows, with search,
  favorites and custom commands.
- **Hosts** — groups, pinning, icons and colors; password, private key and ssh-agent
  authentication; suggestions from a list of common usernames.
- **Tunnel** — forwards this computer's traffic through an SSH host, with per-network routing
  rules for what uses the tunnel and what connects directly; a remote network
  that overlaps the local one is taken over by the tunnel. No root access or extra software on
  the server.
- **Hosts file manager** — named schemes for the system hosts file, switched on and off from the
  dialog or the tray.
- **Tray** — closing the window can leave sessions and the tunnel running in the background; keep
  the computer awake, indefinitely or on a timer.
- **Also** — light and dark themes, English and Chinese, encrypted configuration backups.

## Download

Get the installer for macOS (universal) or Windows from
[Releases](https://github.com/ZhangGuangHuiCoder/shx/releases). The installers are unsigned, so
the system asks for confirmation on first launch.

The app checks for updates at launch, and on demand from the Check for Updates… menu item.
Downloaded updates are verified against the public key built into the app.

## Build

Requires Bun and stable Rust.

```bash
bun install
bun run tauri dev
bun run tauri build
```

To release, run `bun run release`: it bumps the patch version and pushes the tag, and
[release.yml](.github/workflows/release.yml) builds, signs and publishes the installers. The
repository needs the `TAURI_SIGNING_PRIVATE_KEY` secret. Back up that key: without it, installed
copies can no longer be updated.

## Data & Security

- **Storage**: host profiles, remembered passwords and imported private keys are kept in the app's
  localStorage, unencrypted. Use "remember password" only on a trusted machine.
- **Host keys**: confirmed on first connection and saved by the app; a changed key triggers a
  warning. `~/.ssh` and the system keychain are not read or written.
- **Backup**: `.shxbak` files are encrypted with a key built into the app, so this is not
  password protection.
- **Hosts file**: writing the system hosts file asks for administrator permission. Only the block
  marked by Shell Xplore is replaced; everything outside it is left as it was. Schemes are stored
  in `hosts.json` in the app's config directory and are not included in `.shxbak` backups.
- **Tunnel**: needs administrator permission to start. The elevated helper only creates a virtual
  network interface and routes, which are removed when the tunnel is turned off or Shell Xplore quits; the
  SSH connection and credentials stay in the unprivileged main process.
  - Forwards IPv4 TCP only; DNS queries (UDP/TCP 53) are sent over the tunnel as TCP to the remote
    system DNS resolver, falling back to the local resolver with a warning when none is reachable;
    while the tunnel is on, the system DNS is temporarily pointed at that remote resolver (restored
    on turn-off) so the configured DNS matches the resolver actually in use; other UDP and ICMP are
    dropped. While the tunnel is on, non-local IPv6 is blocked (loopback, link-local and local
    networks stay reachable) so IPv6 cannot bypass the tunnel.
  - The most specific rule wins, and "Everything Else" covers what no rule matches. Where a
    tunnelled network overlaps the network this computer is on (both sides using 192.168.1.0/24,
    say), the tunnel takes over the local routes and those addresses lead to the far end; setting
    "Local Network" to direct in the rule table keeps them local. Internal networks used by
    virtual machines and containers are left alone unless a rule names them.
  - On macOS, installing the "Passwordless Helper" adds a root-owned setuid program. It cannot
    identify its caller, so other programs on this computer can also use it to create a virtual
    interface and routes. It can be uninstalled from the tunnel dialog at any time.

## Stack

Tauri 2 · Rust · russh · russh-sftp · tokio · tun-rs · smoltcp · Vue 3 · Pinia · reka-ui · Tailwind CSS · xterm.js · Monaco · TypeScript · Vite

## License

[Apache-2.0](LICENSE). Bundled third-party components keep their own licenses:

- [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono)
- [SIL Open Font License 1.1](https://github.com/JetBrains/JetBrainsMono/blob/master/OFL.txt)
- [Wintun](https://www.wintun.net)
- [Prebuilt Binaries License](https://www.wintun.net/docs/license)
