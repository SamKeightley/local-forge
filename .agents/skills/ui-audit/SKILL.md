---
name: ui-audit
description: >-
  Use this skill to verify that a web or desktop user interface is not only
  visually polished but structurally sound—checking design token adherence,
  view/logic separation, 5 UI states, WCAG 2.2 accessibility (axe-core +
  keyboard Tab test), async race safety, and Core Web Vitals / frame budgets.
---

# Convergent UI Engineering Audit

Verify that a UI is constructed to production engineering standards—not merely "looks good" in a happy-path screenshot.

## Ground Rules

- **Zero-Findings Permission:** If all automated checks, keyboard flows, state checks, and token checks pass, issue **`PASS — Production-Ready UI`** without inventing cosmetic churn.
- **Automated Scanners Are Not Enough:** Automated engines like `axe-core` catch ~57% of total WCAG issue volume (~30–40% of distinct WCAG success criteria), leaving keyboard, focus, and semantic criteria uncovered; always combine automated scans with the manual/browser **Keyboard Tab & Focus Test**.

## Phase 1: Automated Structural & Accessibility Gate

1. Run build/typecheck and lint checks (including JSX/HTML a11y lint rules and style/token linters if configured).
2. Run `axe-core` (via Playwright/Vitest/DevTools) and Lighthouse (for web apps) on target views; confirm **0 critical/serious a11y violations** and **>= 90** Lighthouse Accessibility & Performance scores where applicable.

## Phase 2: Architecture & Design Token Inspection

1. **Token Drift Check:** Scan changed UI files for hardcoded hex colors, arbitrary pixel spacing, or inline style bloat bypassing the design token system.
2. **Component Separation:** Flag monolithic views mixing raw transport/DB queries or complex business logic directly into layout rendering.
3. **Async Race & Cleanup Check:** Verify async fetches/subscriptions cancel cleanly on unmount or rapid input change.

## Phase 3: The 5-State & Keyboard Walkthrough

Verify each audited screen or interactive widget across:
1. **5 States:** Loading, Empty, Error (with recovery/retry), Populated, and Extreme/Long Text + Responsive breakpoints.
2. **Keyboard-Only Flow:** Complete the primary task using *only* `Tab`, `Shift+Tab`, `Enter`/`Space`, `Arrow` keys, and `Esc`—confirming visible focus indicators, logical tab order, modal focus trapping, and focus restoration on close.
3. **Layout & Frame Stability:** Confirm zero unexpected layout shifts (**CLS**) during async loads and responsive interaction latency (**INP** / smooth desktop frame budget).

## Phase 4: Verdict

Fix confirmed structural, accessibility, or state blockers (with component/a11y regression tests) and report an explicit **`PASS`** or **`BLOCKED`** verdict with concrete evidence.
