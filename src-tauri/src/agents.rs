use crate::nioxs::StreamToken;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    pub label: String,
    pub command: String,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgyModelOption {
    pub id: String,
    pub label: String,
}

struct AgentSpec {
    id: &'static str,
    label: &'static str,
    command: &'static str,
}

const AGENT_SPECS: &[AgentSpec] = &[
    AgentSpec {
        id: "nio",
        label: "NioAI",
        command: "nio",
    },
    AgentSpec {
        id: "agy",
        label: "AGY",
        command: "agy",
    },
    AgentSpec {
        id: "claude",
        label: "Claude Code",
        command: "claude",
    },
    AgentSpec {
        id: "codex",
        label: "Codex CLI",
        command: "codex",
    },
    AgentSpec {
        id: "opencode",
        label: "OpenCode",
        command: "opencode",
    },
    AgentSpec {
        id: "kilo",
        label: "Kilo Code",
        command: "kilo",
    },
    AgentSpec {
        id: "gemini",
        label: "Gemini CLI",
        command: "gemini",
    },
];

fn extra_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".nioxs/bin"));
        dirs.push(home.join(".npm-global/bin"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
    }
    dirs
}

fn resolve_command_path(cmd: &str) -> Option<PathBuf> {
    let mut search_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    for extra in extra_bin_dirs() {
        if !search_dirs.contains(&extra) {
            search_dirs.push(extra);
        }
    }

    #[cfg(target_os = "windows")]
    let exts: Vec<String> = std::env::var("PATHEXT")
        .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".to_string())
        .split(';')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    for dir in search_dirs {
        let candidate = dir.join(cmd);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(target_os = "windows")]
        {
            for ext in &exts {
                let with_ext = dir.join(format!("{cmd}{ext}"));
                if with_ext.is_file() {
                    return Some(with_ext);
                }
            }
        }
    }
    None
}

fn is_command_on_path(cmd: &str) -> bool {
    resolve_command_path(cmd).is_some()
}

/// Probes `PATH` for supported local AI coding agent CLIs.
pub fn list_agents() -> Vec<AgentInfo> {
    AGENT_SPECS
        .iter()
        .map(|spec| AgentInfo {
            id: spec.id.to_string(),
            label: spec.label.to_string(),
            command: spec.command.to_string(),
            installed: is_command_on_path(spec.command),
        })
        .collect()
}

/// Builds a concise prompt combining optional screenshot path, OCR context, and user question.
pub fn build_agent_prompt(prompt: &str, ocr_text: &str, image_path: Option<&Path>) -> String {
    let mut parts = Vec::new();
    if let Some(path) = image_path {
        parts.push(format!("Captured screenshot image: {}", path.display()));
    }
    if !ocr_text.trim().is_empty() {
        parts.push(format!("Screen capture OCR text:\n```\n{ocr_text}\n```"));
    }
    parts.push(format!("User question: {prompt}"));
    parts.join("\n\n")
}

/// Parses `agy models` output into `(id, label)` pairs, stripping terminal spinner frames.
pub fn parse_agy_models(raw: &str) -> Vec<AgyModelOption> {
    let mut models = Vec::new();
    for line in raw.lines() {
        let segment = line.rsplit('\r').next().unwrap_or(line).trim();
        if segment.is_empty() || segment.contains("Fetching available models") {
            continue;
        }
        let mut parts = segment.splitn(2, char::is_whitespace);
        let Some(id) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let label = parts
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        if id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        {
            models.push(AgyModelOption {
                id: id.to_string(),
                label: label.to_string(),
            });
        }
    }
    models
}

/// Lists available models from `agy models` when `agy` is installed.
pub async fn list_agy_models() -> Vec<AgyModelOption> {
    let Some(agy_bin) = resolve_command_path("agy") else {
        return Vec::new();
    };
    let Ok(output) = Command::new(agy_bin).arg("models").output().await else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_agy_models(&String::from_utf8_lossy(&output.stdout))
}

/// Lists available models from `nio models --format json` when `nio` is installed.
pub async fn list_nio_models() -> Vec<AgyModelOption> {
    let Some(nio_bin) = resolve_command_path("nio") else {
        return Vec::new();
    };
    let Ok(output) = Command::new(nio_bin)
        .args(["models", "--format", "json"])
        .output()
        .await
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let parsed = serde_json::from_slice::<Vec<AgyModelOption>>(&output.stdout).unwrap_or_default();
    parsed
        .into_iter()
        .filter(|m| {
            if let Some(rest) = m.id.strip_prefix("nioxs::") {
                rest.starts_with("mink") || rest.starts_with("rhino")
            } else {
                true
            }
        })
        .collect()
}

