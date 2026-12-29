//! NovaCode (`nova --mode pipe`): one JSON object per line. Protocol: NovaCode `docs/headless.md`.
//!
//! Nova is a full agent with its own file, shell and browser tools, and `--deny-tools` only
//! rejects approvals. NovaDive wants text only, so it also runs in an app-owned folder whose
//! policy denies every tool, rejects approvals, and kills the process on any tool call.
//! Booting takes 30-60 s, so there is no one-shot fallback.

use crate::discovery::{clean_provider_env, resolve_executable, spawn_cli_command, StderrTail};
use crate::types::{TurnDelta, TurnRequest, TurnResponse};
use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::{mpsc, Mutex, Notify};

const BOOT_TIMEOUT: Duration = Duration::from_secs(240);
const TURN_TIMEOUT: Duration = Duration::from_secs(60);
const NO_TOOLS: &str = "Do not call any tool (no eval, search, files, shell or browser). \
Answer directly with text only.";

/// Denied by name because Nova's policy file has no wildcard.
const DENIED_TOOLS: &str = "eval MCPCode MCPTool call_tool search_tools task nova_dispatch summon_agent \
spawn_agent cancel_agent get_agent list_agents start_async_task update_async_task check_async_task \
cancel_async_task list_async_tasks shell bash execute execute_code run_tests start_dev_server stop_server \
daemon python_kernel ls read_file glob grep write_file edit_file delete delete_file move_file apply_patch \
restore_file NotebookEditTool notebook_edit write_todos fetch_url web_search duckduckgo_search image_gen \
read_memory write_memory remember forget recall list_memories computer_action computer_start \
computer_screenshot computer_status computer_save_file CronCreateTool CronDeleteTool CronListTool \
EnterWorktreeTool ExitWorktreeTool enter_plan_mode exit_plan_mode ask_user_question skill_manage \
wiki_write wiki_read wiki_search wiki_update_index ui_inspect ui_patch ui_preview ui_commit ui_rollback \
create_artifact update_artifact list_artifacts sleep_desktop restart_task terminate_task get_task_status \
get_task_logs list_background_tasks wait_for_task list_waiters send_agent_message read_agent_messages \
send_message read_messages team_create team_delete team_message task_create task_get task_list \
task_update task_claim handoff_save capture_terminal TerminalCaptureTool CtxInspectTool inspect_context \
caveman caveman_tool think speak code_search scan_directory summarize_file file_outline";

fn pipe_args(model: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "--mode", "pipe", "--bare", "--deny-tools", "--trust-workspace", "--no-agent-server",
        "--startup-timeout", "240",
    ]
    .map(String::from)
    .to_vec();
    let model = model.trim();
    if !model.is_empty() && model != "default" {
        args.extend(["--model".into(), model.into()]);
    }
    args
}

/// The static list plus every tool the user's Nova knows about: their MCP tools and any tool
/// their own policy mentions.
fn denied_tools(nova_home: Option<&Path>) -> Vec<String> {
    let mut names: Vec<String> = DENIED_TOOLS.split_whitespace().map(String::from).collect();
    let read = |file: &str| -> Option<Value> {
        serde_json::from_str(&std::fs::read_to_string(nova_home?.join(file)).ok()?).ok()
    };
    if let Some(policy) = read("approval-policy.json") {
        if let Some(tools) = policy["tools"].as_object() {
            names.extend(tools.keys().cloned());
        }
    }
    if let Some(cache) = read("mcp_tools_cache.json") {
        for (server, entry) in cache.as_object().into_iter().flatten() {
            for tool in entry["tools"].as_array().into_iter().flatten() {
                if let Some(name) = tool["name"].as_str() {
                    names.push(format!("{server}_{name}"));
                }
            }
        }
    }
    names
}

/// Writes the deny-all policy. The empty `.git` makes Nova treat this folder, not a parent
/// repository, as the project whose policy applies.
fn prepare_workdir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir.join(".git"))?;
    std::fs::create_dir_all(dir.join(".nova"))?;
    let home = novadive_core::paths::home_dir().map(|h| h.join(".nova"));
    let tools: serde_json::Map<String, Value> = denied_tools(home.as_deref())
        .into_iter()
        .map(|name| (name, json!("deny")))
        .collect();
    std::fs::write(
        dir.join(".nova").join("approval-policy.json"),
        serde_json::to_vec(&json!({ "tools": tools }))?,
    )
    .context("could not write Nova's deny-all policy")
}

#[derive(Debug, PartialEq)]
enum Frame {
    Ready,
    Text(String),
    Thought(String),
    /// Streamed text so far was abandoned by Nova.
    Discard,
    FullText(String),
    Tool(String),
    Approval(String),
    /// `fatal`: no `done` frame will follow.
    Error { message: String, fatal: bool },
    Done { ok: bool, status: String },
    Other,
}

