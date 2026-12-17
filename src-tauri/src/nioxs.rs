use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

pub const MINK_S_FILENAME: &str = "mink-s-reflex-0.5b-iq3_xxs.gguf";
pub const MINK_S_URL: &str =
    "https://huggingface.co/monynith/nio-xs-models/resolve/main/mink-s-reflex-0.5b-iq3_xxs.gguf";

pub const MINK_SCOUT_FILENAME: &str = "mink-scout-0.5b-q4_k_m.gguf";
pub const MINK_SCOUT_URL: &str =
    "https://huggingface.co/monynith/nio-xs-models/resolve/main/mink-scout-0.5b-q4_k_m.gguf";

pub const NIOXS_GATEWAY_URL: &str = "http://127.0.0.1:7460/v1/chat/completions";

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
}

pub fn model_cache_stats() -> CacheStats {
    let dir = shared_models_dir();
    let mut file_count = 0usize;
    let mut total_bytes = 0u64;

    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.filter_map(Result::ok) {
            if let Ok(meta) = entry.metadata()
                && meta.is_file()
            {
                file_count += 1;
                total_bytes += meta.len();
            }
        }
    }

    CacheStats {
        models_dir: dir.to_string_lossy().into_owned(),
        file_count,
        total_bytes,
        mink_s_ready: is_mink_s_ready(),
        mink_ready: is_mink_ready(),
    }
}

fn model_spec(model_id: &str) -> Result<(&'static str, &'static str, &'static str), String> {
    match model_id {
        "mink-s" => Ok(("mink-s", MINK_S_FILENAME, MINK_S_URL)),
        "mink" => Ok(("mink", MINK_SCOUT_FILENAME, MINK_SCOUT_URL)),
        other => Err(format!("Unsupported model id: {other}")),
    }
}

/// Downloads `mink-s` or `mink` into `~/.nioxs/models` while emitting `niolens://download-progress`.
pub async fn download_model(app: &AppHandle, model_id: &str) -> Result<PathBuf, String> {
    let (id, filename, url) = model_spec(model_id)?;
    let dir = shared_models_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;

    let target = dir.join(filename);
    if target.is_file() {
        let size = tokio::fs::metadata(&target).await.map(|m| m.len()).ok();
        let _ = app.emit(
            "niolens://download-progress",
            DownloadProgress {
                model_id: id.to_string(),
                downloaded_bytes: size.unwrap_or(0),
                total_bytes: size,
                done: true,
            },
        );
        return Ok(target);
    }

    let tmp_path = dir.join(format!("{filename}.part"));
    let client = reqwest::Client::new();
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Download request failed: {e}"))?;

    if !resp.status().is_success() {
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
                model_id: id.to_string(),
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

    tokio::fs::rename(&tmp_path, &target)
        .await
        .map_err(|e| format!("Failed to finalize model file: {e}"))?;

    let _ = app.emit(
        "niolens://download-progress",
        DownloadProgress {
            model_id: id.to_string(),
            downloaded_bytes,
            total_bytes,
            done: true,
        },
    );

    Ok(target)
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

/// Streams a multi-turn conversation to the local `nio-xs` gateway (`mink-s` or `mink` Web Scout).
pub async fn chat_stream(
    app: &AppHandle,
    request_id: &str,
    model: &str,
    messages: Vec<OutgoingMessage>,
) -> Result<String, String> {
    let effective_model = if model == "mink" { "mink" } else { "mink-s" };
    let system_prompt = if effective_model == "mink" {
        "You are NioLens powered by Mink (with Web Scout). Give concise, accurate answers and use web search/fetch when live or general knowledge is needed."
    } else {
        "You are NioLens powered by Mink S. Give concise, accurate answers about the captured screen content."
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

    let client = reqwest::Client::new();
    let resp = client
        .post(NIOXS_GATEWAY_URL)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Could not reach local NioXS gateway (127.0.0.1:7460): {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("NioXS returned HTTP {}", resp.status()));
    }

    let mut full = String::new();
    let mut buffer = String::new();
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Stream read error: {e}"))?;
        buffer.push_str(&String::from_utf8_lossy(&bytes));

        while let Some(idx) = buffer.find('\n') {
            let line = buffer[..idx].to_string();
            buffer.drain(..=idx);
            if let Some(token) = parse_sse_token(&line) {
                full.push_str(&token);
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

    Ok(full)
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
}
