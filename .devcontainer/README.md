# Development Container

This directory contains the configuration for a secure, containerized development environment optimized for using coding agents and Rust development.

## Features

- **Runtime:** Node.js 24 (for the coding agents) and Rust (stable, via `rustup`).
- **Tools:**
  - `claude-code`: Pre-installed and configured.
  - `copilot`: GitHub Copilot CLI, pre-installed (`@github/copilot`); its sessions live in `~/.copilot`, which is not
    persisted across rebuilds.
  - `uv`: Python tool installer, pre-installed into `~/.local/bin`.
  - `agy`: Antigravity CLI, pre-installed into `~/.local/bin`.
  - `cargo`, `rustc`, `rustfmt`, `clippy`, `rust-analyzer`, `build-essential`, `pkg-config`.
  - `fzf`, `zsh`, `gh` (GitHub CLI), `git-delta`, `git-lfs`, `zstd`.
  - `jq`, `nano`, `vim`, `dnsutils`, `iproute2`.
- **Shell:** Zsh with Powerlevel10k theme and history persistence across container rebuilds.
- **Security:** Integrated firewall script to restrict outbound traffic to a whitelist of essential domains.

## Quick Start (VS Code)

1. Ensure you have the **Dev Containers** extension installed in VS Code.
2. Open this project folder in VS Code.
3. Click the green "Open a Remote Window" button in the bottom-left corner and select **Reopen in Container**.
4. The container will build and run `cargo fetch` automatically to download dependencies.

## Prerequisites

The following paths on your host machine are bind-mounted into the container. They are all **optional** — if they don't exist, `initializeCommand` creates them automatically before the container starts (using `mkdir -p` and a conditional `touch` that never overwrites existing files).

| Path | Purpose |
| --- | --- |
| `~/.claude/` | Claude Code auth & settings |
| `~/.netrc_poc` | Minimal `.netrc` with only the credentials needed for this project (mounted as `~/.netrc` inside the container) |

### `.netrc_poc` format

Create `~/.netrc_poc` on your host with only the credentials required for this project:

```
machine <hostname>
  login <username>
  password <token>
```

> **Note:** `.netrc_poc` is intentionally separate from your full `~/.netrc` to limit credential exposure inside the container. Only add entries that this project actually needs.

## Environment Details

### Mounts

| Host path | Container path | Type | Purpose |
| --- | --- | --- | --- |
| `${localWorkspaceFolder}` | `/workspace` | bind | Project source code |
| `~/.claude` | `/home/node/.claude` | bind | Claude Code auth & settings |
| `~/.netrc_poc` | `/home/node/.netrc` | bind | Minimal credential file |
| `claude-code-bashhistory-*` | `/commandhistory` | volume | Persistent terminal history |

### Environment Variables

| Variable | Value | Purpose |
| --- | --- | --- |
| `DEVCONTAINER` | `true` | Signals code is running inside a devcontainer |
| `NODE_OPTIONS` | `--max-old-space-size=4096` | Increases Node.js heap for large builds |
| `CLAUDE_CONFIG_DIR` | `/home/node/.claude` | Claude Code config directory |
| `POWERLEVEL9K_DISABLE_GITSTATUS` | `true` | Prevents shell lag in large repos |
| `TZ` | `${localEnv:TZ:Europe/Warsaw}` | Timezone, inherited from host or defaults to Warsaw |
| `SHELL` | `/bin/zsh` | Default shell |
| `EDITOR` / `VISUAL` | `vim` | Default editors |

### User & Permissions

- Runs as non-root user **`node`** (UID 1000).
- `node` has `sudo` access **only** for `/usr/local/bin/init-firewall.sh`.

## Security & Firewall

The environment includes a firewall script (`init-firewall.sh`) that restricts network access to improve security when running AI-generated code or untrusted scripts.

### Allowed Domains/Services

- **GitHub:** Full access to Web, API, and Git ranges.
- **NPM:** `registry.npmjs.org`
- **Anthropic:** `api.anthropic.com`, `statsig.anthropic.com`
- **Rust:** `crates.io`, `index.crates.io`, `static.crates.io`, `static.rust-lang.org`
- **VS Code:** Extensions and updates.

### Enabling the Firewall

By default, the firewall is prepared but not active. To activate it, append the script to the existing
`postStartCommand` in `devcontainer.json` (do not uncomment the commented-out `postStartCommand` line there: a second
key of that name would be ignored). The `;` starts the firewall even when the price list refresh before it fails:

```json
"postStartCommand": "rm -rf ~/.cache/ccusage/http-cache && npx ccusage session --json > /dev/null; sudo /usr/local/bin/init-firewall.sh"
```

## Rust Development

```bash
cargo run
cargo test
cargo clippy --all-targets
cargo fmt
cargo add <crate>
```

The toolchain defaults to `stable`; set the `RUST_VERSION` build argument to pin a version.

## VS Code Extensions

The following extensions are installed automatically:

| Extension | Purpose |
| --- | --- |
| `anthropic.claude-code` | Claude Code IDE integration |
| `rust-lang.rust-analyzer` | Rust language support |
| `tamasfe.even-better-toml` | TOML editing |
| `vadimcn.vscode-lldb` | Debugging |
| `eamodio.gitlens` | Enhanced Git tooling |