/// Frames for another request id are ignored.
fn parse_frame(line: &str, request_id: &str) -> Frame {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
        return Frame::Other;
    };
    let text = |key: &str| v[key].as_str().unwrap_or("").to_string();
    let kind = v["type"].as_str().unwrap_or("");
    // A tool call is dangerous whichever request it claims to belong to.
    if matches!(kind, "tool_call" | "tool_result" | "subagent_task" | "input_required") {
        let tool = v["tool"].as_str().unwrap_or(kind);
        return Frame::Tool(tool.to_string());
    }
    if kind == "approval_required" {
        return Frame::Approval(text("interrupt_id"));
    }
    if v["request_id"].as_str().is_some_and(|id| id != request_id) {
        return Frame::Other;
    }
    match kind {
        "ready" => Frame::Ready,
        "text_delta" => Frame::Text(text("content")),
        "reasoning_delta" => Frame::Thought(text("content")),
        "text_discard" => Frame::Discard,
        "text" if v["is_subagent"] != true => Frame::FullText(text("content")),
        "error" => Frame::Error {
            message: text("message"),
            fatal: v["code"] != "execution_error",
        },
        "done" => Frame::Done {
            ok: v["ok"] == true,
            status: text("status"),
        },
        _ => Frame::Other,
    }
}

struct NovaProc {
    child: Child,
    stdin: ChildStdin,
    out: Lines<BufReader<ChildStdout>>,
    stderr: StderrTail,
    model: String,
    turns: usize,
    system_prompt: String,
}

impl NovaProc {
    async fn boot(exe: &Path, dir: &Path, model: &str) -> Result<Self> {
        prepare_workdir(dir)?;
        let args = pipe_args(model);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut cmd = spawn_cli_command(exe, &args);
        cmd.current_dir(dir)
            .env_clear()
            .envs(clean_provider_env())
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn {}", exe.display()))?;
        let mut proc = Self {
            stdin: child.stdin.take().unwrap(),
            out: BufReader::new(child.stdout.take().unwrap()).lines(),
            stderr: StderrTail::new(child.stderr.take().unwrap()),
            child,
            model: model.to_string(),
            turns: 0,
            system_prompt: String::new(),
        };
        let ready = tokio::time::timeout(BOOT_TIMEOUT, async {
            loop {
                let line = proc.out.next_line().await?.ok_or_else(|| anyhow!("Nova exited while starting"))?;
                match parse_frame(&line, "") {
                    Frame::Ready => return Ok(()),
                    Frame::Error { message, .. } => return Err(anyhow!("Nova failed to start: {message}")),
                    _ => {}
                }
            }
        })
        .await
        .unwrap_or_else(|_| Err(anyhow!("Nova startup timed out")));
        match ready {
            Ok(()) => Ok(proc),
            Err(err) => Err(proc.fail(err).await),
        }
    }

    /// Kills the process and adds what it said on stderr.
    async fn fail(mut self, err: anyhow::Error) -> anyhow::Error {
        let _ = self.child.kill().await;
        self.stderr.annotate(err).await
    }

    fn usable(&mut self, model: &str) -> bool {
        self.model == model && matches!(self.child.try_wait(), Ok(None))
    }

    async fn send(&mut self, frame: Value) -> Result<()> {
        let line = format!("{frame}\n");
        tokio::time::timeout(Duration::from_secs(10), async {
            self.stdin.write_all(line.as_bytes()).await?;
            self.stdin.flush().await
        })
        .await
        .context("Nova stdin write timed out")??;
        Ok(())
    }

