# LocalForge

**LocalForge** is a zero-`unsafe` Rust MCP (Model Context Protocol) bridge that connects **cloud-based AI agents** (Gemini, Claude, ChatGPT, and any Streamable HTTP MCP client) — as well as local `stdio` agents — to your **local repositories, code intelligence, test runners, isolated Git worktrees, and GitHub CLI** with local-first security.

## Why LocalForge?

- **Zero-account HTTPS out of the box:** Built-in Cloudflare Quick Tunnel (`*.trycloudflare.com`) requires no Cloudflare account or domain, alongside permanent **Cloudflare Named Tunnels**, **Tailscale Funnel**, **BYO reverse proxies**, and local **`stdio` mode**.
- **Persistent Cloud Agent Auth (OAuth 2.1 + Bearer):** Full MCP OAuth 2.1 server (RFC 9728 Protected Resource Metadata, RFC 8414 Authorization Server Metadata, RFC 7591 Dynamic Client Registration, mandatory PKCE `S256`) protected by a local **Pairing Code** (`FORGE-XXXX-XXXX`) or 1-click Auto-Pairing. Registered clients and SHA-256-hashed tokens persist atomically across restarts (`auth-state.json`, `0o600` on Unix).
- **Diff-Preview Approvals, 15m Grants & 1-Click Revert:** Inspect syntax-colored unified file diffs or commands before agents mutate disk, grant scoped 15-minute `(actor, repo, tool)` windows, return denial feedback notes to the agent, or undo any file edit in 1 click via `RevertStore`.
- **MCP `2025-06-18` Live SSE & Structured Output:** Streams `notifications/resources/list_changed` and `notifications/progress` over `GET /mcp` SSE and returns typed `structuredContent` alongside text payloads.
- **Defense-in-Depth Safety:**
  - Per-repository permission tiers: `read-only`, `dev` (edit + test + worktrees + local Git), and `full` (+ allowlisted commands, `git push`, GitHub writes).
  - Canonical path sandboxing blocking `..` traversal, symlink escapes, `.git` internals, and `.env*` secrets.
  - Direct argument-vector subprocess execution (never invokes `sh -c` or `cmd /C`), timeouts, and bounded output sizes.
- **Idiomatic, Safe Rust:** `#![forbid(unsafe_code)]`, strict `clippy` pedantic/nursery lints, `rustfmt`, MSRV `1.85`, and full Rustdoc coverage across every crate.

## Quickstart

### Native Desktop App (`egui`)
```bash
cargo run -p localforge-desktop
```
Launches the native desktop window (**Obsidian Slate** dark & **Alabaster Mist** light themes) engineered from our [UI/UX & HCI Design Playbook](docs/UI_UX_HCI_AGENT_GUIDE.md), featuring an automatic background MCP bridge, persistent top command bar, global **`Ctrl+K` Command Palette** (`1`–`6` tab shortcuts), 1-click Auto-Pairing for Gemini/Claude/ChatGPT, OS taskbar attention alerts on pending diff approvals, 1-click Isolated Git Worktrees, Master-Detail Activity Inspector with **1-Click File Revert**, OAuth revocation, and toolchain doctor.

### 60-FPS Rust TUI (`ratatui`)
```bash
cargo run -p localforge-tui
# or via the main CLI:
cargo run -p localforge-cli -- tui
```
Keyboard-driven terminal dashboard (`1`-`5` / `Tab` for tabs, `a` approve / `m` allow 15m / `d` deny with live diff preview split-pane, `u` undo/revert file change, `Space`/`p`/`g`/`e` repo controls, `s` start/stop, `q` quit).

### Headless CLI + Local Web Dashboard

```bash
# 1. Initialize configuration and generate a Bearer access token
cargo run -p localforge-cli -- init

# 2. Register one or more local repositories
cargo run -p localforge-cli -- add /path/to/your-repo --tier dev

# 3. Check local tool availability (git, gh, cloudflared, tailscale)
cargo run -p localforge-cli -- doctor

# 4. Launch the MCP server, local Web Dashboard, and HTTPS tunnel
cargo run -p localforge-cli -- up
```

Then:
1. Open the local Web Dashboard printed in your terminal (default `http://127.0.0.1:7879`).
2. Copy the **MCP Endpoint URL** (`https://<your-tunnel>/mcp`) into your cloud AI client.
3. When prompted by OAuth in your browser, enter the **Pairing Code** shown in your terminal or Dashboard and click **Approve Access**.

