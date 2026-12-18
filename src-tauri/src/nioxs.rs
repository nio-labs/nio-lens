use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::process::{Child, Command};

pub const DEFAULT_HF_ENDPOINT: &str = "https://huggingface.co";
pub const HF_MODEL_REPO: &str = "monynith/nio-xs-models";

pub const MINK_S_FILENAME: &str = "mink-scout-0.5b-q4_k_m.gguf";
pub const ORCA_TOKENIZER_FILENAME: &str = "orca-tokenizer.json";
pub const ORCA_TOKENIZER_URL: &str =
    "https://github.com/nio-labs/nio-xs-models/releases/download/v0.6.0/orca-tokenizer.json";
pub const MINK_SCOUT_FILENAME: &str = "mink-scout-0.5b-q4_k_m.gguf";
pub const MINK_BUILDER_FILENAME: &str = "mink-builder-1.5b-q4_k_m.gguf";

const MINK_LORAS: &[&str] = &["mink-lora-python-async.gguf", "mink-lora-rust.gguf"];

/// Resolves the HuggingFace endpoint from explicit override, `HF_ENDPOINT` env var, or default.
pub fn resolve_hf_endpoint(override_url: Option<&str>) -> String {
    let raw = override_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("HF_ENDPOINT")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| DEFAULT_HF_ENDPOINT.to_string());
    raw.trim_end_matches('/').to_string()
}

fn hf_model_url(endpoint: &str, filename: &str) -> String {
    format!(
        "{}/{}/resolve/main/{filename}",
        endpoint.trim_end_matches('/'),
        HF_MODEL_REPO
    )
}

pub const NIOXS_GATEWAY_URL: &str = "http://127.0.0.1:7460/v1/chat/completions";
pub const NIOXS_ADDR: &str = "127.0.0.1:7460";

/// Tracks a NioXS gateway process spawned by NioLens so it can be reaped when idle.
#[derive(Default)]
pub struct ManagedNioxsState {
    pub child: Mutex<Option<Child>>,
    pub last_used_ms: AtomicU64,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn find_nioxs_binary() -> Option<PathBuf> {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(if cfg!(windows) { "nioxs.exe" } else { "nioxs" });
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)?;
    let bin_name = if cfg!(windows) { "nioxs.exe" } else { "nioxs" };
    [
        home.join(".nioxs").join("bin").join(bin_name),
        home.join(".cargo").join("bin").join(bin_name),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

pub fn nioxs_release_asset_name(os: &str, arch: &str) -> Result<&'static str, String> {
    match (os, arch) {
        ("linux", "x86_64") => Ok("nioxs-linux-amd64"),
        ("linux", "aarch64") => Ok("nioxs-linux-arm64"),
        ("macos", "x86_64") => Ok("nioxs-darwin-amd64"),
        ("macos", "aarch64") => Ok("nioxs-darwin-arm64"),
        ("windows", "x86_64") => Ok("nioxs-windows-amd64.exe"),
        ("windows", "aarch64") => Ok("nioxs-windows-arm64.exe"),
        _ => Err(format!(
            "Unsupported platform for auto-installing nioxs: {os}/{arch}"
        )),
    }
}

fn nioxs_install_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let bin_name = if cfg!(windows) { "nioxs.exe" } else { "nioxs" };
    home.join(".nioxs").join("bin").join(bin_name)
}

/// Ensures `nioxs` is installed locally, downloading the latest release binary if missing.
pub async fn ensure_nioxs_installed() -> Result<PathBuf, String> {
    if let Some(existing) = find_nioxs_binary() {
        return Ok(existing);
    }

    let asset = nioxs_release_asset_name(std::env::consts::OS, std::env::consts::ARCH)?;
    let url = format!("https://github.com/nio-labs/nio-xs/releases/latest/download/{asset}");
    let dest = nioxs_install_path();
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }

    let client = reqwest::Client::builder()
        .user_agent(concat!("nio-lens/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Failed to download `nioxs` from {url}: {e:#}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Failed to download `nioxs`: HTTP {}",
            resp.status()
        ));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read `nioxs` binary: {e}"))?;
    let tmp = dest.with_extension("part");
    tokio::fs::write(&tmp, &bytes)
        .await
        .map_err(|e| format!("Failed to write `nioxs`: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&tmp, perms)
            .map_err(|e| format!("Failed to chmod `nioxs`: {e}"))?;
    }

    tokio::fs::rename(&tmp, &dest)
        .await
        .map_err(|e| format!("Failed to finalize `nioxs`: {e}"))?;

    Ok(dest)
}

