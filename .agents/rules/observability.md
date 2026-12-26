---
description: Production observability and Day-2 operability standards covering structured logging, correlation IDs, safe error separation, PII redaction, health checks, and graceful shutdown.
---

# Observability & Operability Standards

- **Structured logs, zero debug spam:** Emit structured key-value/JSON logs with consistent severity levels (`debug`, `info`, `warn`, `error`) instead of ad-hoc `println!`/`console.log`/`print` statements.
- **OpenTelemetry spans, RED/USE metrics & cardinality bounds:** Thread request/trace/job correlation IDs (OpenTelemetry spans) across async boundaries, queues, and outbound RPCs. Track RED/USE saturation metrics with strict **label cardinality caps** (forbid unbounded high-cardinality keys like `user_id`, `request_id`, or `tx_hash` in metric dimensions), and turn every production incident into a permanent regression test or fitness function.
- **Separate user errors from internal diagnostics:** Return concise, safe, actionable messages to callers/UI—never leak raw stack traces, SQL fragments, or internal hostnames externally. Log rich diagnostic context internally with the safe correlation ID.
- **Scrub secrets & PII at the logger boundary:** Never log passwords, tokens, session cookies, API keys, or unredacted sensitive PII.
- **Health probes & graceful shutdown:** Expose clear liveness/readiness checks for services, handle `SIGTERM`/`SIGINT` cleanly by draining in-flight requests within a bounded timeout, and flush buffered telemetry/DB pools on exit.
