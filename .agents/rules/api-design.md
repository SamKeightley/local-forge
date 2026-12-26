---
description: Public API, RPC, IPC, and CLI contract design standards covering uniform error envelopes (RFC 9457), idempotency keys, cursor pagination, bounded responses, additive versioning, and Unix-friendly CLI ergonomics.
---

# API, Protocol & CLI Contract Standards

- **Uniform, machine-readable error contracts:** Return one consistent structured error envelope across every endpoint (prefer **RFC 9457 Problem Details** for HTTP: `type`, `title`, `status`, `detail`, `instance`, plus safe `correlation_id`). Never return HTTP `200 OK` with `{ "error": ... }` or leak raw internal stack traces.
- **Idempotency on mutating operations:** Support explicit `Idempotency-Key` headers (or deterministic client request IDs) on non-idempotent mutations (payments, order creation, state transitions) so network retries never duplicate side effects.
- **Cursor pagination & mandatory response bounds:** Never return unbounded collections. Enforce sensible default and maximum page limits, and prefer opaque **cursor-based pagination** over `OFFSET` on large or mutating datasets.
- **Rate limits & backpressure:** Return accurate `429 Too Many Requests` + `Retry-After` headers and explicit payload-size limits (`413`) at the gateway boundary.
- **Additive-first contract evolution & `N`/`N-1` wire gates:** Version breaking API changes explicitly; add optional fields with safe defaults; never silently repurpose, rename, or tighten existing request/response fields. Generate OpenAPI/Protobuf/JSON Schema specs from source code and gate PRs with automated backward/forward schema diffing (`buf breaking`, OpenAPI diff) against persisted prior-release golden corpora.
- **Machine-friendly CLI & IPC ergonomics:** Send primary structured output to `stdout` (supporting `--json`), send progress/logs/errors exclusively to `stderr`, use meaningful non-zero exit codes, and keep `--help` accurate and scriptable.
