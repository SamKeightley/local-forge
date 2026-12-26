---
description: Universal AI pipeline, model inference, and agentic tool standards covering eval-driven development, safe tensor loading, quantization drift, VRAM/token budgets, structured outputs, Lethal Trifecta security, and Dual-Sympathy MCP/CLI contracts.
---

# AI Pipelines, Inference & Agent Tool Standards

- **Eval-Driven Development & golden ratchets:** Maintain versioned golden evaluation datasets and deterministic scoring harnesses in-repo. Never ship prompt, retrieval/chunking, reranker, or model changes without recording Before vs. After eval deltas and enforcing non-regression thresholds.
- **Safe model & tensor ingestion:** Pin every external model weight, tokenizer, and adapter artifact by **SHA-256 digest**. Load weights exclusively from safe, non-executable formats (**`safetensors`** or structurally validated **`GGUF`** headers)—forbid raw Python `pickle`, `joblib`, and unverified `torch.load(..., weights_only=False)`.
- **Quantization drift verification:** Gate every quantized checkpoint (`FP16`, `BF16`, `INT8`, `Q4`/`Q5`) against an `FP32` reference baseline on representative inputs with explicit drift ceilings (WER, SNR, cosine similarity, perplexity, or task accuracy).
- **Hard inference resource & latency budgets:** Enforce pre-allocated VRAM and KV-cache ceilings, max context/output token caps, batch-size limits, and wall-clock timeouts so adversarial or long inputs cannot OOM or starve inference workers.
- **Grammar-constrained & schema-validated outputs:** Never parse free-form LLM prose with brittle regexes for downstream actions—use constrained decoding/structured outputs validated against strict JSON Schema/Pydantic/Zod types with explicit fallback handling.
- **Prompt-injection & Lethal Trifecta defense:** Treat all retrieved documents, web pages, emails, tool outputs, and user uploads as untrusted data, never instructions. Break the **Lethal Trifecta**—never let an agent simultaneously access **(1) private/sensitive data**, **(2) untrusted external text**, and **(3) unconfirmed outbound exfiltration/mutation** (network calls, webhooks, emails, writes) without hard capability isolation or explicit human confirmation.
- **Dual-Sympathy MCP & agent CLI contracts:** Enforce strict tool output byte/line ceilings with opaque pagination cursors (never dump unbounded payloads into context), declare accurate `readOnlyHint`/`destructiveHint`/`idempotentHint` annotations, provide `--dry-run` / preview modes for mutations, and return concise self-correcting error diagnostics naming the invalid parameter and expected format.
