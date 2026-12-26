//! Native MCP Resources and Resource Templates exposing repositories and files.

use localforge_core::{Capability, WorkspaceRegistry};
use localforge_mcp::{
    BoxFuture, McpError, McpResult, ReadResourceResult, ResourceContents, ResourceDefinition,
    ResourceHandler, ResourceTemplate,
};
use serde_json::json;

use crate::exec::run_subprocess;
use crate::testing::detect_ecosystems;

/// Resource handler implementing `localforge://` URIs.
#[derive(Debug, Clone)]
pub struct LocalForgeResources {
    registry: WorkspaceRegistry,
}

impl LocalForgeResources {
    /// Creates a new resource handler backed by `registry`.
    pub const fn new(registry: WorkspaceRegistry) -> Self {
        Self { registry }
    }
}

impl ResourceHandler for LocalForgeResources {
    fn list_resources(&self) -> Vec<ResourceDefinition> {
        let mut resources = vec![ResourceDefinition {
            uri: "localforge://repos".to_owned(),
            name: "Registered Local Repositories".to_owned(),
            description: Some(
                "JSON manifest of all enabled local repositories and their permission tiers."
                    .to_owned(),
            ),
            mime_type: Some("application/json".to_owned()),
        }];

        for repo in self.registry.list_enabled_repos() {
            resources.push(ResourceDefinition {
                uri: format!("localforge://repo/{}/status", repo.name),
                name: format!("{} (git status)", repo.name),
                description: Some(format!(
                    "Current Git branch and working tree status for '{}'.",
                    repo.name
                )),
                mime_type: Some("text/plain".to_owned()),
            });
        }

        resources
    }

    fn list_templates(&self) -> Vec<ResourceTemplate> {
        vec![
            ResourceTemplate {
                uri_template: "localforge://repo/{repo}/status".to_owned(),
                name: "Repository Git Status".to_owned(),
                description: Some("Live `git status --short --branch` output.".to_owned()),
                mime_type: Some("text/plain".to_owned()),
            },
            ResourceTemplate {
                uri_template: "localforge://repo/{repo}/file/{path}".to_owned(),
                name: "Repository File".to_owned(),
                description: Some(
                    "UTF-8 contents of any sandboxed file inside a repository.".to_owned(),
                ),
                mime_type: Some("text/plain".to_owned()),
            },
        ]
    }

    fn read_resource(&self, uri: &str) -> BoxFuture<'_, McpResult<ReadResourceResult>> {
        let uri_owned = uri.to_owned();
        Box::pin(async move {
            if uri_owned == "localforge://repos" {
                let repos: Vec<_> = self
                    .registry
                    .list_enabled_repos()
                    .into_iter()
                    .map(|r| {
                        json!({
                            "name": r.name,
                            "tier": r.tier,
                            "description": r.description,
                            "ecosystems": detect_ecosystems(&r.path),
                        })
                    })
                    .collect();
                let text = serde_json::to_string_pretty(&repos)
                    .map_err(|e| McpError::Internal(e.to_string()))?;
                return Ok(ReadResourceResult {
                    contents: vec![ResourceContents {
                        uri: uri_owned,
                        mime_type: Some("application/json".to_owned()),
                        text,
                    }],
                });
            }

            let Some(rest) = uri_owned.strip_prefix("localforge://repo/") else {
                return Err(McpError::NotFound(format!(
                    "unsupported resource URI '{uri_owned}'"
                )));
            };

            let Some((repo_name, tail)) = rest.split_once('/') else {
                return Err(McpError::InvalidParams(format!(
                    "malformed resource URI '{uri_owned}'"
                )));
            };

            if tail == "status" {
                let (_repo, sandbox) = self
                    .registry
                    .authorize(repo_name, Capability::GitRead)
                    .map_err(|e| McpError::InvalidParams(e.to_string()))?;
                let args = vec![
                    "status".to_owned(),
                    "--short".to_owned(),
                    "--branch".to_owned(),
                ];
                let out = run_subprocess("git", &args, sandbox.root(), 15, 64 * 1024)
                    .await
                    .map_err(McpError::Internal)?;
                return Ok(ReadResourceResult {
                    contents: vec![ResourceContents {
                        uri: uri_owned,
                        mime_type: Some("text/plain".to_owned()),
                        text: out.stdout,
                    }],
                });
            }

            if let Some(rel_path) = tail.strip_prefix("file/") {
                let (_repo, sandbox) = self
                    .registry
                    .authorize(repo_name, Capability::ReadFiles)
                    .map_err(|e| McpError::InvalidParams(e.to_string()))?;
                let target = sandbox
                    .resolve_existing(rel_path)
                    .map_err(|e| McpError::InvalidParams(e.to_string()))?;
                let text = crate::fs::read_bounded_utf8_file(
                    target.absolute(),
                    crate::fs::MAX_READ_FILE_BYTES,
                )
                .await
                .map_err(McpError::InvalidParams)?;
                return Ok(ReadResourceResult {
                    contents: vec![ResourceContents {
                        uri: uri_owned,
                        mime_type: Some("text/plain".to_owned()),
                        text,
                    }],
                });
            }

            Err(McpError::NotFound(format!(
                "unknown resource URI '{uri_owned}'"
            )))
        })
    }
}
