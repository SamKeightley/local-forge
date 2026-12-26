//! Token-frugal structural code intelligence (`file_outline`) and structured
//! compiler/typechecker diagnostics (`get_diagnostics`) tools.

use std::path::Path;
use std::sync::Arc;

use localforge_core::{Capability, WorkspaceRegistry};
use localforge_mcp::{
    BoxFuture, CallToolResult, ToolAnnotations, ToolContext, ToolDefinition, ToolHandler,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::exec::run_subprocess;
use crate::fs::{MAX_READ_FILE_BYTES, read_bounded_utf8_file};
use crate::testing::detect_ecosystems;

/// Maximum symbols returned by a single `file_outline` invocation.
const MAX_OUTLINE_SYMBOLS: usize = 300;

/// Maximum structured diagnostic items returned by `get_diagnostics`.
const MAX_DIAGNOSTICS: usize = 100;

/// Returns the code-intelligence MCP tools (`file_outline`, `get_diagnostics`).
pub fn tools(registry: WorkspaceRegistry) -> Vec<Arc<dyn ToolHandler>> {
    vec![
        Arc::new(FileOutlineTool {
            registry: registry.clone(),
        }),
        Arc::new(GetDiagnosticsTool { registry }),
    ]
}

#[derive(Debug, Deserialize)]
struct FileOutlineArgs {
    repo: String,
    path: String,
}

/// A single structural symbol extracted from a source file.
#[derive(Debug, Clone, Serialize)]
pub struct OutlineSymbol {
    /// 1-based line number where the declaration starts.
    pub line: usize,
    /// Symbol category (`"fn"`, `"struct"`, `"enum"`, `"trait"`, `"impl"`, `"class"`, `"interface"`, `"type"`, `"heading"`, etc.).
    pub kind: &'static str,
    /// Cleaned single-line declaration signature (body omitted).
    pub signature: String,
}

struct FileOutlineTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for FileOutlineTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "file_outline".to_owned(),
            description: "Extract a compact structural outline of functions, types, traits, classes, and headings with 1-based line numbers—cutting token usage by ~80% compared to reading full files before jumping to specific line ranges with read_file.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo", "path"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "path": { "type": "string", "description": "Relative file path inside the repository." }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("File Structural Outline".to_owned()),
                read_only_hint: Some(true),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn call(&self, args: Value, _ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: FileOutlineArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            let (_repo, sandbox) =
                match self.registry.authorize(&parsed.repo, Capability::ReadFiles) {
                    Ok(v) => v,
                    Err(err) => return CallToolResult::error(err.to_string()),
                };

            let resolved = match sandbox.resolve_existing(&parsed.path) {
                Ok(p) => p,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let text = match read_bounded_utf8_file(resolved.absolute(), MAX_READ_FILE_BYTES).await
            {
                Ok(s) => s,
                Err(msg) => return CallToolResult::error(msg),
            };

            let ext = resolved
                .relative()
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let total_lines = text.lines().count();
            let (symbols, truncated) = extract_outline(&text, &ext);

            CallToolResult::json(&json!({
                "repo": parsed.repo,
                "path": resolved.display_relative(),
                "total_lines": total_lines,
                "symbol_count": symbols.len(),
                "truncated": truncated,
                "symbols": symbols,
            }))
        })
    }
}

fn extract_outline(source: &str, ext: &str) -> (Vec<OutlineSymbol>, bool) {
    let mut symbols = Vec::new();
    let mut truncated = false;
    let mut in_block_comment = false;

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if ext != "md" && ext != "py" {
            if in_block_comment {
                if trimmed.contains("*/") {
                    in_block_comment = false;
                }
                continue;
            }
            if trimmed.starts_with("/*") {
                if !trimmed.contains("*/") {
                    in_block_comment = true;
                }
                continue;
            }
            if trimmed.starts_with("//") {
                continue;
            }
        }

        let matched = match ext {
            "md" | "markdown" => classify_markdown(trimmed),
            "py" => classify_python(trimmed),
            "go" => classify_go(trimmed),
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => classify_ts_js(trimmed),
            _ => classify_rust_or_c_family(trimmed),
        };

        if let Some(kind) = matched {
            if symbols.len() >= MAX_OUTLINE_SYMBOLS {
                truncated = true;
                break;
            }
            symbols.push(OutlineSymbol {
                line: line_no,
                kind,
                signature: clean_signature(trimmed),
            });
        }
    }

    (symbols, truncated)
}