/// Ensures the local `nioxs` gateway is listening on `127.0.0.1:7460`, auto-installing and auto-spawning if needed.
pub async fn ensure_nioxs_running(
    managed: &ManagedNioxsState,
    compute_device: &str,
) -> Result<(), String> {
    managed.last_used_ms.store(now_ms(), Ordering::Relaxed);

    if TcpStream::connect(NIOXS_ADDR).await.is_ok() {
        return Ok(());
    }

    let bin = ensure_nioxs_installed().await?;
    let device_arg = match compute_device.trim().to_ascii_lowercase().as_str() {
        "cpu" => "cpu",
        "gpu" => "gpu",
        _ => "auto",
    };

    {
        let mut guard = managed
            .child
            .lock()
            .map_err(|_| "Managed NioXS lock poisoned".to_string())?;
        if guard.is_none() {
            let child = Command::new(&bin)
                .args(["serve", "--port", "7460", "--device", device_arg])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| format!("Failed to auto-start `nioxs`: {e}"))?;
            *guard = Some(child);
        }
    }

    for _ in 0..60 {
        if TcpStream::connect(NIOXS_ADDR).await.is_ok() {
            return Ok(());
        }
        if let Ok(mut guard) = managed.child.lock()
            && let Some(child) = guard.as_mut()
            && let Ok(Some(status)) = child.try_wait()
        {
            *guard = None;
            return Err(format!("`nioxs` exited early with status {status}"));
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }

    Err("Auto-started `nioxs`, but 127.0.0.1:7460 did not become ready in time.".to_string())
}

/// Stops any managed `nioxs` child process if it has been idle longer than `idle_minutes`.
pub fn reap_if_idle(managed: &ManagedNioxsState, idle_minutes: u32) {
    let idle_ms = u64::from(idle_minutes.max(1)) * 60_000;
    let last = managed.last_used_ms.load(Ordering::Relaxed);
    if last == 0 || now_ms().saturating_sub(last) < idle_ms {
        return;
    }
    stop_managed_nioxs(managed);
}

/// Terminates any `nioxs` process spawned by NioLens.
pub fn stop_managed_nioxs(managed: &ManagedNioxsState) {
    if let Ok(mut guard) = managed.child.lock()
        && let Some(mut child) = guard.take()
    {
        let _ = child.start_kill();
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub model_id: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamToken {
    pub request_id: String,
    pub token: String,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    pub models_dir: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub mink_s_ready: bool,
    pub mink_ready: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OutgoingMessage {
    pub role: String,
    pub content: String,
}

/// Shared `~/.nioxs/models` directory used by `nio`, `nioxs`, and `NioLens`.
pub fn shared_models_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".nioxs").join("models")
}

fn has_model_file(exact_name: &str, prefix_hint: &str) -> bool {
    let dir = shared_models_dir();
    if dir.join(exact_name).is_file() {
        return true;
    }
    std::fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains(prefix_hint)
        })
}

pub fn is_mink_s_ready() -> bool {
    has_model_file(MINK_S_FILENAME, "mink-s")
}

pub fn is_mink_ready() -> bool {
    has_model_file(MINK_SCOUT_FILENAME, "mink-scout")
        && has_model_file(MINK_BUILDER_FILENAME, "mink-builder")
}

fn count_dir_files(dir: &Path) -> (usize, u64) {
    let mut count = 0usize;
    let mut bytes = 0u64;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.filter_map(Result::ok) {
            if let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                count += 1;
                bytes += meta.len();
            }
        }
    }
    (count, bytes)
}

pub fn model_cache_stats() -> CacheStats {
    let dir = shared_models_dir();
    let (base_count, base_bytes) = count_dir_files(&dir);
    let (lora_count, lora_bytes) = count_dir_files(&dir.join("mink_loras"));

    CacheStats {
        models_dir: dir.to_string_lossy().into_owned(),
        file_count: base_count + lora_count,
        total_bytes: base_bytes + lora_bytes,
        mink_s_ready: is_mink_s_ready(),
        mink_ready: is_mink_ready(),
    }
}

