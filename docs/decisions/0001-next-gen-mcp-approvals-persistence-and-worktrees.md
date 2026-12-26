# 0001: Diff-Preview Approvals, Hashed OAuth Persistence, and Isolated Worktrees

- **Status:** Accepted
- **Date:** 2026-12-26

## Context

Cloud AI agents connected over permanent HTTPS tunnels (`cloudflare-named`, `tailscale-funnel`) lost OAuth 2.1 tokens on every LocalForge restart, while developers reviewing `require_approval = true` mutations lacked pre-execution file diffs, temporary session grants, undo checkpoints, and branch isolation from their active checkout.

## Decision

1. **Pre-Execution Diffs, 15m Grants & Bounded RevertStore:** `ToolHandler::preview` computes dry-run unified diffs before `ApprovalBroker` blocks; `ApprovalDecision::ApproveSession` grants a 15-minute `(actor, repo, tool)` window; `RevertStore` snapshots files (`<= 4 MiB`, `64` entries / `32 MiB` ring buffer) before mutation for 1-click sandbox-verified restore.
2. **Hashed OAuth Persistence (`auth-state.json`):** `AuthStore::with_state_path` atomically (`0o600` on Unix) persists DCR clients and SHA-256 hashes (never plaintext) of issued OAuth access and refresh tokens across restarts.
3. **Managed Git Worktrees & Live MCP `2025-06-18` SSE:** `git_worktree_create` provisions `<repo>/.localforge-worktrees/<slug>` on branch `lf/<slug>` (auto-registered as `<repo>--wt-<slug>`) and broadcasts `notifications/resources/list_changed` over `GET /mcp` SSE.

## Alternatives Considered

- **Plaintext OAuth token storage in `config.toml`:** Rejected; storing SHA-256 digests in a separate `auth-state.json` prevents token theft if state files are leaked.
- **Git-stash-based undo instead of in-memory `RevertStore`:** Rejected; `git stash` collides with unstaged user edits and fails on untracked files, whereas `RevertStore` restores exact per-call file bytes atomically.

## Consequences

- **Positive:** Zero re-pairing across restarts on permanent URLs, full human-in-the-loop diff visibility + 1-click undo, zero external crates added, `#![forbid(unsafe_code)]` preserved.
- **Trade-offs / Risks:** In-memory `RevertStore` checkpoints clear on process exit and skip single files larger than `4 MiB` by design to bound RSS under `32 MiB`.