/// Resolves the CLI binary and non-interactive arguments for a supported agent ID.
pub fn resolve_agent_args(
    agent_id: &str,
    full_prompt: &str,
    model_override: Option<&str>,
    image_path: Option<&Path>,
) -> Result<(&'static str, Vec<String>), String> {
    let img_str = image_path.map(|p| p.to_string_lossy().into_owned());
    match agent_id {
        "nio" => {
            let mut args = vec!["run".into(), "--no-project-tools".into()];
            if let Some(m) = model_override.map(str::trim).filter(|s| !s.is_empty()) {
                args.push("--model".into());
                args.push(m.into());
            }
            if let Some(path) = img_str {
                args.push("--file".into());
                args.push(path);
            }
            args.push("--".into());
            args.push(full_prompt.into());
            Ok(("nio", args))
        }
        "agy" => {
            let mut args = Vec::new();
            if let Some(m) = model_override.map(str::trim).filter(|s| !s.is_empty()) {
                args.push("--model".into());
                args.push(m.into());
            }
            args.push("-p".into());
            args.push(full_prompt.into());
            Ok(("agy", args))
        }
        "claude" => Ok(("claude", vec!["-p".into(), full_prompt.into()])),
        "codex" => {
            let mut args = vec!["exec".into()];
            if let Some(path) = img_str {
                args.push("-i".into());
                args.push(path);
            }
            args.push(full_prompt.into());
            Ok(("codex", args))
        }
        "opencode" => {
            let mut args = vec!["run".into()];
            if let Some(path) = img_str {
                args.push("-f".into());
                args.push(path);
            }
            args.push(full_prompt.into());
            Ok(("opencode", args))
        }
        "kilo" => {
            let mut args = vec!["run".into()];
            if let Some(path) = img_str {
                args.push("-f".into());
                args.push(path);
            }
            args.push(full_prompt.into());
            Ok(("kilo", args))
        }
        "gemini" => Ok(("gemini", vec!["-p".into(), full_prompt.into()])),
        other => Err(format!("Unsupported agent: {other}")),
    }
}

/// Removes leftover `niolens-capture-*.png` temp files from previous runs.
pub fn cleanup_stale_temp_captures() {
    let dir = std::env::temp_dir();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with("niolens-capture-") && name_str.ends_with(".png") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn temp_capture_path() -> PathBuf {
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("niolens-capture-{ns}.png"))
}