fn classify_markdown(trimmed: &str) -> Option<&'static str> {
    trimmed.starts_with('#').then_some("heading")
}

fn classify_python(trimmed: &str) -> Option<&'static str> {
    if trimmed.starts_with('#') {
        return None;
    }
    if trimmed.starts_with("class ") {
        Some("class")
    } else if trimmed.starts_with("def ") || trimmed.starts_with("async def ") {
        Some("fn")
    } else {
        None
    }
}

fn classify_go(trimmed: &str) -> Option<&'static str> {
    if trimmed.starts_with("func ") {
        Some("fn")
    } else if trimmed.starts_with("type ") {
        Some("type")
    } else {
        None
    }
}

fn classify_ts_js(trimmed: &str) -> Option<&'static str> {
    let s = trimmed
        .strip_prefix("export ")
        .unwrap_or(trimmed)
        .trim_start();
    let s = s.strip_prefix("default ").unwrap_or(s).trim_start();
    let s = s.strip_prefix("declare ").unwrap_or(s).trim_start();
    let s = s.strip_prefix("async ").unwrap_or(s).trim_start();
    let s = s.strip_prefix("abstract ").unwrap_or(s).trim_start();
    if s.starts_with("function ") || s.starts_with("function*") {
        Some("fn")
    } else if s.starts_with("class ") {
        Some("class")
    } else if s.starts_with("interface ") {
        Some("interface")
    } else if s.starts_with("type ") {
        Some("type")
    } else if s.starts_with("enum ") || s.starts_with("const enum ") {
        Some("enum")
    } else {
        None
    }
}

fn classify_rust_or_c_family(trimmed: &str) -> Option<&'static str> {
    let mut s = trimmed;
    for prefix in [
        "pub(crate) ",
        "pub(super) ",
        "pub ",
        "const ",
        "async ",
        "unsafe ",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim_start();
        }
    }
    // Check a second pass for combinations like `pub const fn` / `pub async fn`.
    for prefix in ["const ", "async "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim_start();
        }
    }

    if s.starts_with("fn ") {
        Some("fn")
    } else if s.starts_with("struct ") {
        Some("struct")
    } else if s.starts_with("enum ") {
        Some("enum")
    } else if s.starts_with("trait ") {
        Some("trait")
    } else if s.starts_with("impl ") || s.starts_with("impl<") {
        Some("impl")
    } else if s.starts_with("mod ") {
        Some("mod")
    } else if s.starts_with("type ") {
        Some("type")
    } else if trimmed.starts_with("pub const ") || trimmed.starts_with("const ") {
        Some("const")
    } else {
        None
    }
}

fn clean_signature(trimmed: &str) -> String {
    let without_brace = trimmed.strip_suffix('{').unwrap_or(trimmed).trim_end();
    if without_brace.chars().count() > 140 {
        let head: String = without_brace.chars().take(140).collect();
        format!("{head}…")
    } else {
        without_brace.to_owned()
    }
}

