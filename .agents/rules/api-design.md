---
description: Public API, RPC, IPC, and CLI contract design standards covering uniform error envelopes (RFC 9457), receipt-backed idempotency, prefix-typed opaque resource IDs, cursor pagination, bounded responses, additive versioning, and Unix-friendly CLI ergonomics.
---

# API, Protocol & CLI Contract Standards

- **Uniform, machine-readable error contracts:** Return one consistent structured error envelope across every endpoint (prefer **RFC 9457 Problem Details** for HTTP: `type`, `title`, `status`, `detail`, `instance`, plus safe `correlation_id`). Never return HTTP `200 OK` with `{ "error": ... }` or leak raw internal stack traces.
- **Idempotency & distinct admission/acceptance/completion receipts:** Support explicit `Idempotency-Key` headers (or deterministic client request IDs) on non-idempotent mutations and model request admission, worker/provider acceptance, and terminal completion as distinct states. Replay stored receipts deterministically for matching `(principal_scope, intent_hash, idempotency_key)` within the replay window, and reconcile ambiguous upstream sends via receipt lookup before retrying so network retries never duplicate side effects.
- **Prefix-typed opaque resource IDs:** Issue stable prefix-tagged external IDs (e.g., `ord_...`, `usr_...`) using double-click-selectable `[A-Za-z0-9_]` characters without exposing sequential DB counters; treat well-formed IDs strictly as shape validation, never authorization.
- **Cursor pagination & mandatory response bounds:** Never return unbounded collections. Enforce sensible default and maximum page limits, and prefer opaque **cursor-based pagination** over `OFFSET` on large or mutating datasets.
- **Rate limits & backpressure:** Return accurate `429 Too Many Requests` + `Retry-After` headers and explicit payload-size limits (`413`) at the gateway boundary.
- **Additive-first contract evolution & `N`/`N-1` wire gates:** Version breaking API changes explicitly; add optional fields with safe defaults; never silently repurpose, rename, or tighten existing request/response fields. Generate OpenAPI/Protobuf/JSON Schema specs from source code and gate PRs with automated backward/forward schema diffing (`buf breaking`, OpenAPI diff) against persisted prior-release golden corpora.
- **Machine-friendly CLI & IPC ergonomics:** Send primary structured output to `stdout` (supporting `--json`), send progress/logs/errors exclusively to `stderr`, use meaningful non-zero exit codes, and keep `--help` accurate and scriptable.