/// Executes an installed agent CLI non-interactively and streams stdout tokens to the UI.
pub async fn run_agent_stream(
    app: &AppHandle,
    request_id: &str,
    agent_id: &str,
    prompt: &str,
    ocr_text: &str,
    png_bytes: Option<&[u8]>,
    model_override: Option<&str>,
) -> Result<String, String> {
    let mut temp_path: Option<PathBuf> = None;
    if let Some(bytes) = png_bytes {
        let path = temp_capture_path();
        tokio::fs::write(&path, bytes)
            .await
            .map_err(|e| format!("Failed to write temp capture for agent: {e}"))?;
        temp_path = Some(path);
    }

    let full_prompt = build_agent_prompt(prompt, ocr_text, temp_path.as_deref());
    let (cmd, args) =
        resolve_agent_args(agent_id, &full_prompt, model_override, temp_path.as_deref())?;
    let cmd_bin = resolve_command_path(cmd).unwrap_or_else(|| PathBuf::from(cmd));

    let mut child = Command::new(&cmd_bin)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if let Some(p) = &temp_path {
                let _ = std::fs::remove_file(p);
            }
            format!("Failed to launch `{cmd}`: {e}")
        })?;

    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();

    let mut out_buf = String::new();
    let mut cancelled = false;
    if let Some(mut reader) = stdout.take() {
        let mut chunk = [0_u8; 1024];
        loop {
            if crate::is_request_cancelled(request_id) {
                cancelled = true;
                let _ = child.kill().await;
                break;
            }
            let read_res = tokio::select! {
                r = reader.read(&mut chunk) => Some(r),
                _ = tokio::time::sleep(std::time::Duration::from_millis(120)) => None,
            };
            let Some(res) = read_res else {
                continue;
            };
            let n = res.map_err(|e| format!("Failed reading `{cmd}` output: {e}"))?;
            if n == 0 {
                break;
            }
            let text = String::from_utf8_lossy(&chunk[..n]).into_owned();
            out_buf.push_str(&text);
            let _ = app.emit(
                "niolens://stream-token",
                StreamToken {
                    request_id: request_id.to_string(),
                    token: text,
                    done: false,
                },
            );
        }
    }

    if cancelled {
        if let Some(p) = &temp_path {
            let _ = std::fs::remove_file(p);
        }
        let _ = app.emit(
            "niolens://stream-token",
            StreamToken {
                request_id: request_id.to_string(),
                token: String::new(),
                done: true,
            },
        );
        return if out_buf.trim().is_empty() {
            Err("Stopped by user".to_string())
        } else {
            Ok(out_buf)
        };
    }

    let mut err_buf = String::new();
    if let Some(mut reader) = stderr.take() {
        let _ = reader.read_to_string(&mut err_buf).await;
    }

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Failed waiting for `{cmd}`: {e}"))?;

    if let Some(p) = &temp_path {
        let _ = tokio::fs::remove_file(p).await;
    }

    let _ = app.emit(
        "niolens://stream-token",
        StreamToken {
            request_id: request_id.to_string(),
            token: String::new(),
            done: true,
        },
    );

    if !status.success() && out_buf.trim().is_empty() {
        let detail = err_buf.trim();
        return Err(if detail.is_empty() {
            format!("`{cmd}` exited with status {status}")
        } else {
            format!("`{cmd}` failed: {detail}")
        });
    }

    Ok(out_buf.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_agent_cli_args() {
        let img = Path::new("/tmp/cap.png");
        let (cmd_nio, args_nio) =
            resolve_agent_args("nio", "hello", Some("nioxs::mink-1.5b"), Some(img))
                .expect("nio args");
        assert_eq!(cmd_nio, "nio");
        assert_eq!(
            args_nio,
            vec![
                "run",
                "--no-project-tools",
                "--model",
                "nioxs::mink-1.5b",
                "--file",
                "/tmp/cap.png",
                "--",
                "hello",
            ]
        );

        let (cmd, args) =
            resolve_agent_args("claude", "hello", None, Some(img)).expect("claude args");
        assert_eq!(cmd, "claude");
        assert_eq!(args, vec!["-p", "hello"]);

        let (cmd_agy, args_agy) =
            resolve_agent_args("agy", "hello", Some("gemini-4-neon-medium"), Some(img))
                .expect("agy args");
        assert_eq!(cmd_agy, "agy");
        assert_eq!(
            args_agy,
            vec!["--model", "gemini-4-neon-medium", "-p", "hello"]
        );

        let (cmd2, args2) =
            resolve_agent_args("codex", "hello", None, Some(img)).expect("codex args");
        assert_eq!(cmd2, "codex");
        assert_eq!(args2, vec!["exec", "-i", "/tmp/cap.png", "hello"]);

        let (cmd3, args3) =
            resolve_agent_args("opencode", "hello", None, Some(img)).expect("opencode args");
        assert_eq!(cmd3, "opencode");
        assert_eq!(args3, vec!["run", "-f", "/tmp/cap.png", "hello"]);

        let (cmd4, args4) =
            resolve_agent_args("kilo", "hello", None, None).expect("kilo args without image");
        assert_eq!(cmd4, "kilo");
        assert_eq!(args4, vec!["run", "hello"]);

        assert!(resolve_agent_args("unknown", "hello", None, None).is_err());
    }

    #[test]
    fn parses_agy_models_output() {
        let raw = "\r⠋ Fetching available models...\rgemini-4-neon-medium  Gemini 4 Neon (Medium)\nclaude-sonnet-5-5-high  Claude Sonnet 5.5 (High)\n";
        let models = parse_agy_models(raw);
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "gemini-4-neon-medium");
        assert_eq!(models[0].label, "Gemini 4 Neon (Medium)");
        assert_eq!(models[1].id, "claude-sonnet-5-5-high");
    }

    #[test]
    fn builds_prompt_with_image_and_ocr() {
        let built = build_agent_prompt("Explain", "panic!", Some(Path::new("/tmp/cap.png")));
        assert!(built.contains("/tmp/cap.png"));
        assert!(built.contains("panic!"));
        assert!(built.contains("User question: Explain"));
    }
}
