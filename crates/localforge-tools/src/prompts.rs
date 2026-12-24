//! Reusable MCP Prompts guiding cloud agents through high-signal engineering workflows.

use localforge_mcp::{
    ContentBlock, GetPromptResult, McpError, McpResult, PromptArgument, PromptDefinition,
    PromptHandler, PromptMessage,
};
use serde_json::{Map, Value};

/// Built-in engineering workflow prompts exposed via `prompts/list` and `prompts/get`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalForgePrompts;

impl PromptHandler for LocalForgePrompts {
    fn list_prompts(&self) -> Vec<PromptDefinition> {
        vec![
            PromptDefinition {
                name: "repo-onboarding".to_owned(),
                description: Some(
                    "Explore a local repository's architecture, ecosystems, recent commits, and test suite."
                        .to_owned(),
                ),
                arguments: vec![PromptArgument {
                    name: "repo".to_owned(),
                    description: Some("Registered repository name.".to_owned()),
                    required: true,
                }],
            },
            PromptDefinition {
                name: "fix-failing-tests".to_owned(),
                description: Some(
                    "Run tests in a local repository, diagnose failures, apply surgical fixes, and re-verify."
                        .to_owned(),
                ),
                arguments: vec![
                    PromptArgument {
                        name: "repo".to_owned(),
                        description: Some("Registered repository name.".to_owned()),
                        required: true,
                    },
                    PromptArgument {
                        name: "filter".to_owned(),
                        description: Some("Optional test name filter.".to_owned()),
                        required: false,
                    },
                ],
            },
            PromptDefinition {
                name: "review-local-changes".to_owned(),
                description: Some(
                    "Review unstaged and staged Git diffs for bugs, security risks, and idiomatic quality."
                        .to_owned(),
                ),
                arguments: vec![PromptArgument {
                    name: "repo".to_owned(),
                    description: Some("Registered repository name.".to_owned()),
                    required: true,
                }],
            },
            PromptDefinition {
                name: "implement-and-pr".to_owned(),
                description: Some(
                    "End-to-end feature or bugfix workflow: branch, implement, test, commit, push, and open a GitHub PR."
                        .to_owned(),
                ),
                arguments: vec![
                    PromptArgument {
                        name: "repo".to_owned(),
                        description: Some("Registered repository name.".to_owned()),
                        required: true,
                    },
                    PromptArgument {
                        name: "task".to_owned(),
                        description: Some("Description of the change or issue to implement.".to_owned()),
                        required: true,
                    },
                ],
            },
        ]
    }

    fn get_prompt(&self, name: &str, arguments: Map<String, Value>) -> McpResult<GetPromptResult> {
        let req_str = |key: &str| -> McpResult<String> {
            arguments
                .get(key)
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(|| {
                    McpError::InvalidParams(format!("missing required argument '{key}'"))
                })
        };

        match name {
            "repo-onboarding" => {
                let repo = req_str("repo")?;
                Ok(GetPromptResult {
                    description: Some(format!("Onboard onto repository '{repo}'")),
                    messages: vec![PromptMessage {
                        role: "user".to_owned(),
                        content: ContentBlock::Text {
                            text: format!(
                                "Inspect the local repository '{repo}' using LocalForge tools:\n\
                                 1. Call `detect_project` and `list_files` (max_depth=3).\n\
                                 2. Call `git_status` and `git_log` (limit=10).\n\
                                 3. Read the README and top-level manifest file.\n\
                                 Summarize the architecture, key modules, and how to run tests."
                            ),
                        },
                    }],
                })
            }
            "fix-failing-tests" => {
                let repo = req_str("repo")?;
                let filter_note = arguments
                    .get("filter")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(|f| format!(" focusing on filter `{f}`"))
                    .unwrap_or_default();
                Ok(GetPromptResult {
                    description: Some(format!("Fix failing tests in '{repo}'")),
                    messages: vec![PromptMessage {
                        role: "user".to_owned(),
                        content: ContentBlock::Text {
                            text: format!(
                                "Run `run_tests` in repository '{repo}'{filter_note}. \
                                 For every failure, read the relevant source and test files, \
                                 explain the root cause, apply minimal surgical fixes with `edit_file`, \
                                 and re-run `run_tests` until everything passes cleanly."
                            ),
                        },
                    }],
                })
            }
            "review-local-changes" => {
                let repo = req_str("repo")?;
                Ok(GetPromptResult {
                    description: Some(format!("Code review for local changes in '{repo}'")),
                    messages: vec![PromptMessage {
                        role: "user".to_owned(),
                        content: ContentBlock::Text {
                            text: format!(
                                "Review all local changes in repository '{repo}':\n\
                                 1. Run `git_status`, `git_diff` (unstaged), and `git_diff` (staged=true).\n\
                                 2. Read surrounding context in modified files where helpful.\n\
                                 3. Report correctness bugs, security issues, missing tests, and style improvements."
                            ),
                        },
                    }],
                })
            }
            "implement-and-pr" => {
                let repo = req_str("repo")?;
                let task = req_str("task")?;
                Ok(GetPromptResult {
                    description: Some(format!("Implement task and open PR in '{repo}'")),
                    messages: vec![PromptMessage {
                        role: "user".to_owned(),
                        content: ContentBlock::Text {
                            text: format!(
                                "Complete the following task in local repository '{repo}':\n\n\
                                 Task: {task}\n\n\
                                 Workflow:\n\
                                 1. Check `git_status` and create a clean feature branch via `git_checkout`.\n\
                                 2. Explore relevant code with `search_code` and `read_file`.\n\
                                 3. Implement the changes with `edit_file` / `write_file` and add tests.\n\
                                 4. Verify with `run_tests` and inspect `git_diff`.\n\
                                 5. Stage (`git_stage`), commit (`git_commit`), push (`git_push`), and open a PR (`gh_pr_create`) if the repo tier permits."
                            ),
                        },
                    }],
                })
            }
            other => Err(McpError::NotFound(format!("unknown prompt '{other}'"))),
        }
    }
}