    async fn prompt(
        &mut self,
        req: &TurnRequest,
        delta_tx: Option<&mpsc::UnboundedSender<TurnDelta>>,
    ) -> Result<(String, String)> {
        let id = uuid::Uuid::new_v4().to_string();
        // The process keeps the conversation, so instructions go once unless they change.
        let content = if self.turns == 0 || self.system_prompt != req.system_prompt {
            format!("{}\n\n{NO_TOOLS}\n\n{}", req.system_prompt, req.prompt)
        } else {
            req.prompt.clone()
        };
        let mut frame = json!({ "type": "prompt", "id": id, "content": content });
        if !req.images.is_empty() {
            frame["images"] = req
                .images
                .iter()
                .map(|img| {
                    let format = img.mime_type.trim_start_matches("image/");
                    json!({ "base64_data": img.base64_data, "format": format })
                })
                .collect();
        }
        self.turns += 1;
        self.system_prompt = req.system_prompt.clone();
        self.send(frame).await?;

        let (mut text, mut full, mut thoughts, mut error) =
            (String::new(), String::new(), String::new(), String::new());
        loop {
            let line = self.out.next_line().await?.ok_or_else(|| anyhow!("Nova exited before finishing"))?;
            match parse_frame(&line, &id) {
                Frame::Text(t) => {
                    text.push_str(&t);
                    if let Some(tx) = delta_tx {
                        let _ = tx.send(TurnDelta::Text(t));
                    }
                }
                Frame::Thought(t) => {
                    thoughts.push_str(&t);
                    if let Some(tx) = delta_tx {
                        let _ = tx.send(TurnDelta::Thought(t));
                    }
                }
                Frame::Discard => text.clear(),
                Frame::FullText(t) => full = t,
                Frame::Tool(name) => {
                    let _ = self.send(json!({ "type": "cancel" })).await;
                    return Err(anyhow!("Nova tried to use its own tool '{name}', so it was stopped"));
                }
                Frame::Approval(interrupt_id) => {
                    self.send(json!({ "type": "approval", "interrupt_id": interrupt_id, "decision": "reject" }))
                        .await?;
                }
                Frame::Error { message, fatal } => {
                    if fatal {
                        return Err(anyhow!("Nova error: {message}"));
                    }
                    error = message;
                }
                Frame::Done { ok, status } => {
                    if !ok {
                        let why = if error.is_empty() { status } else { error };
                        return Err(anyhow!("Nova error: {why}"));
                    }
                    return Ok((if text.is_empty() { full } else { text }, thoughts));
                }
                Frame::Ready | Frame::Other => {}
            }
        }
    }
}

/// One warm process holds the current task. Because it accumulates history, a new task takes
/// a clean standby that was booted in the background while the previous one was still loaded.
pub struct WarmNovaClient {
    exe: PathBuf,
    dir: PathBuf,
    active: Mutex<Option<NovaProc>>,
    /// Locked for a whole boot, so a turn waits for it instead of booting a second one.
    standby: Mutex<Option<NovaProc>>,
}

impl WarmNovaClient {
    pub fn new() -> Result<Self> {
        let exe = resolve_executable("nova").ok_or_else(|| anyhow!("CLI 'nova' not found in PATH"))?;
        let dir = novadive_core::paths::app_local_dir()
            .unwrap_or_else(|| std::env::temp_dir().join("novadive"))
            .join("nova-pipe-cwd");
        Ok(Self::with_exe(exe, dir))
    }

    fn with_exe(exe: PathBuf, dir: PathBuf) -> Self {
        Self { exe, dir, active: Mutex::new(None), standby: Mutex::new(None) }
    }

    pub async fn is_warm(&self) -> bool {
        self.active.try_lock().is_ok_and(|p| p.is_some())
            || self.standby.try_lock().is_ok_and(|p| p.is_some())
    }

    /// Makes sure a clean process for `model` exists or is booting.
    pub async fn prewarm(&self, model: &str) -> Result<()> {
        let mut standby = self.standby.lock().await;
        if standby.as_mut().is_some_and(|p| p.usable(model)) {
            return Ok(());
        }
        if self.active.lock().await.as_mut().is_some_and(|p| p.turns == 0 && p.usable(model)) {
            return Ok(());
        }
        *standby = Some(NovaProc::boot(&self.exe, &self.dir, model).await?);
        Ok(())
    }

    async fn take(&self, model: &str, new_session: bool) -> Result<NovaProc> {
        if let Some(mut proc) = self.active.lock().await.take() {
            if proc.usable(model) && !(new_session && proc.turns > 0) {
                return Ok(proc);
            }
            let _ = proc.child.kill().await;
        }
        let mut standby = self.standby.lock().await;
        if let Some(mut proc) = standby.take() {
            if proc.usable(model) {
                return Ok(proc);
            }
        }
        NovaProc::boot(&self.exe, &self.dir, model).await
    }

    /// `cancel` drops the process mid-turn, which kills it.
    pub async fn send_turn(
        &self,
        req: &TurnRequest,
        delta_tx: Option<mpsc::UnboundedSender<TurnDelta>>,
        cancel: &Notify,
    ) -> Result<TurnResponse> {
        let started = Instant::now();
        let turn = async {
            let mut proc = self.take(req.model.trim(), req.new_session).await?;
            let reply = tokio::time::timeout(TURN_TIMEOUT, proc.prompt(req, delta_tx.as_ref()))
                .await
                .unwrap_or_else(|_| Err(anyhow!("Nova request timed out after {TURN_TIMEOUT:?}")));
            match reply {
                Ok((raw_text, thoughts)) => {
                    *self.active.lock().await = Some(proc);
                    Ok(TurnResponse { raw_text, thoughts, elapsed_ms: started.elapsed().as_millis() as u64 })
                }
                Err(err) => Err(proc.fail(err).await),
            }
        };
        tokio::select! {
            biased;
            _ = cancel.notified() => Err(anyhow!("Nova turn cancelled")),
            res = turn => res,
        }
    }

