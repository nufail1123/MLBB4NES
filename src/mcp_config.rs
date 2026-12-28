use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::Serialize;

#[derive(Serialize)]
struct McpConfigFile {
    #[serde(rename = "mcpServers")]
    mcp_servers: McpServers,
}

#[derive(Serialize)]
struct McpServers {
    #[serde(rename = "mlbb-harness")]
    mlbb_harness: McpServerEntry,
}

#[derive(Serialize)]
struct McpServerEntry {
    command: &'static str,
    args: Vec<String>,
}

/// Resolve the absolute path to `mcp_tools/` relative to the running workspace.
pub fn resolve_mcp_tools_dir() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            let candidate = ancestor.join("mcp_tools");
            if candidate.join("server.py").is_file() {
                return candidate.canonicalize().unwrap_or(candidate);
            }
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors() {
            let candidate = ancestor.join("mcp_tools");
            if candidate.join("server.py").is_file() {
                return candidate.canonicalize().unwrap_or(candidate);
            }
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let fallback = manifest_dir.join("mcp_tools");
    fallback.canonicalize().unwrap_or(fallback)
}

/// Generate the `mcpServers` JSON snippet pointing dynamically to `mcp_tools/server.py`.
pub fn generate_mcp_config_json() -> Result<String> {
    let mcp_dir = resolve_mcp_tools_dir();
    let mcp_dir_str = mcp_dir
        .to_str()
        .context("Path mcp_tools/ mengandung karakter non-UTF-8")?
        .to_string();

    let payload = McpConfigFile {
        mcp_servers: McpServers {
            mlbb_harness: McpServerEntry {
                command: "uv",
                args: vec![
                    "run".to_string(),
                    "--directory".to_string(),
                    mcp_dir_str,
                    "python".to_string(),
                    "server.py".to_string(),
                ],
            },
        },
    };

    serde_json::to_string_pretty(&payload).context("Gagal melakukan serialisasi MCP JSON config")
}