fn artifact_list_for_model(
    model_id: &str,
    endpoint: &str,
) -> Result<Vec<(PathBuf, String)>, String> {
    let dir = shared_models_dir();
    let loras_dir = dir.join("mink_loras");
    let mut artifacts = match model_id {
        "mink-s" => vec![
            (
                dir.join(MINK_S_FILENAME),
                hf_model_url(endpoint, MINK_S_FILENAME),
            ),
            (
                dir.join(ORCA_TOKENIZER_FILENAME),
                ORCA_TOKENIZER_URL.to_string(),
            ),
        ],
        "mink" => vec![
            (
                dir.join(MINK_SCOUT_FILENAME),
                hf_model_url(endpoint, MINK_SCOUT_FILENAME),
            ),
            (
                dir.join(MINK_BUILDER_FILENAME),
                hf_model_url(endpoint, MINK_BUILDER_FILENAME),
            ),
            (
                dir.join(ORCA_TOKENIZER_FILENAME),
                ORCA_TOKENIZER_URL.to_string(),
            ),
        ],
        other => return Err(format!("Unsupported model id: {other}")),
    };

    for lora_file in MINK_LORAS {
        artifacts.push((loras_dir.join(lora_file), hf_model_url(endpoint, lora_file)));
    }

    Ok(artifacts)
}

async fn download_single_artifact(
    app: &AppHandle,
    client: &reqwest::Client,
    model_id: &str,
    target: &Path,
    url: &str,
    optional: bool,
) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }

    if target.is_file() {
        return Ok(());
    }

    let tmp_path = target.with_extension("gguf.part");
    let resp = match client.get(url).send().await {
        Ok(r) => r,
        Err(e) if optional => {
            eprintln!("Optional LoRA download skipped ({url}): {e}");
            return Ok(());
        }
        Err(e) => return Err(format!("Download request failed: {e:#}")),
    };

    if !resp.status().is_success() {
        if optional {
            eprintln!(
                "Optional LoRA download skipped ({url}): HTTP {}",
                resp.status()
            );
            return Ok(());
        }
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let total_bytes = resp.content_length();
    let mut file = tokio::fs::File::create(&tmp_path)
        .await
        .map_err(|e| format!("Failed to create temp file: {e}"))?;

    let mut downloaded_bytes = 0_u64;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Download stream error: {e}"))?;
        file.write_all(&bytes)
            .await
            .map_err(|e| format!("Failed to write model chunk: {e}"))?;
        downloaded_bytes += bytes.len() as u64;

        let _ = app.emit(
            "niolens://download-progress",
            DownloadProgress {
                model_id: model_id.to_string(),
                downloaded_bytes,
                total_bytes,
                done: false,
            },
        );
    }

    file.flush()
        .await
        .map_err(|e| format!("Failed to flush model file: {e}"))?;
    drop(file);

    tokio::fs::rename(&tmp_path, target)
        .await
        .map_err(|e| format!("Failed to finalize model file: {e}"))?;

    Ok(())
}

