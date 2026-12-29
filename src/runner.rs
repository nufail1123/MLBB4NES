use std::path::PathBuf;
use std::process::Stdio;

use anyhow::{Context, Result};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;

use crate::mcp_config::resolve_mcp_tools_dir;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogStream {
    Stdout,
    Stderr,
    System,
    Info,
}

#[derive(Debug, Clone)]
pub struct LogEvent {
    pub stream: LogStream,
    pub line: String,
}

impl LogEvent {
    pub fn system(line: impl Into<String>) -> Self {
        Self {
            stream: LogStream::System,
            line: line.into(),
        }
    }

    pub fn info(line: impl Into<String>) -> Self {
        Self {
            stream: LogStream::Info,
            line: line.into(),
        }
    }

    pub fn stdout(line: impl Into<String>) -> Self {
        Self {
            stream: LogStream::Stdout,
            line: line.into(),
        }
    }

    pub fn stderr(line: impl Into<String>) -> Self {
        Self {
            stream: LogStream::Stderr,
            line: line.into(),
        }
    }
}

/// Run an arbitrary command asynchronously and stream stdout/stderr lines into `tx`.
pub async fn run_command_streaming(
    program: String,
    args: Vec<String>,
    cwd: Option<PathBuf>,
    tx: UnboundedSender<LogEvent>,
) -> Result<i32> {
    let mut cmd = Command::new(&program);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    if let Some(dir) = &cwd {
        cmd.current_dir(dir);
    }

    let _ = tx.send(LogEvent::system(format!(
        "Running: {} {}",
        program,
        args.join(" ")
    )));

    let mut child = cmd
        .spawn()
        .with_context(|| format!("Failed to spawn command: {program}"))?;

    let stdout_task = child.stdout.take().map(|stdout| {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tx.send(LogEvent::stdout(line)).is_err() {
                    break;
                }
            }
        })
    });

    let stderr_task = child.stderr.take().map(|stderr| {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tx.send(LogEvent::stderr(line)).is_err() {
                    break;
                }
            }
        })
    });

    let status = child
        .wait()
        .await
        .with_context(|| format!("Failed waiting for command: {program}"))?;

    if let Some(task) = stdout_task {
        let _ = task.await;
    }
    if let Some(task) = stderr_task {
        let _ = task.await;
    }

    let code = status.code().unwrap_or(-1);
    let _ = tx.send(LogEvent::system(format!(
        "Process exited with code {code}"
    )));

    Ok(code)
}

/// Start the FastMCP stdio server process (`uv run python server.py`) with streaming logs.
#[allow(dead_code)]
pub async fn run_mcp_server(tx: UnboundedSender<LogEvent>) -> Result<i32> {
    let mcp_dir = resolve_mcp_tools_dir();
    run_command_streaming(
        "uv".to_string(),
        vec![
            "run".to_string(),
            "--directory".to_string(),
            mcp_dir.to_string_lossy().into_owned(),
            "python".to_string(),
            "server.py".to_string(),
        ],
        Some(mcp_dir),
        tx,
    )
    .await
}

/// Quick non-blocking verification that `mcp_tools/server.py` imports and exposes tools cleanly.
pub async fn run_mcp_probe(hero_name: String, tx: UnboundedSender<LogEvent>) -> Result<i32> {
    let mcp_dir = resolve_mcp_tools_dir();
    run_command_streaming(
        "uv".to_string(),
        vec![
            "run".to_string(),
            "--directory".to_string(),
            mcp_dir.to_string_lossy().into_owned(),
            "python".to_string(),
            "-c".to_string(),
            "import json, sys, server; print(json.dumps(server.get_hero_info(sys.argv[1]), indent=2))"
                .to_string(),
            hero_name,
        ],
        Some(mcp_dir),
        tx,
    )
    .await
}
