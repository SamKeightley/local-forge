# Architecture Overview — LocalForge

> Concise living architecture overview for fast session onboarding. Update when crate boundaries, security invariants, or data flows change.

## System Summary

LocalForge is a 10-crate zero-`unsafe` Rust workspace implementing a local-first Model Context Protocol (MCP) bridge. Cloud AI agents (Gemini, Claude, ChatGPT, and any Streamable HTTP MCP client) connect over a public HTTPS tunnel to an Axum MCP + OAuth 2.1 server (`:7878`), while local agents can also connect over zero-port `stdio`. Every tool invocation is enforced by `localforge-core` (canonical path sandboxing, permission tiers, human-in-the-loop mutation approval, and live audit logging), controlled locally via the native `egui` desktop app, 60-FPS `ratatui` TUI, CLI, or localhost-only Web Dashboard (`127.0.0.1:7879`).

## Components & Boundaries

| Component | Location | Responsibility |
| :--- | :--- | :--- |
| Core Policy & Sandbox | [`crates/localforge-core`](../crates/localforge-core) | TOML config, `WorkspaceRegistry`, canonical `WorkspaceSandbox`, `PermissionTier`, `ApprovalBroker`, `AuditLog` |
| MCP Protocol Engine | [`crates/localforge-mcp`](../crates/localforge-mcp) | Transport-agnostic JSON-RPC 2.0 MCP engine (`2025-03-26`/`2025-06-18`/`2024-11-05`), sessions, `stdio` transport |
| Auth & OAuth 2.1 | [`crates/localforge-auth`](../crates/localforge-auth) | Constant-time Bearer auth, OAuth 2.1 server (RFC 9728/8414/7591, PKCE `S256`), pairing codes & 90s auto-pair window |
| Sandboxed Tools | [`crates/localforge-tools`](../crates/localforge-tools) | 29 MCP tools (FS, search, test runner, `git`, `gh`), 3 resource patterns, 4 prompts, non-shell `exec` runner |
| HTTPS Tunnels | [`crates/localforge-tunnel`](../crates/localforge-tunnel) | Pluggable Cloudflare Quick/Named tunnels, Tailscale Funnel, direct mode, and `cloudflared` auto-provisioning |
| HTTP Server & Controller | [`crates/localforge-server`](../crates/localforge-server) | Axum Streamable HTTP MCP+OAuth router (`:7878`), localhost-only Web Dashboard (`127.0.0.1:7879`), `BridgeController`, probe & doctor |
| Shared UI Design System | [`crates/localforge-ui`](../crates/localforge-ui) | OKLCH Obsidian Slate / Alabaster Mist `egui` design tokens, native fonts, vector icons, and reusable components |
| Native Desktop App | [`crates/localforge-desktop`](../crates/localforge-desktop) | `eframe` + `egui` desktop app with background bridge, `Ctrl+K` command palette, Master-Detail Activity Inspector, and OS folder picker |
| Terminal UI | [`crates/localforge-tui`](../crates/localforge-tui) | 60-FPS `ratatui` + `crossterm` terminal dashboard driving `BridgeController` |
| CLI Binary | [`crates/localforge-cli`](../crates/localforge-cli) | `localforge` CLI (`init`, `add`, `remove`, `repos`, `up`, `tui`, `stdio`, `token`, `doctor`) |

## Key Invariants & Contracts

1. **Zero `unsafe` & Zero Production Panics:** `#![forbid(unsafe_code)]`, `unwrap_used = "deny"`, `expect_used = "deny"`, and `panic = "deny"` across every crate.
2. **Canonical Path Containment:** Every filesystem read/write/delete resolves through `WorkspaceSandbox`, blocking `..` traversal, symlink escapes, `.git` internals, and `.env*` secrets.
3. **Least-Privilege Permission Tiers + Approval Gate:** Mutations require `Dev` or `Full` tier (with `git push`, `gh *_create`, and allowlisted `run_command` restricted to `Full`) and block on `ApprovalBroker` whenever `require_approval = true`.
4. **No Shell Interpretation:** All child processes (`git`, `gh`, test runners, allowlisted commands) execute via direct argument vectors (`tokio::process::Command`), never `sh -c` or `cmd /C`, with strict timeout and output byte ceilings.
5. **Control Plane Isolation:** The Dashboard listener binds strictly to `127.0.0.1` and is never exposed through any tunnel; OAuth pairing approval requires explicit local authorization (pairing code or user-initiated 90s auto-pairing window).
6. **Constant-Time Auth Verification:** Bearer tokens, client secrets, and PKCE verifiers are compared using constant-time equality (`subtle::ConstantTimeEq`).

## External Integrations & Data Stores

- **Local Persistence:** TOML config stored at `%APPDATA%\localforge\config.toml` (Windows) or platform config directory; auto-provisioned `cloudflared` cached under local app-data `localforge/bin/`.
- **External CLIs:** `git`, `gh` (GitHub CLI), `cloudflared` (Cloudflare Quick/Named Tunnels), `tailscale` (Tailscale Funnel), and project test runners (`cargo`, `npm`/`pnpm`/`yarn`/`bun`, `pytest`, `go`).
- **Cloud AI Clients:** Streamable HTTP MCP + OAuth 2.1 interoperability with Google Gemini, Claude, ChatGPT, Gemini CLI, Cursor, and VS Code.

## Decision & UI Reference Docs

- Architectural Decision Records: [`docs/decisions/`](./decisions/0000-template.md) · Counterfactual Tombstones: [`docs/decisions/TOMBSTONES.md`](./decisions/TOMBSTONES.md)
- Assurance & Audit Ledger: [`docs/assurance-ledger.md`](./assurance-ledger.md)
- UI/UX & HCI Design Playbook: [`docs/UI_UX_HCI_AGENT_GUIDE.md`](./UI_UX_HCI_AGENT_GUIDE.md)