#[derive(Debug, Deserialize)]
struct GetDiagnosticsArgs {
    repo: String,
    #[serde(default)]
    ecosystem: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct DiagnosticItem {
    level: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<u64>,
    message: String,
}

struct GetDiagnosticsTool {
    registry: WorkspaceRegistry,
}

impl ToolHandler for GetDiagnosticsTool {
    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: "get_diagnostics".to_owned(),
            description: "Run the repository's static typechecker/compiler check (`cargo check --message-format=json`, `tsc --noEmit`, `go vet`, or `python -m compileall`) and return structured file/line/column errors and warnings.".to_owned(),
            input_schema: json!({
                "type": "object",
                "required": ["repo"],
                "properties": {
                    "repo": { "type": "string", "description": "Registered repository name." },
                    "ecosystem": {
                        "type": "string",
                        "enum": ["rust", "typescript", "go", "python"],
                        "description": "Optional explicit checker ecosystem (auto-detected if omitted)."
                    }
                },
                "additionalProperties": false
            }),
            annotations: Some(ToolAnnotations {
                title: Some("Get Compiler Diagnostics".to_owned()),
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            }),
        }
    }

    fn preview(&self, args: &Value) -> BoxFuture<'_, Option<String>> {
        let preview = serde_json::from_value::<GetDiagnosticsArgs>(args.clone())
            .ok()
            .and_then(|parsed| {
                let (_repo, sandbox) = self
                    .registry
                    .authorize(&parsed.repo, Capability::RunTests)
                    .ok()?;
                let eco = parsed
                    .ecosystem
                    .unwrap_or_else(|| detect_diag_ecosystem(sandbox.root()));
                let cmd = match eco.as_str() {
                    "rust" => "$ cargo check --all-targets --message-format=json",
                    "typescript" => "$ npx --no-install tsc --noEmit --pretty false",
                    "go" => "$ go vet ./...",
                    "python" => "$ python -B -m compileall -q .",
                    _ => return None,
                };
                Some(cmd.to_owned())
            });
        Box::pin(async move { preview })
    }

    fn call(&self, args: Value, ctx: ToolContext) -> BoxFuture<'_, CallToolResult> {
        Box::pin(async move {
            let parsed: GetDiagnosticsArgs = match serde_json::from_value(args) {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(format!("invalid arguments: {err}")),
            };

            let (_repo, sandbox) = match self.registry.authorize(&parsed.repo, Capability::RunTests)
            {
                Ok(v) => v,
                Err(err) => return CallToolResult::error(err.to_string()),
            };

            let eco = parsed
                .ecosystem
                .unwrap_or_else(|| detect_diag_ecosystem(sandbox.root()));

            let (program, cmd_args): (&str, Vec<String>) = match eco.as_str() {
                "rust" => (
                    "cargo",
                    vec![
                        "check".to_owned(),
                        "--all-targets".to_owned(),
                        "--message-format=json".to_owned(),
                    ],
                ),
                "typescript" => (
                    "npx",
                    vec![
                        "--no-install".to_owned(),
                        "tsc".to_owned(),
                        "--noEmit".to_owned(),
                        "--pretty".to_owned(),
                        "false".to_owned(),
                    ],
                ),
                "go" => ("go", vec!["vet".to_owned(), "./...".to_owned()]),
                "python" => (
                    "python",
                    vec![
                        "-B".to_owned(),
                        "-m".to_owned(),
                        "compileall".to_owned(),
                        "-q".to_owned(),
                        ".".to_owned(),
                    ],
                ),
                other => {
                    return CallToolResult::error(format!(
                        "unsupported diagnostics ecosystem '{other}' (supported: rust, typescript, go, python)"
                    ));
                }
            };

            ctx.emit_progress(
                0.1,
                Some(1.0),
                format!("Running {eco} diagnostics on '{}'…", parsed.repo),
            );
            let policy = self.registry.command_policy();
            let output = match run_subprocess(
                program,
                &cmd_args,
                sandbox.root(),
                policy.timeout_secs,
                (policy.max_output_bytes * 4).min(2 * 1024 * 1024),
            )
            .await
            {
                Ok(o) => o,
                Err(err) => return CallToolResult::error(err),
            };
            ctx.emit_progress(1.0, Some(1.0), "Diagnostics complete");

            let diagnostics = if eco == "rust" {
                parse_cargo_json_diagnostics(&output.stdout)
            } else {
                parse_line_diagnostics(&output.stdout, &output.stderr)
            };

            CallToolResult::json(&json!({
                "repo": parsed.repo,
                "ecosystem": eco,
                "clean": output.success && diagnostics.is_empty(),
                "exit_code": output.exit_code,
                "timed_out": output.timed_out,
                "duration_ms": output.duration_ms,
                "diagnostic_count": diagnostics.len(),
                "diagnostics": diagnostics,
            }))
        })
    }
}

fn detect_diag_ecosystem(root: &Path) -> String {
    if root.join("Cargo.toml").is_file() {
        return "rust".to_owned();
    }
    if root.join("tsconfig.json").is_file() {
        return "typescript".to_owned();
    }
    if root.join("go.mod").is_file() {
        return "go".to_owned();
    }
    let detected = detect_ecosystems(root);
    if detected.iter().any(|e| e == "python") {
        return "python".to_owned();
    }
    "rust".to_owned()
}

