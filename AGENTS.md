# LocalForge

> Zero-unsafe Rust MCP bridge connecting cloud AI agents (Gemini, Claude, ChatGPT) and local stdio agents to sandboxed local repositories, test runners, Git workflows, and GitHub CLI.

- **Stack:** Rust (Edition 2024, MSRV 1.88, 10-crate Cargo workspace), Axum 0.8 + Tokio 1.44, OAuth 2.1 (PKCE S256 / RFC 7591 DCR / RFC 9728+8414), egui/eframe 0.31 desktop UI, ratatui 0.29 TUI, Cloudflare/Tailscale HTTPS tunnels
- **Single Source of Truth:** This file and `.agents/` govern all coding agents. Check `.agents/handoff.md` (if present) and any local `AGENTS.md` in subdirectories you touch.

## Commands

| Task | Command |
| :--- | :--- |
| Install | `cargo fetch` |
| Dev | `cargo run -p localforge-desktop` |
| Single Test | `cargo test -p localforge-server --test mcp_http_flow <test_name> -- --nocapture` |
| Affected / Package Test | `cargo test -p <crate_name>` |
| Full Test | `cargo test --workspace` |
| Lint / Format | `cargo fmt --all -- --check; cargo clippy --workspace --all-targets -- -D warnings; cargo doc --workspace --no-deps` |
| Typecheck | `cargo check --workspace --all-targets` |
| Build | `cargo build --workspace --release` |

## Boundaries

| Policy | Scope |
| :--- | :--- |
| **Do freely** | Read code, trace callers/graphs, run local tests/linters/builds, make focused edits on a feature branch, and execute approved plans continuously to completion without pausing between subtasks (recording reversible `[ASSUMPTION]` defaults for optional user override instead of stalling). |
| **Ask first** | *(Unless already covered by an approved plan)* Add/upgrade dependencies, alter public APIs or DB schemas, rename/delete shared modules, change CI/infra, merge PRs, or do broad refactors. |
| **Never do** | Push directly to `main`, pass `--no-verify`, force-push shared branches, commit secrets/env files, run unapproved destructive resets (`reset --hard`, `DROP`), weaken checks/characterization tests, imitate quarantined legacy code, or guess past 2 failed bug hypotheses. |

## Task-Tier Routing

| Tier | Scope | Required Rigor |
| :--- | :--- | :--- |
| **Tier 1** | Localized fix / 1–2 files | Edit directly, run single test + lint, atomic commit, report concisely. No ceremony. |
| **Tier 2** | Multi-file feature or refactor | Brief plan + blast-radius check (`plan-and-verify` / `safe-refactor`), affected suite, `sync-docs` if public surface changed, fresh-context diff review, Draft PR. |
| **Tier 3** | Schema, auth, infra, architecture | Explicit approval upfront, full suite, `sync-docs`, fresh-context verifier, Draft PR, log ADR (`record-decision`). |

## Canonical Examples vs. Legacy Quarantine

| Pattern | Canonical Reference (Mirror This) |
| :--- | :--- |
| Sandboxed path & policy boundary | [`crates/localforge-core/src/sandbox.rs`](./crates/localforge-core/src/sandbox.rs) |
| Constant-time OAuth 2.1 + PKCE store | [`crates/localforge-auth/src/store.rs`](./crates/localforge-auth/src/store.rs) |
| Sandboxed non-shell subprocess execution | [`crates/localforge-tools/src/exec.rs`](./crates/localforge-tools/src/exec.rs) |
| Streamable HTTP MCP + OAuth integration test | [`crates/localforge-server/tests/mcp_http_flow.rs`](./crates/localforge-server/tests/mcp_http_flow.rs) |
| Playbook-aligned `egui` design tokens & components | [`crates/localforge-ui/src/components.rs`](./crates/localforge-ui/src/components.rs) |

- **Legacy Quarantine (Do Not Imitate):** None (greenfield Rust 2024 codebase). Do not bypass `WorkspaceSandbox`, never invoke `sh -c`/`cmd /C`, and follow [`docs/UI_UX_HCI_AGENT_GUIDE.md`](./docs/UI_UX_HCI_AGENT_GUIDE.md) for all UI changes.

## Known Landmines & Non-Obvious Rules

- **Strict Workspace Lints:** `#![forbid(unsafe_code)]`, `missing_docs = "deny"`, `clippy::all = "deny"`, `pedantic/nursery = "warn"` (`-D warnings` in CI), `unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`.
- **MSRV 1.88 & Rust 1.100+ Lints:** Avoid post-1.88 std APIs (e.g., `floor_char_boundary`); suffix `f32` literals explicitly in `Stroke::new(1.0_f32, ...)`.
- **Windows Desktop Binary Lock:** Stop any running `localforge-desktop.exe` before rebuilding `-p localforge-desktop`.
- **Localhost-Only Control Plane:** Dashboard (`127.0.0.1:7879`) must NEVER be exposed through the public HTTPS tunnel; only the MCP+OAuth router (`:7878`) is tunneled.
- **egui Painter Hit-Testing & Radii:** Custom clickable rows (`nav_item`, `command_row`, `audit_row`) must paint text directly via `ui.painter()` (child `Label` widgets steal pointer clicks), and rounded gradients must use true tessellated rounded-rect meshes.

## On-Demand Context Hub

- **Rules & Skills Catalog:** [`.agents/INDEX.md`](./.agents/INDEX.md) *(skills under `.agents/skills/` are auto-discovered natively; read `INDEX.md` for all installed core, stack, and domain packs)*
- **Project Docs:** [`docs/architecture.md`](./docs/architecture.md) · [`docs/assurance-ledger.md`](./docs/assurance-ledger.md) · [`docs/decisions/`](./docs/decisions/0000-template.md) · [`.github/pull_request_template.md`](./.github/pull_request_template.md)
