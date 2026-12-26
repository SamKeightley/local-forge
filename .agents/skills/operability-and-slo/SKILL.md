---
name: operability-and-slo
description: >-
  Gates production readiness across OpenTelemetry trace propagation, metric
  cardinality caps, multi-burn-rate SLO alerts, degraded safe-mode tiers,
  graceful shutdown draining, and verified backup-restore drills. Use before launches.
---

# Operability & SLO Production-Readiness Gate

## Trigger & Scope
Run before launching a new service/worker, changing critical traffic or persistence paths, or promoting a major release—closing the delivery loop with live telemetry feedback (Kalman-closed delivery).

## Deterministic Pre-Flight
- Inventory entrypoints (HTTP/gRPC/queue/cron), downstream dependencies, emitted metrics/traces/logs, alert rules, feature kill-switches, and backup targets.
- Check live/staging OTel collector pipeline, health/readiness endpoints, and termination grace period (`terminationGracePeriodSeconds` vs. app drain timeout).

## Protocol
1. **OpenTelemetry Propagation & Scrubbing:** Verify `traceparent`/`baggage` context propagates intact across async tasks, queues, and outbound RPCs; confirm structured logs include `trace_id`/`span_id` and scrub secrets/PII at the logger boundary.
2. **Metric Cardinality Audit:** Enumerate every counter/histogram/gauge and its label keys; cap cardinality strictly to bounded enums (service, route template, status class) and verify RED/USE coverage.
3. **Multi-Burn-Rate SLOs:** Verify SLIs (availability, latency percentiles, freshness/correctness) back multi-window burn-rate alerts (e.g., fast 2% budget in 1h + slow 5% in 6h) tied to actionable runbooks rather than noisy threshold spam.
4. **Degraded Safe-Modes & Kill-Switches:** Confirm non-critical features have runtime kill-switches, load-shedding/circuit-breaker ceilings exist, and the service degrades predictably when optional dependencies fail.
5. **Graceful Shutdown & Restore Drills:** Verify `SIGTERM`/`SIGINT` immediately flips readiness to unhealthy, drains in-flight requests within a bounded timeout, flushes telemetry/pools, and that a recent backup restored cleanly to an isolated target.

## Kill-List
- Unbounded high-cardinality metric labels (`user_id`, `request_id`, `tx_hash`, raw URL paths, dynamic error strings).
- Broken trace context across queues/workers, raw `println`/`console.log` spam, or PII/token leakage in logs/spans.
- Services lacking runtime kill-switches, readiness/liveness separation, or bounded `SIGTERM` draining.
- Unverified "write-only" backups with no recorded restore-and-verify drill within the RPO/RTO window.

## Oracle / Self-Disproof
- **Drain & Fault-Injection Proof:** Send `SIGTERM` under active request load and assert zero dropped in-flight requests and clean exit before hard kill; trip a dependency fault or kill-switch and verify degraded safe-mode holds SLOs.
- **Cardinality & Restore Proof:** Scrape `/metrics` under synthetic multi-user traffic and assert constant series count; execute a backup restore into a clean environment and verify checksum/row-count parity within RTO.

## Hard Verdict
- If telemetry propagation, bounded cardinality, multi-burn-rate SLOs, safe-mode degradation, graceful drain, and restore drill evidence all hold, issue **`PASS — Production Operability Verified`**.
- Otherwise issue **`BLOCKED — Operability Gap`** listing each missing gate and required remediation.
