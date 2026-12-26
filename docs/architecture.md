# Architecture Overview — LocalForge

> Concise living architecture overview for fast session onboarding. Update when crate boundaries, security invariants, or data flows change.

## System Summary

LocalForge is a 10-crate zero-`unsafe` Rust workspace implementing a local-first Model Context Protocol (MCP `2025-06-18`) bridge. Cloud AI agents (Gemini, Claude, ChatGPT, and any Streamable HTTP MCP client) connect over a public HTTPS tunnel to an Axum MCP + OAuth 2.1 server (`:7878`) with live `GET /mcp` SSE notifications, while local agents can also connect over zero-port `stdio`. Every tool invocation is enforced by `localforge-core` (canonical path sandboxing, permission tiers, diff-preview human-in-the-loop approvals, 15-minute session grants, pre-mutation `RevertStore` snapshots, and live audit logging), controlled locally via the native `egui` desktop app, 60-FPS `ratatui` TUI, CLI, or localhost-only Web Dashboard (`127.0.0.1:7879`).

## Components & Boundaries

| Component | Location | Responsibility |
| :--- | :--- | :--- |
| Core Policy, Approvals & Revert | [`crates/localforge-core`](../crates/localforge-core) | TOML config, `WorkspaceRegistry`, canonical `WorkspaceSandbox`, `PermissionTier`, diff-preview `ApprovalBroker` + 15m grants, bounded `RevertStore`, `AuditLog` |
| MCP Protocol Engine | [`crates/localforge-mcp`](../crates/localforge-mcp) | Transport-agnostic JSON-RPC 2.0 MCP engine (`2025-06-18`/`2025-03-26`/`2024-11-05`), `structuredContent`, live notification broadcaster, sessions, `stdio` |
| Auth & Persistent OAuth 2.1 | [`crates/localforge-auth`](../crates/localforge-auth) | Constant-time Bearer auth, OAuth 2.1 server (RFC 9728/8414/7591, PKCE `S256`), atomic SHA-256-hashed `auth-state.json` persistence, pairing codes & 90s auto-pair |
| Sandboxed Tools & Worktrees | [`crates/localforge-tools`](../crates/localforge-tools) | 34 MCP tools (FS + diff previews, `file_outline`, `get_diagnostics`, test runner, `git`, isolated `git_worktree_*`, `gh`), 3 resource patterns, 4 prompts, non-shell `exec` |
| HTTPS Tunnels | [`crates/localforge-tunnel`](../crates/localforge-tunnel) | Pluggable Cloudflare Quick/Named tunnels, Tailscale Funnel, direct mode, and SHA-256-verified `cloudflared` auto-provisioning |
| HTTP Server & Controller | [`crates/localforge-server`](../crates/localforge-server) | Axum Streamable HTTP MCP+OAuth router (`:7878`, live SSE `GET /mcp`), localhost Web Dashboard (`127.0.0.1:7879`), `BridgeController`, probe & doctor |
| Shared UI Design System | [`crates/localforge-ui`](../crates/localforge-ui) | OKLCH Obsidian Slate / Alabaster Mist `egui` design tokens, native fonts, vector icons, and reusable components |
| Native Desktop App | [`crates/localforge-desktop`](../crates/localforge-desktop) | `eframe` + `egui` desktop app with modular `views/`, `Ctrl+K` command palette, OS attention alerts, diff approvals, 1-click file revert, and worktree isolation |
| Terminal UI | [`crates/localforge-tui`](../crates/localforge-tui) | 60-FPS `ratatui` + `crossterm` terminal dashboard with split-pane diff previews, 15m session grants, and 1-key file undo |
| CLI Binary | [`crates/localforge-cli`](../crates/localforge-cli) | `localforge` CLI (`init`, `add`, `remove`, `repos`, `up`, `tui`, `stdio`, `token`, `doctor`) |

## Key Invariants & Contracts

1. **Zero `unsafe` & Zero Production Panics:** `#![forbid(unsafe_code)]`, `unwrap_used = "deny"`, `expect_used = "deny"`, and `panic = "deny"` across every crate.
2. **Canonical Path Containment (Including Reverts & Worktrees):** Every filesystem read, write, delete, and 1-click `RevertStore` restore resolves through `WorkspaceSandbox`, blocking `..` traversal, symlink escapes, `.git` internals, and `.env*` secrets.
3. **Least-Privilege Permission Tiers + Diff Approval Gate:** Mutations require `Dev` or `Full` tier (with `git push`, `gh *_create`, and allowlisted `run_command` restricted to `Full`) and block on `ApprovalBroker` with pre-execution unified diffs whenever `require_approval = true` (unless covered by an active 15-minute `(actor, repo, tool)` grant).
4. **No Shell Interpretation:** All child processes (`git`, `gh`, diagnostics, test runners, allowlisted commands) execute via direct argument vectors (`tokio::process::Command`), never `sh -c` or `cmd /C`, with strict timeout and output byte ceilings.
5. **Control Plane Isolation:** The Dashboard listener binds strictly to `127.0.0.1` and is never exposed through any tunnel; OAuth pairing approval requires explicit local authorization.
6. **Hashed-at-Rest OAuth & Constant-Time Verification:** Bearer tokens, client secrets, and PKCE verifiers use constant-time equality (`subtle::ConstantTimeEq`); persisted OAuth access and refresh tokens in `auth-state.json` store only SHA-256 digests, never plaintext tokens.

## External Integrations & Data Stores

- **Local Persistence:** `config.toml` and `auth-state.json` (`0o600` on Unix) stored in `%APPDATA%\localforge\` (Windows) or platform config directory; auto-provisioned `cloudflared` cached under local app-data `localforge/bin/`; managed worktrees isolated under `<repo>/.localforge-worktrees/<slug>`.
- **External CLIs:** `git`, `gh`, `cloudflared`, `tailscale`, and project compilers/test runners (`cargo`, `npm`/`pnpm`/`yarn`/`bun`/`npx`, `pytest`/`python`, `go`).
- **Cloud AI Clients:** Streamable HTTP MCP (`2025-06-18`) + OAuth 2.1 interoperability with Google Gemini, Claude, ChatGPT, Gemini CLI, Cursor, and VS Code.

## Decision & UI Reference Docs

- Architectural Decision Records: [`docs/decisions/0001-next-gen-mcp-approvals-persistence-and-worktrees.md`](./decisions/0001-next-gen-mcp-approvals-persistence-and-worktrees.md) · Template: [`docs/decisions/0000-template.md`](./decisions/0000-template.md) · Tombstones: [`docs/decisions/TOMBSTONES.md`](./decisions/TOMBSTONES.md)
- Assurance & Audit Ledger: [`docs/assurance-ledger.md`](./assurance-ledger.md)
- UI/UX & HCI Design Playbook: [`docs/UI_UX_HCI_AGENT_GUIDE.md`](./UI_UX_HCI_AGENT_GUIDE.md)