fn parse_cargo_json_diagnostics(stdout: &str) -> Vec<DiagnosticItem> {
    let mut items = Vec::new();
    for line in stdout.lines() {
        if items.len() >= MAX_DIAGNOSTICS {
            break;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if val.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let Some(msg) = val.get("message") else {
            continue;
        };
        let level = msg
            .get("level")
            .and_then(Value::as_str)
            .unwrap_or("error")
            .to_owned();
        if matches!(level.as_str(), "note" | "help" | "failure-note") {
            continue;
        }
        let text = msg
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let code = msg
            .pointer("/code/code")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let primary_span = msg.get("spans").and_then(Value::as_array).and_then(|arr| {
            arr.iter()
                .find(|s| s.get("is_primary").and_then(Value::as_bool) == Some(true))
                .or_else(|| arr.first())
        });
        let file = primary_span
            .and_then(|s| s.get("file_name"))
            .and_then(Value::as_str)
            .map(|s| s.replace('\\', "/"));
        let line_no = primary_span
            .and_then(|s| s.get("line_start"))
            .and_then(Value::as_u64);
        let col_no = primary_span
            .and_then(|s| s.get("column_start"))
            .and_then(Value::as_u64);

        items.push(DiagnosticItem {
            level,
            code,
            file,
            line: line_no,
            column: col_no,
            message: text,
        });
    }
    items
}

fn parse_line_diagnostics(stdout: &str, stderr: &str) -> Vec<DiagnosticItem> {
    let mut items = Vec::new();
    for line in stdout.lines().chain(stderr.lines()) {
        if items.len() >= MAX_DIAGNOSTICS {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        items.push(DiagnosticItem {
            level: if trimmed.to_ascii_lowercase().contains("warn") {
                "warning".to_owned()
            } else {
                "error".to_owned()
            },
            code: None,
            file: None,
            line: None,
            column: None,
            message: trimmed.to_owned(),
        });
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_outline_extracts_rust_declarations_and_skips_comments() {
        let sample = "\
// pub fn commented_out() {}
/*
pub struct IgnoredInBlockComment {}
*/
pub struct Engine {
    id: u64,
}

impl Engine {
    pub async fn run(&self) -> bool {
        true
    }
}
";
        let (symbols, truncated) = extract_outline(sample, "rs");
        assert!(!truncated);
        assert_eq!(symbols.len(), 3);
        assert_eq!(symbols[0].kind, "struct");
        assert_eq!(symbols[0].line, 5);
        assert_eq!(symbols[1].kind, "impl");
        assert_eq!(symbols[2].kind, "fn");
    }

    #[test]
    fn cargo_json_diagnostics_parser_extracts_primary_spans() {
        let line = r#"{"reason":"compiler-message","message":{"code":{"code":"E0425"},"level":"error","message":"cannot find value `x`","spans":[{"file_name":"src\\main.rs","is_primary":true,"line_start":12,"column_start":5}]}}"#;
        let parsed = parse_cargo_json_diagnostics(line);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].code.as_deref(), Some("E0425"));
        assert_eq!(parsed[0].file.as_deref(), Some("src/main.rs"));
        assert_eq!(parsed[0].line, Some(12));
        assert_eq!(parsed[0].column, Some(5));
    }

    #[test]
    fn file_outline_extracts_exported_typescript_declarations() {
        let ts = "\
export interface UserProfile {
  id: string;
}
export type UserId = string;
export const enum Role { Admin }
export abstract class BaseService {}
export default async function fetchProfile(): Promise<void> {}
export function helper() {}
";
        let (symbols, truncated) = extract_outline(ts, "ts");
        assert!(!truncated);
        assert_eq!(symbols.len(), 6);
        assert_eq!(symbols[0].kind, "interface");
        assert_eq!(symbols[1].kind, "type");
        assert_eq!(symbols[2].kind, "enum");
        assert_eq!(symbols[3].kind, "class");
        assert_eq!(symbols[4].kind, "fn");
        assert_eq!(symbols[5].kind, "fn");
    }
}