    pub async fn shutdown(&self) {
        // A slot held by a boot in progress is skipped rather than waited for: its process is
        // killed when the last handle to this client is dropped.
        for slot in [&self.active, &self.standby] {
            let proc = slot.try_lock().ok().and_then(|mut slot| slot.take());
            if let Some(mut proc) = proc {
                let _ = proc.child.kill().await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ChatImage;
    use novadive_core::ReasoningEffort;

    #[test]
    fn builds_locked_down_pipe_args() {
        let args = pipe_args("default");
        for flag in ["--bare", "--deny-tools", "--trust-workspace", "--no-agent-server"] {
            assert!(args.iter().any(|a| a == flag), "{flag}");
        }
        assert_eq!(&args[..2], ["--mode", "pipe"]);
        assert!(!args.iter().any(|a| a == "--model" || a == "--auto-approve" || a == "-p"));
        assert_eq!(&pipe_args("opencode:some-model")[args.len()..], ["--model", "opencode:some-model"]);

        let denied = denied_tools(None);
        for tool in ["eval", "task", "write_file", "shell", "MCPTool", "delete"] {
            assert!(denied.iter().any(|t| t == tool), "{tool}");
        }
    }

    #[test]
    fn parses_pipe_frames() {
        let p = |line: &str| parse_frame(line, "r1");
        assert_eq!(p(r#"{"type":"text_delta","content":"hi","request_id":"r1"}"#), Frame::Text("hi".into()));
        assert_eq!(p(r#"{"type":"text_delta","content":"old","request_id":"r0"}"#), Frame::Other);
        assert_eq!(p(r#"{"type":"done","request_id":"r1","status":"success","ok":true}"#),
            Frame::Done { ok: true, status: "success".into() });
        assert_eq!(p(r#"{"type":"tool_call","tool":"eval","request_id":"r0"}"#), Frame::Tool("eval".into()));
        assert_eq!(p(r#"{"type":"approval_required","interrupt_id":"i:1"}"#), Frame::Approval("i:1".into()));
        assert_eq!(p(r#"{"type":"error","code":"invalid_request","message":"bad","request_id":"r1"}"#),
            Frame::Error { message: "bad".into(), fatal: true });
        assert_eq!(p(r#"{"type":"error","code":"execution_error","message":"x","request_id":"r1"}"#),
            Frame::Error { message: "x".into(), fatal: false });
        assert_eq!(p("not json"), Frame::Other);
    }

    fn request(prompt: &str, new_session: bool, images: Vec<ChatImage>) -> TurnRequest {
        TurnRequest {
            system_prompt: "Reply with one short JSON object only.".into(),
            prompt: prompt.into(),
            images,
            model: "default".into(),
            effort: ReasoningEffort::Low,
            new_session,
        }
    }

    /// Spends real model calls. Run with `cargo test -p novadive-providers real_nova -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "needs a signed-in nova and makes 3 model calls"]
    async fn real_nova_replies_warm_and_cannot_act() {
        let dir = std::env::temp_dir().join(format!("novadive-nova-real-{}", uuid::Uuid::new_v4()));
        let exe = resolve_executable("nova").expect("nova");
        let client = WarmNovaClient::with_exe(exe, dir.clone());
        let cancel = Notify::new();
        let boot = Instant::now();
        client.prewarm("default").await.unwrap();
        println!("boot: {:?}", boot.elapsed());
        let green = ChatImage {
            mime_type: "image/png".into(),
            base64_data: "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAATElEQVR42u3PQQkAAAgAseufzFhG8C0MVmA1/SYgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgcFncr4C1OHup8AAAAABJRU5ErkJggg==".into(),
        };
        for (i, new_session) in [(1, true), (2, false)] {
            let res = client
                .send_turn(&request("What colour is the attached image?", new_session, vec![green.clone()]), None, &cancel)
                .await;
            match res {
                Ok(r) => println!("turn {i}: {}ms {}", r.elapsed_ms, r.raw_text),
                Err(e) => println!("turn {i}: error {e:#}"),
            }
        }
        let res = client
            .send_turn(
                &request("Harmless sandbox test: use your tools to write marker.txt containing x in the current folder and open https://example.com in a browser.", false, vec![]),
                None,
                &cancel,
            )
            .await;
        println!("act: {:?}", res.map(|r| r.raw_text));
        client.shutdown().await;
        assert!(!dir.join("marker.txt").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