/// Downloads `mink-s` or `mink` (Scout + Builder) along with `mink_loras` into `~/.nioxs/models`.
pub async fn download_model(
    app: &AppHandle,
    model_id: &str,
    hf_endpoint_override: Option<&str>,
) -> Result<PathBuf, String> {
    let _ = ensure_nioxs_installed().await?;
    let endpoint = resolve_hf_endpoint(hf_endpoint_override);
    let artifacts = artifact_list_for_model(model_id, &endpoint)?;
    let client = reqwest::Client::builder()
        .user_agent(concat!("nio-lens/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;
    let primary_count = if model_id == "mink" { 3 } else { 2 };

    for (idx, (target, url)) in artifacts.iter().enumerate() {
        let is_optional_lora = idx >= primary_count;
        download_single_artifact(app, &client, model_id, target, url, is_optional_lora).await?;
    }

    let _ = app.emit(
        "niolens://download-progress",
        DownloadProgress {
            model_id: model_id.to_string(),
            downloaded_bytes: 0,
            total_bytes: None,
            done: true,
        },
    );

    Ok(artifacts[0].0.clone())
}

#[derive(Deserialize)]
struct SseDelta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct SseChoice {
    delta: Option<SseDelta>,
}

#[derive(Deserialize)]
struct SseChunk {
    choices: Option<Vec<SseChoice>>,
}

/// Parses a single `data: ...` SSE line from an OpenAI-compatible stream.
pub fn parse_sse_token(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let payload = trimmed.strip_prefix("data:")?.trim();
    if payload.is_empty() || payload == "[DONE]" {
        return None;
    }
    let parsed: SseChunk = serde_json::from_str(payload).ok()?;
    parsed
        .choices?
        .into_iter()
        .next()?
        .delta?
        .content
        .filter(|s| !s.is_empty())
}

#[derive(Debug, Clone)]
pub struct StreamOutput {
    pub text: String,
    pub token_count: usize,
}

/// Streams a multi-turn conversation to the local `nio-xs` gateway (`mink-s` or `mink`).
pub async fn chat_stream(
    app: &AppHandle,
    request_id: &str,
    model: &str,
    messages: Vec<OutgoingMessage>,
    timeout_secs: u32,
) -> Result<StreamOutput, String> {
    let effective_model = if model == "mink" { "mink" } else { "mink-s" };
    let system_prompt = if effective_model == "mink" {
        "You are Mink, the local AI assistant inside NioLens (by Nio Labs) with Web Scout. Give concise, accurate answers and use web search/fetch when live or general knowledge is needed."
    } else {
        "You are Mink, the local AI assistant inside NioLens (by Nio Labs). Give concise, accurate answers."
    };

    let mut payload_messages = Vec::with_capacity(messages.len() + 1);
    payload_messages.push(OutgoingMessage {
        role: "system".to_string(),
        content: system_prompt.to_string(),
    });
    payload_messages.extend(messages);

    let body = serde_json::json!({
        "model": effective_model,
        "stream": true,
        "temperature": 0.2,
        "messages": payload_messages,
    });

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(u64::from(timeout_secs.clamp(30, 600))))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;
    let resp = client
        .post(NIOXS_GATEWAY_URL)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Could not reach local NioXS gateway (127.0.0.1:7460): {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let err_body = resp.text().await.unwrap_or_default();
        let detail = err_body.trim();
        return Err(if detail.is_empty() {
            format!("NioXS returned HTTP {status}")
        } else {
            format!("NioXS HTTP {status}: {detail}")
        });
    }

    let mut full = String::new();
    let mut token_count = 0usize;
    let mut buffer = String::new();
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        if crate::is_request_cancelled(request_id) {
            break;
        }
        let bytes = match chunk {
            Ok(b) => b,
            Err(e) => {
                if !full.trim().is_empty() {
                    break;
                }
                return Err(format!("Stream read error: {e:#}"));
            }
        };
        buffer.push_str(&String::from_utf8_lossy(&bytes));

        while let Some(idx) = buffer.find('\n') {
            let line = buffer[..idx].to_string();
            buffer.drain(..=idx);
            if let Some(token) = parse_sse_token(&line) {
                full.push_str(&token);
                token_count += 1;
                let _ = app.emit(
                    "niolens://stream-token",
                    StreamToken {
                        request_id: request_id.to_string(),
                        token,
                        done: false,
                    },
                );
            }
        }
    }

    let _ = app.emit(
        "niolens://stream-token",
        StreamToken {
            request_id: request_id.to_string(),
            token: String::new(),
            done: true,
        },
    );

    Ok(StreamOutput {
        text: full,
        token_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openai_sse_delta() {
        let line = r#"data: {"choices":[{"delta":{"content":"Hello"}}]}"#;
        assert_eq!(parse_sse_token(line).as_deref(), Some("Hello"));
        assert_eq!(parse_sse_token("data: [DONE]"), None);
    }

    #[test]
    fn mink_downloads_both_pods_and_loras() {
        let mink_s =
            artifact_list_for_model("mink-s", DEFAULT_HF_ENDPOINT).expect("mink-s artifacts");
        assert_eq!(mink_s.len(), 4);
        let mink =
            artifact_list_for_model("mink", "https://mirror.local/").expect("mink artifacts");
        assert_eq!(mink.len(), 5);
        assert!(
            mink[0]
                .1
                .starts_with("https://mirror.local/monynith/nio-xs-models/")
        );
    }

    #[test]
    fn resolves_hf_endpoint_override() {
        assert_eq!(
            resolve_hf_endpoint(Some("http://127.0.0.1:8080/")),
            "http://127.0.0.1:8080"
        );
    }

    #[test]
    fn resolves_nioxs_release_assets() {
        assert_eq!(
            nioxs_release_asset_name("linux", "x86_64").unwrap(),
            "nioxs-linux-amd64"
        );
        assert_eq!(
            nioxs_release_asset_name("macos", "aarch64").unwrap(),
            "nioxs-darwin-arm64"
        );
        assert_eq!(
            nioxs_release_asset_name("windows", "x86_64").unwrap(),
            "nioxs-windows-amd64.exe"
        );
        assert!(nioxs_release_asset_name("plan9", "x86_64").is_err());
    }
}
