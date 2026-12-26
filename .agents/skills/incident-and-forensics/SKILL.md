---
name: incident-and-forensics
description: >-
  Executes mitigate-first live outage response, pre-restart volatile forensic
  capture, Bayesian causal bisection, and blameless 5-Whys postmortems graduated
  into permanent regression tests or fitness gates. Use during incidents or reviews.
---

# Incident Triage & Forensic Postmortem

## Trigger & Scope
Run immediately on production/staging SLO burn, outage, data corruption, or severe latency/error spikes, and through post-incident root-cause closure.

## Deterministic Pre-Flight
- Establish incident timeline anchor (`T0` symptom onset, last deploy/config/flag SHA, affected blast radius, active SLO burn rate).
- Verify access to rollback/kill-switch controls, read-only telemetry (metrics/traces/logs), and host/container forensic capture tools before altering live state.

## Protocol
1. **Mitigate First (Before Deep Root-Causing):** Restore user-facing stability immediately via rollback, feature kill-switch, traffic shift, or load shedding; never delay mitigation to "keep debugging" a burning system.
2. **Capture Volatile Forensics Before Restart:** When a live process must be recycled, snapshot volatile evidence *first* (heap/CPU/goroutine/thread dumps, `pg_stat_activity`/active locks, open FDs, tail logs, WAL/checkpoint state) to durable storage.
3. **Bayesian Causal Bisection:** List top competing hypotheses with explicit priors (recent deploy, config/flag flip, dependency regression, traffic/skew shift, resource exhaustion); run the cheapest discriminating check that eliminates the largest hypothesis space per step (e.g., `git bisect`, canary vs. baseline diff, trace critical-path breakdown).
4. **Verify Mechanism & Blast Radius:** Prove the causal chain from trigger -> amplification -> user symptom using timestamped telemetry, and quantify any data/state impact requiring backfill or reconciliation.
5. **Graduate 5-Whys to Permanent Defense:** Run blameless 5-Whys across technical and systemic causes, then encode every prevention item as a permanent regression test, CI lint, or `.agents/fitness.json` gate (never "be more careful").

## Kill-List
- Restarting or killing a wedged process before capturing volatile heap/thread/query/WAL forensics (destroying the only evidence).
- Deep-diving code paths while customer-facing SLOs continue burning and a known-good rollback or kill-switch is available.
- Treating correlation as causation without disproving rival hypotheses, or closing an incident with prose-only action items.

## Oracle / Self-Disproof
- **Causal Repro Proof:** Reproduce the failure mode in an isolated test/harness matching the exact trigger condition, observe the identical failure signature, apply the fix, and confirm the new regression test / `.agents/fitness.json` gate fails before and passes after.
- **Residual Risk Check:** Confirm the post-mitigation telemetry matches pre-`T0` baseline across error rate, tail latency, and saturation.

## Hard Verdict
- During live triage, issue **`MITIGATED — Forensic Capture Complete`** once SLOs stabilize and evidence is preserved.
- Close post-incident only with **`PASS — Root Cause Proven & Guarded`** once the causal repro and permanent regression test or `.agents/fitness.json` gate are merged; otherwise **`BLOCKED — Unverified Root Cause`**.
