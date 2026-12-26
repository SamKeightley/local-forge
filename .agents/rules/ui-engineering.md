---
description: Production UI engineering standards pairing HCI/visual craft with command-bus headless parity, 3-tier design tokens, view/logic separation, WCAG 2.2 AA and accessibility-tree verification, 5 mandatory UI states, and CWV/frame budgets.
---

# UI / UX Engineering Standards

- **Separate presentation, state, and domain logic:** Never build 800-line monolithic views mixing API/DB calls, business rules, and layout markup. Keep presentational components small and composable; isolate data fetching and business rules in dedicated hooks, stores, or controllers.
- **Command-bus headless & automation parity:** Mutate application and engine state strictly through registered command IDs rather than widget-local callbacks so CLI, headless tests, and MCP/automation interfaces can execute every GUI capability (enforced by a headless parity test or matrix).
- **3-tier Design Tokens (zero magic values):** Drive color, typography, spacing, radii, and elevation from tiered tokens (**Primitive → Semantic → Component**). Never hardcode arbitrary hex colors or random pixel offsets (`margin: 13px`) outside token definitions.
- **HCI & Visual Hierarchy:** Establish clear visual hierarchy, predictable spacing rhythm, generous whitespace, and low extraneous cognitive load. Never rely on color alone to convey state (pair with text or icon).
- **Mandatory 5 UI States:** Every data-driven view must handle **(1) Loading** (skeleton/placeholder), **(2) Empty** (clear next action), **(3) Error** (human-readable + retry), **(4) Populated**, and **(5) Overflow / Long-Text / Narrow Viewport** cleanly.
- **Semantic Markup & WCAG 2.2 AA:** Use native interactive elements (`<button>`, `<a>`, `<nav>`, `<main>`, `<label>`)—never clickable `<div>`/`<span>` (*"No ARIA is better than bad ARIA"*). Enforce >= 4.5:1 text contrast (3:1 large/UI), >= 24×24px target sizes, visible high-contrast focus rings, and keyboard operability (`Tab`, `Shift+Tab`, `Enter`, `Esc`, modal focus trapping).
- **Dual screenshot & accessibility-tree verification:** Ensure keyboard navigation moves real toolkit focus (never just painting a focus ring), announce off-focus state changes via live regions, and pair every visual screenshot check with an accessibility-tree inspection verifying role, accessible name (starting with the visible label), state, and editability.
- **Async Race Safety & Rendering Budgets:** Cancel stale async requests (`AbortController` / task handles), reserve explicit dimensions/aspect ratios on media/dynamic containers to prevent **CLS**, optimize **LCP**, and keep interaction handlers lightweight to protect **INP** / 60fps frame budgets.
