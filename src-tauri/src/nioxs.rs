use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};
use tokio::io::AsyncWriteExt;

pub const MINK_S_FILENAME: &str = "mink-s-reflex-0.5b-iq3_xxs.gguf";
pub const MINK_S_URL: &str =
    "https://huggingface.co/monynith/nio-xs-models/resolve/main/mink-s-reflex-0.5b-iq3_xxs.gguf";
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

/// Shared `~/.nioxs/models` directory used by `nio`, `nioxs`, and `NioLens`.
pub fn shared_models_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".nioxs").join("models")
}

/// Returns true if the `Mink S` GGUF pod is already present in `~/.nioxs/models`.
pub fn is_mink_s_ready() -> bool {
    let dir = shared_models_dir();
    if dir.join(MINK_S_FILENAME).is_file() {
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
                .contains("mink-s")
        })
}

/// Downloads `Mink S` into `~/.nioxs/models` while emitting `niolens://download-progress`.
pub async fn download_mink_s(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = shared_models_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;

    let target = dir.join(MINK_S_FILENAME);
    if target.is_file() {
        let size = tokio::fs::metadata(&target).await.map(|m| m.len()).ok();
        let _ = app.emit(
            "niolens://download-progress",
            DownloadProgress {
                model_id: "mink-s".to_string(),
                downloaded_bytes: size.unwrap_or(0),
                total_bytes: size,
                done: true,
            },
        );
        return Ok(target);
    }

    let tmp_path = dir.join(format!("{MINK_S_FILENAME}.part"));
    let client = reqwest::Client::new();
    let resp = client
        .get(MINK_S_URL)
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
                model_id: "mink-s".to_string(),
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
            model_id: "mink-s".to_string(),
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

/// Streams a prompt + OCR screen context to the local `nio-xs` gateway using `mink-s`.
pub async fn ask_mink_s_stream(
    app: &AppHandle,
    request_id: &str,
    prompt: &str,
    ocr_text: &str,
) -> Result<String, String> {
    let user_content = if ocr_text.trim().is_empty() {
        prompt.to_string()
    } else {
        format!("Screen capture text (OCR):\n```\n{ocr_text}\n```\n\nQuestion: {prompt}")
    };

    let body = serde_json::json!({
        "model": "mink-s",
        "stream": true,
        "temperature": 0.2,
        "messages": [
            {
                "role": "system",
                "content": "You are NioLens powered by Mink S. Give concise, accurate answers about the captured screen content."
            },
            {
                "role": "user",
                "content": user_content
            }
        ]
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
