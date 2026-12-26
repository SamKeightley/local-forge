---
name: eval-and-tool-audit
description: >-
  Audits AI pipelines, local model inference code, and MCP or CLI agent tools
  for golden eval ratchets, SHA-256 safe weight loading, quantization drift
  gates, Lethal Trifecta prompt-injection boundaries, and token-frugal tool
  schemas. Use before shipping prompt, model, retrieval, or agent tool changes.
---

# Convergent AI Pipeline & Agent Tool Audit

Verify evaluation rigor, tensor supply-chain safety, inference budgets, prompt-injection isolation, and MCP/CLI tool hygiene using Quote-First evidence (`file:line` + verbatim snippet).

## Ground Rules

- **Zero-Findings Permission:** If eval ratchets, weight loading, quantization gates, Lethal Trifecta isolation, and tool contracts all pass, issue **`PASS — AI & Agent System Invariants Verified`**.
- **Quote-First Evidence Only:** Every finding must cite exact `file:line`, verbatim code or tool schema, concrete exploit/failure path, and severity (`Blocker`/`High`/`Medium`/`Low`).

## Checks

1. **Eval Ratchets & Structured Output Discipline:**
   - Confirm prompt, retrieval, or model changes have recorded Before vs. After golden eval deltas with non-regression checks.
   - Verify downstream LLM outputs use grammar-constrained decoding or strict schema validation rather than brittle regex/string parsing.
2. **Safe Tensor Loading, Pinning & Quantization Drift:**
   - Scan weight/checkpoint loaders for raw `pickle`, `joblib`, or `torch.load` without `weights_only=True`; require `safetensors` or validated `GGUF` headers and SHA-256 pinning.
   - Verify quantized weights (`FP16`/`INT8`/`Q4`) have documented `FP32` baseline drift measurements (WER/SNR/cosine/perplexity) and enforced VRAM/KV-cache/token/timeout ceilings.
3. **Lethal Trifecta & Indirect Prompt Injection:**
   - Map every agent loop's data sources and tool sinks; flag any path combining **private data + untrusted external text + unconfirmed outbound exfiltration/mutation** as a **`Blocker`**.
   - Verify untrusted tool/retrieval outputs are strictly delimited as data and cannot escalate tool permissions.
4. **MCP & Agent CLI Tool Hygiene:**
   - Inspect tool schemas and handlers for bounded output byte/line ceilings, opaque pagination cursors, accurate `readOnlyHint`/`destructiveHint` annotations, dry-run support on mutating tools, and actionable self-correcting error diagnostics.
5. **Verdict:** Record audited prompts/models/tools, eval metrics, and commands in `docs/assurance-ledger.md`, and issue **`PASS`** or **`BLOCKED`**.
