# Assurance Ledger — LocalForge

> Finite coverage record for bounded, convergent security and fault audits (`convergent-audit`). Keep this file concise: agents skip `Accepted Risk` entries and unchanged `Verified` surfaces instead of re-auditing from scratch.

## Threat Model & Severity Floor

- **Trust Boundaries:**
  - **Untrusted:** Public HTTPS tunnel traffic hitting `:7878` (`/mcp`, `/oauth/*`, `/.well-known/*`), LLM-supplied MCP tool arguments (prompt-injection / Lethal Trifecta), arbitrary websites open in the developer's browser (DNS rebinding / CSRF against `127.0.0.1:7879` and `127.0.0.1:7878`), and untrusted Git repo contents (symlinks, `.env*`, malicious test files).
  - **Trusted:** Local OS user, local Desktop/TUI/CLI control plane, `config.toml` & `auth-state.json` (`0o600` on Unix), and pinned SHA-256-verified `cloudflared` releases.
- **Out of Scope / Attacker Assumptions:** Local root/administrator compromise, physical hardware access, or malicious code explicitly executed by the user via `Full`-tier `run_command` / `run_tests` inside an approved repository.
- **Release Gate:** `0 open Blocker / High findings`, deterministic gates green (`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `RUSTDOCFLAGS=-D warnings cargo doc`, `cargo test --workspace`), convergence delta `= 0`.

## Attack-Surface & Invariant Coverage Matrix

| Surface / Invariant | Location | Lane | Status | Verified Commit | Notes / Proof |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Canonical path sandbox, dangling symlinks & Windows NTFS ADS | `crates/localforge-core/src/sandbox.rs` | Security | Verified (Tool + Test) | `c216d3c` | `symlink_metadata` dangling-symlink rejection + `:` ADS block + `sandbox_blocks_*` unit tests. |
| ApprovalBroker cancel-safety, diff previews, 15m grants & denial notes | `crates/localforge-core/src/approval.rs` | Security / Fault | Verified (Tool + Test) | `feat/next-gen-platform` | RAII `PendingCleanupGuard`, `MAX_PENDING_APPROVALS = 256`, `MAX_ACTIVE_GRANTS = 128`, 500-char note cap + unit & HTTP tests. |
| Bounded `RevertStore` pre-mutation snapshots & sandboxed restore | `crates/localforge-core/src/revert.rs` | Security / Fault | Verified (Tool + Test) | `feat/next-gen-platform` | 64-entry / 32 MiB ring cap, 4 MiB single-file cap, `WorkspaceSandbox` re-validation on restore + unit & HTTP tests. |
| Atomic `Config::save` (`0o600` Unix) & serialized registry persistence | `crates/localforge-core/src/{config,registry}.rs` | Security / Fault | Verified (Tool + Test) | `c216d3c` | Tempfile + `sync_all` + atomic rename + persist-before-commit under write lock. |
| OAuth 2.1 PKCE, DCR bounds, redirect URI validation & hashed `auth-state.json` | `crates/localforge-auth/src/store.rs` | Security | Verified (Tool + Test) | `feat/next-gen-platform` | SHA-256-hashed token persistence (never plaintext), atomic `0o600` write, constant-time compare + `oauth_state_survives_restart_with_hashed_tokens`. |
| MCP Streamable HTTP `/mcp`, live SSE notifications, scoped CORS & OAuth deny | `crates/localforge-server/src/mcp_http.rs` | Security / Fault | Verified (Tool + Test) | `feat/next-gen-platform` | Authenticated `GET /mcp` SSE notification stream, scoped CORS, cross-origin auto-pair block, deny-path open redirect block + integration tests. |
| Localhost Web Dashboard (`127.0.0.1:7879`) DNS rebinding, CSRF & revert/grant APIs | `crates/localforge-server/src/{dashboard.rs,dashboard.html}` | Security | Verified (Tool + Test) | `feat/next-gen-platform` | Loopback `Host` allowlist, `Origin`/`Sec-Fetch-Site` checks, `X-LocalForge-Dashboard: 1` required on `/api/reverts/*` & `/api/approvals/*`. |
| `BridgeController` lifecycle, worktree orchestration & doctor timeouts | `crates/localforge-server/src/controller.rs` | Fault | Verified (Tool + Test) | `feat/next-gen-platform` | Generation counter + `oneshot` cancellation on `start_tunnel`; 5s doctor timeouts; resource-change notifications on repo/worktree mutations. |
| Pinned SHA-256 `cloudflared` provisioning & tunnel pipes/env | `crates/localforge-tunnel/src/{lib,provision}.rs` | Security / Fault | Verified (Audit + Retraction) | `c216d3c` | Pinned `2026.12.2` + SHA-256 verification + `https_only(true)` + 128 MiB cap + `tar -tzf` check + `TUNNEL_TOKEN` env + `Stdio::null()` stdout. |
| MCP `2025-06-18` server fail-closed approval, `structuredContent` & `stdio` | `crates/localforge-mcp/src/{protocol,server,stdio}.rs` | Security / Fault | Verified (Tool + Test) | `feat/next-gen-platform` | Fail-closed when `require_approval=true` without broker; `MAX_SESSIONS=256`; 8 MiB `stdio` frame cap; `listChanged: true` capabilities. |
| 34 MCP tools (FS, `file_outline`, `get_diagnostics`, `git_worktree_*`, `exec`, `git`) | `crates/localforge-tools/src/*.rs` | Security / Fault | Verified (Tool + Test) | `feat/next-gen-platform` | Non-shell subprocesses, strict slug validation (`is_safe_worktree_slug`), no nested `--wt-`, 2 MiB outline cap, `.env` guard, unit & integration tests. |
| Modularized Desktop `views/`, `localforge-ui`, TUI, CLI & SHA-pinned CI/Release | `crates/localforge-{ui,desktop,tui,cli}`, `.github/workflows/*.yml` | Fault / Supply-Chain | Verified (Tool + Test) | `feat/next-gen-platform` | Closed `AR-03`: split `views.rs` into 7 cohesive modules under `views/` and pinned all CI & Release GitHub Actions to full 40-char commit SHAs. |

> Allowed statuses: `Pending` · `Verified (Tool + Test)` · `Verified (Audit + Retraction)` · `Accepted Risk` · `Open Finding`

## Accepted Risks & Deferred Follow-Ups (Do Not Re-Report Unless Assumptions Change)

| ID | Risk Summary | Rationale / Compensating Control | Approved By & Date |
| :--- | :--- | :--- | :--- |
| AR-01 | `cargo-audit` & `cargo-mutants` not installed in local environment | `cargo-deny` available; CI runs strict `clippy -D warnings`, `rustdoc -D warnings`, `test`, and MSRV 1.88 check across Linux, macOS, and Windows. | Audit baseline · 2026-12-26 |
| AR-02 | Grandchild process-group cleanup (`killpg`/Win32 Job Objects) on `run_tests` timeout | Direct child is killed via `start_kill()` + `kill_on_drop(true)` without `unsafe`; OS Job Objects / `setpgid` require `unsafe` or external crate (`#forbid(unsafe_code)` invariant). | Audit baseline · 2026-12-26 |
| AR-04 | Remote attacker polling a permanent tunnel URL during user's 90s 1-click auto-pair window | Cross-origin browser tab stealing is blocked (`Sec-Fetch-Mode` + scoped CORS); one-shot window auto-closes on first use and is only active for 90s when user clicks 1-click Connect. | Audit baseline · 2026-12-26 |

## Audit Sign-Off History

| Date | Commit | Scope | Deterministic Gate | Confirmed Blocker/High | Verdict |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `2026-12-26` | `c216d3c` | Full 10-crate workspace + CI + Docs (`interlinked` v13.2.0 baseline sweep) | PASS (`fmt`, `clippy -D warnings`, `rustdoc -D warnings`, 22/22 tests, `interlinked verify`, `interlinked guard`) | `0 open` (25 findings remediated) | **PASS — Release-Ready** |
| `2026-12-26` | `feat/next-gen-platform` | Diff approvals, 15m grants, `RevertStore`, hashed OAuth persistence, 34 tools, MCP `2025-06-18` SSE, `views/` modularization & SHA-pinned CI/Release | PASS (`fmt`, `clippy -D warnings`, `rustdoc -D warnings`, full workspace tests, fresh-context diff audit) | `0 open` (`AR-03` closed) | **PASS — Release-Ready** |
