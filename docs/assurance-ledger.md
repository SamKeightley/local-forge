# Assurance Ledger — LocalForge

> Finite coverage record for bounded, convergent security and fault audits (`convergent-audit`). Keep this file concise: agents skip `Accepted Risk` entries and unchanged `Verified` surfaces instead of re-auditing from scratch.

## Threat Model & Severity Floor

- **Trust Boundaries:**
  - **Untrusted:** Public HTTPS tunnel traffic hitting `:7878` (`/mcp`, `/oauth/*`, `/.well-known/*`), LLM-supplied MCP tool arguments (prompt-injection / Lethal Trifecta), arbitrary websites open in the developer's browser (DNS rebinding / CSRF against `127.0.0.1:7879` and `127.0.0.1:7878`), and untrusted Git repo contents (symlinks, `.env*`, malicious test files).
  - **Trusted:** Local OS user, local Desktop/TUI/CLI control plane, `config.toml` (`0o600` on Unix), and pinned SHA-256-verified `cloudflared` releases.
- **Out of Scope / Attacker Assumptions:** Local root/administrator compromise, physical hardware access, or malicious code explicitly executed by the user via `Full`-tier `run_command` / `run_tests` inside an approved repository.
- **Release Gate:** `0 open Blocker / High findings`, deterministic gates green (`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `RUSTDOCFLAGS=-D warnings cargo doc`, `cargo test --workspace`, `interlinked verify`, `interlinked guard`), convergence delta `= 0`.

## Attack-Surface & Invariant Coverage Matrix

| Surface / Invariant | Location | Lane | Status | Verified Commit | Notes / Proof |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Canonical path sandbox, dangling symlinks & Windows NTFS ADS | `crates/localforge-core/src/sandbox.rs` | Security | Verified (Tool + Test) | `fix/interlinked-full-sweep` | `symlink_metadata` dangling-symlink rejection + `:` ADS block + `sandbox_blocks_*` unit tests. |
| ApprovalBroker cancel-safety & queue ceiling | `crates/localforge-core/src/approval.rs` | Fault | Verified (Tool + Test) | `fix/interlinked-full-sweep` | RAII `PendingCleanupGuard` + `MAX_PENDING_APPROVALS = 256` + `approval_broker_cleans_up_on_cancellation`. |
| Atomic `Config::save` (`0o600` Unix) & serialized registry persistence | `crates/localforge-core/src/{config,registry}.rs` | Security / Fault | Verified (Tool + Test) | `fix/interlinked-full-sweep` | Tempfile + `sync_all` + atomic rename + persist-before-commit under write lock. |
| OAuth 2.1 PKCE, DCR bounds, redirect URI validation & revocation | `crates/localforge-auth/src/store.rs` | Security | Verified (Tool + Test) | `fix/interlinked-full-sweep` | Strict host-parsed `is_safe_redirect_uri`, DCR/token caps, mandatory `manual_client_secret`, `localforge-client` visibility, paired refresh revocation + 3 unit tests. |
| MCP Streamable HTTP `/mcp`, scoped CORS, auto-pair & OAuth deny | `crates/localforge-server/src/mcp_http.rs` | Security | Verified (Tool + Test) | `fix/interlinked-full-sweep` | Scoped CORS (excluded from `/oauth/register` & `/oauth/authorize`), cross-origin fetch blocked from auto-pairing, deny-path open redirect blocked + integration tests. |
| Localhost Web Dashboard (`127.0.0.1:7879`) DNS rebinding & CSRF | `crates/localforge-server/src/{dashboard.rs,dashboard.html}` | Security | Verified (Tool + Test) | `fix/interlinked-full-sweep` | Strict loopback `Host` allowlist, `Origin`/`Sec-Fetch-Site` checks, `X-LocalForge-Dashboard: 1` CSRF header + `dashboard_blocks_dns_rebinding_and_csrf`. |
| `BridgeController` lifecycle & toolchain doctor timeouts | `crates/localforge-server/src/controller.rs` | Fault | Verified (Audit + Retraction) | `fix/interlinked-full-sweep` | Generation counter + `oneshot` cancellation on `start_tunnel`; 5s doctor timeouts. |
| Pinned SHA-256 `cloudflared` provisioning & tunnel pipes/env | `crates/localforge-tunnel/src/{lib,provision}.rs` | Security / Fault | Verified (Audit + Retraction) | `fix/interlinked-full-sweep` | Pinned `2026.12.2` + SHA-256 verification + `https_only(true)` + 128 MiB cap + `tar -tzf` check + `TUNNEL_TOKEN` env + `Stdio::null()` stdout. |
| MCP server fail-closed approval, session cap & bounded `stdio` | `crates/localforge-mcp/src/{server,stdio}.rs` | Security / Fault | Verified (Tool + Test) | `fix/interlinked-full-sweep` | Fail-closed when `require_approval=true` without broker; `MAX_SESSIONS=256`; 8 MiB `stdio` frame cap + integration test. |
| 29 MCP tools (bounded FS/resources, `exec` streaming/env, `git`, `run_tests`) | `crates/localforge-tools/src/*.rs` | Security / Fault | Verified (Tool + Test) | `fix/interlinked-full-sweep` | `read_file` inverted range fix, `multi_edit` growth cap, bounded `exec` stream + env scrub, `run_tests` safe allowlist, `git_push` non-force/remote check, `git_stage`/`git_diff` `.env` guard. |
| Desktop UI, `localforge-ui`, TUI & CLI contracts | `crates/localforge-{ui,desktop,tui,cli}/src/*.rs` | Fault / UI | Verified (Tool + Test) | `fix/interlinked-full-sweep` | CLI TUI tracing fix, stateful TUI `TableState`, surfaced mutation errors, focus rings, narrow-viewport fixes, `derive_alias` + port validation, shared `run_toolchain_doctor`. |

> Allowed statuses: `Pending` · `Verified (Tool + Test)` · `Verified (Audit + Retraction)` · `Accepted Risk` · `Open Finding`

## Accepted Risks & Deferred Follow-Ups (Do Not Re-Report Unless Assumptions Change)

| ID | Risk Summary | Rationale / Compensating Control | Approved By & Date |
| :--- | :--- | :--- | :--- |
| AR-01 | `cargo-audit` & `cargo-mutants` not installed in local environment | `cargo-deny` available; CI runs strict `clippy -D warnings`, `rustdoc -D warnings`, `test`, and MSRV 1.85 check. Recommend adding `cargo-audit` / `cargo-deny` in a dedicated CI follow-up. | Audit baseline · 2026-12-26 |
| AR-02 | Grandchild process-group cleanup (`killpg`/Win32 Job Objects) on `run_tests` timeout | Direct child is killed via `start_kill()` + `kill_on_drop(true)` without `unsafe`; OS Job Objects / `setpgid` require `unsafe` or external crate (`#forbid(unsafe_code)` invariant). | Audit baseline · 2026-12-26 |
| AR-03 | Oversized Desktop UI files (`views.rs`, `app.rs`) & unpinned GitHub Action tags (`@v4`/`@v2`) | Tracked for dedicated structural modularization & CI SHA-pinning follow-up PR; zero runtime security/fault impact. | Audit baseline · 2026-12-26 |
| AR-04 | Remote attacker polling a permanent tunnel URL during user's 90s 1-click auto-pair window | Cross-origin browser tab stealing is blocked (`Sec-Fetch-Mode` + scoped CORS); one-shot window auto-closes on first use and is only active for 90s when user explicitly clicks 1-click Connect. Users on permanent URLs can use manual Pairing Code instead. | Audit baseline · 2026-12-26 |

## Audit Sign-Off History

| Date | Commit | Scope | Deterministic Gate | Confirmed Blocker/High | Verdict |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `2026-12-26` | `fix/interlinked-full-sweep` | Full 10-crate workspace + CI + Docs (`interlinked` v13.2.0 baseline sweep) | PASS (`fmt`, `clippy -D warnings`, `rustdoc -D warnings`, 22/22 tests, `interlinked verify`, `interlinked guard`) | `0 open` (2 Blocker, 12 High, 11 Medium confirmed & remediated) | **PASS — Release-Ready** |
