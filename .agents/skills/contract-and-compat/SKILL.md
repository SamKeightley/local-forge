---
name: contract-and-compat
description: >-
  Audits public API, CLI, wire, and SDK contracts for RFC 9457 error uniformity,
  idempotency keys, bounded cursor pagination, automated schema breaking-change
  diffs, and N/N-1 wire compatibility. Use before merging interface changes or releases.
---

# Contract & Wire Compatibility Audit

## Trigger & Scope
Run before merging changes to HTTP/gRPC/GraphQL APIs, CLI flags/JSON outputs, SDK surfaces, C-ABI headers, or persisted wire schemas.

## Deterministic Pre-Flight
- Generate fresh schema artifacts from source (OpenAPI, Protobuf descriptors, JSON Schema, CLI `--help`/JSON schemas, or C-ABI symbol tables).
- Locate the persisted prior-release (`N-1`) schema baseline and golden wire corpus; fail fast if baselines are missing for a versioned interface.
- Run automated breaking-change linters (`buf breaking`, `oasdiff breaking`, `cargo-semver-checks`, `abi-dumper`/ABI diff) and record exact exit codes.

## Protocol
1. **Error Envelope Uniformity:** Verify every error path returns one consistent structured envelope (RFC 9457 Problem Details for HTTP: `type`, `title`, `status`, `detail`, `instance`, `correlation_id`; structured `stderr` + non-zero exit codes for CLIs).
2. **Idempotency & Mutation Safety:** Confirm non-idempotent mutations honor `Idempotency-Key` (or deterministic client request IDs), replay identical results on retry, and reject payload mismatches with `409`/`422`.
3. **Pagination & Response Bounds:** Verify list endpoints enforce default and maximum page sizes, use opaque cursor pagination over `OFFSET`, and apply gateway payload caps (`413`) and rate-limit headers (`429` + `Retry-After`).
4. **Schema & ABI Diffing:** Inspect automated diff output across OpenAPI, Protobuf, JSON Schema, and C-ABI signatures; allow only additive changes with safe defaults unless a major version bump is explicitly declared.
5. **CLI & SDK Hygiene:** Confirm primary machine output goes strictly to `stdout` (`--json`), diagnostics/progress go to `stderr`, and generated SDK types compile cleanly against the new schema.

## Kill-List
- Returning HTTP `200 OK` wrapping `{ "error": ... }` or leaking raw stack traces / SQL fragments.
- Unbounded collection responses, unvalidated page limits, or mutating endpoints without idempotency protection.
- Silently renaming, removing, narrowing, or repurposing existing fields, enum variants, CLI flags, or ABI structs without a major version bump.
- Editing persisted `N-1` golden wire fixtures to force a failing compatibility test green.

## Oracle / Self-Disproof
- **Persisted `N` / `N-1` Cross-Decode Proof:** Decode `N-1` golden requests/events with `N` code AND decode `N` outputs with `N-1` decoders (ignoring unknown optional fields); assert round-trip semantic equivalence.
- **Adversarial Contract Probe:** Replay an identical `Idempotency-Key` concurrently and with a mutated body; send oversized limits/payloads and malformed JSON; prove exact RFC 9457 / exit-code compliance.

## Hard Verdict
- If every diff tool, `N`/`N-1` golden proof, and adversarial probe succeeds, issue **`PASS — Contract & Compatibility Verified`** with checked surfaces and tool outputs.
- Otherwise issue **`BLOCKED — Contract Regression`** citing exact breaking symbols, failing vectors, or missing bounds.