### Tunnel Options

```bash
# Zero-account Cloudflare Quick Tunnel (default)
localforge up --tunnel cloudflare-quick

# Permanent Cloudflare Named Tunnel
CLOUDFLARE_TUNNEL_TOKEN=... localforge up --tunnel cloudflare-named --public-url https://mcp.yourdomain.com

# Permanent Tailscale Funnel
localforge up --tunnel tailscale-funnel

# Local HTTP / Bring-Your-Own Reverse Proxy
localforge up --tunnel none

# Local stdio MCP server (for desktop/IDE MCP clients)
localforge stdio
```

## Capabilities Exposed to Agents

### 34 MCP Tools
- **Discovery & Token-Frugal Code Intelligence:** `list_repos`, `list_files` (`.gitignore`-aware), `read_file` (line-ranged), `file_outline` (structural symbol & signature map with 1-based line numbers), `get_diagnostics` (structured compiler/typechecker errors via `cargo check`, `tsc --noEmit`, `go vet`, or `python -m compileall`), `search_code` (regex, `.gitignore`-aware), `detect_project`
- **Surgical Editing (with Pre-Approval Diffs & 1-Click Revert):** `write_file`, `edit_file` (exact search/replace with ambiguity checks & unified diff output), `multi_edit` (atomic multi-hunk patching), `delete_file`
- **Testing & Commands (with Live Progress Notifications):** `run_tests` (auto-detects Rust/Cargo, npm/pnpm/yarn/bun, pytest, Go), `run_command` (allowlisted executables, `full` tier)
- **Git Workflows & Isolated Worktrees:** `git_status`, `git_diff`, `git_log`, `git_branches`, `git_checkout`, `git_stage`, `git_commit`, `git_stash`, `git_push` (`full` tier), `git_worktree_list`, `git_worktree_create` (auto-registers `<repo>--wt-<name>` on branch `lf/<name>`), `git_worktree_remove`
- **GitHub Workflows (`gh`):** `gh_pr_list`, `gh_pr_view`, `gh_pr_checks`, `gh_pr_create`, `gh_issue_list`, `gh_issue_view`, `gh_issue_create`, `gh_run_list`, `gh_run_view`

### MCP Resources & Prompts
- Resources: `localforge://repos`, `localforge://repo/{repo}/status`, `localforge://repo/{repo}/file/{path}`
- Prompts: `repo-onboarding`, `fix-failing-tests`, `review-local-changes`, `implement-and-pr`

## Workspace Architecture

| Crate | Responsibility |
| --- | --- |
| `localforge-core` | TOML config, workspace registry, canonical path sandboxing, permission tiers, diff approvals, 15m grants, `RevertStore`, live audit log |
| `localforge-mcp` | JSON-RPC 2.0 MCP `2025-06-18` engine, live SSE notification broadcaster, `structuredContent`, session tracking, and `stdio` transport |
| `localforge-auth` | OAuth 2.1 (PKCE `S256`, RFC 7591 DCR, RFC 9728/8414 metadata), atomic SHA-256-hashed `auth-state.json` persistence, pairing codes, Bearer tokens |
| `localforge-tools` | 34 sandboxed MCP tools (FS, code intelligence, worktrees, test runner, `git`, `gh`), resources, prompts, and non-shell subprocess runner |
| `localforge-tunnel` | Pluggable tunnel backends (Cloudflare Quick, Cloudflare Named, Tailscale Funnel, Direct) |
| `localforge-server` | Axum Streamable HTTP MCP + OAuth server, live `GET /mcp` SSE notifications, Web Dashboard SPA, and shared `BridgeController` |
| `localforge-ui` | Shared `egui` design system (Obsidian Slate dark & Alabaster Mist light palettes, cards, chips, hero banner) |
| `localforge-desktop` | Native `egui` desktop application with modular `views/`, diff approvals, 1-click file revert, worktree isolation, and OS folder picker |
| `localforge-tui` | 60-FPS Rust Terminal UI (`ratatui` + `crossterm`) with split-pane diff previews, 15m grants, and 1-key file undo |
| `localforge-cli` | Ergonomic `localforge` CLI binary (`init`, `add`, `remove`, `repos`, `up`, `tui`, `stdio`, `token`, `doctor`) |

## Development Quality Checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo doc --workspace --no-deps
```
