mod agents;
mod capture;
mod nioxs;
mod ocr;
mod storage;
mod watcher;

use agents::{AgentInfo, AgyModelOption};
use capture::{
    CaptureDiagnostics, CropRect, FreezeFramePayload, FreezeFrameState, capture_monitor_near,
    copy_image_to_clipboard, copy_text_to_clipboard, crop_region, describe_image_visuals,
    encode_png, get_capture_diagnostics as probe_capture_diagnostics,
    open_privacy_settings as launch_privacy_settings, sample_test_frame, to_data_url,
};
use nioxs::{CacheStats, ManagedNioxsState, OutgoingMessage};
use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};
use storage::{ChatMessage, LensSettings, SessionSummary, StorageState, default_db_path};
use tauri::{
    AppHandle, Emitter, Manager, State,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use watcher::{WatchAlert, WatchConfig, WatchStatus, WatcherState};

struct ActiveHotkeyState {
    shortcut: Mutex<Shortcut>,
}

static CANCELLED_REQUESTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(crate) fn is_request_cancelled(request_id: &str) -> bool {
    CANCELLED_REQUESTS
        .lock()
        .map(|list| list.iter().any(|id| id == request_id))
        .unwrap_or(false)
}

#[tauri::command]
fn cancel_stream(request_id: String) {
    if let Ok(mut list) = CANCELLED_REQUESTS.lock()
        && !list.iter().any(|id| id == &request_id)
    {
        list.push(request_id);
        if list.len() > 32 {
            list.remove(0);
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemHealth {
    nioxs_running: bool,
    ocr_ready: bool,
    db_bytes: u64,
}

#[tauri::command]
fn get_system_health() -> SystemHealth {
    let nioxs_running = std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], 7460)),
        Duration::from_millis(80),
    )
    .is_ok();
    let ocr_ready = std::process::Command::new("tesseract")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let db_bytes = std::fs::metadata(default_db_path())
        .map(|m| m.len())
        .unwrap_or(0);
    SystemHealth {
        nioxs_running,
        ocr_ready,
        db_bytes,
    }
}

#[tauri::command]
fn vacuum_database(storage: State<'_, StorageState>) -> Result<u64, String> {
    storage.vacuum()?;
    Ok(std::fs::metadata(default_db_path())
        .map(|m| m.len())
        .unwrap_or(0))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppStatus {
    version: String,
    cache: CacheStats,
    settings: LensSettings,
    agents: Vec<AgentInfo>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PinPayload {
    title: String,
    content: String,
    model: String,
    loading: bool,
    request_id: Option<String>,
    session_id: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateInfo {
    current_version: String,
    latest_version: String,
    has_update: bool,
    release_url: String,
}

fn parse_semver(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches('v');
    let mut parts = clean.split('.').map(|s| {
        s.split('-')
            .next()
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(0)
    });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AskResult {
    session_id: String,
    answer: String,
    ocr_text: String,
}

fn parse_shortcut_label(label: &str) -> Result<Shortcut, String> {
    match label {
        "Ctrl+Shift+L" => Ok(Shortcut::new(
            Some(Modifiers::CONTROL | Modifiers::SHIFT),
            Code::KeyL,
        )),
        "Alt+Shift+Space" => Ok(Shortcut::new(
            Some(Modifiers::ALT | Modifiers::SHIFT),
            Code::Space,
        )),
        "Ctrl+Shift+Space" => Ok(Shortcut::new(
            Some(Modifiers::CONTROL | Modifiers::SHIFT),
            Code::Space,
        )),
        "Ctrl+Alt+L" => Ok(Shortcut::new(
            Some(Modifiers::CONTROL | Modifiers::ALT),
            Code::KeyL,
        )),
        other => Err(format!("Unsupported hotkey preset: {other}")),
    }
}

fn show_overlay_with_frame(
    app: &AppHandle,
    frame: image::RgbaImage,
    is_sample: bool,
) -> Result<(), String> {
    let t0 = std::time::Instant::now();
    let w = frame.width();
    let h = frame.height();
    let data_url = to_data_url(&frame)?;
    let enc_ms = t0.elapsed().as_millis();
    let payload = FreezeFramePayload {
        width: w,
        height: h,
        data_url: data_url.clone(),
        is_sample,
    };
    eprintln!(
        "[niolens] overlay frame {}x{} sample={} encode={}ms url_len={}",
        w,
        h,
        is_sample,
        enc_ms,
        data_url.len()
    );

    {
        let state = app.state::<FreezeFrameState>();
        let mut guard = state
            .frame
            .lock()
            .map_err(|_| "Freeze-frame lock poisoned".to_string())?;
        *guard = Some(frame);
    }

    if let Some(overlay) = app.get_webview_window("overlay") {
        overlay
            .show()
            .map_err(|e| format!("Failed to show overlay: {e}"))?;
        let _ = overlay.set_focus();
        let _ = overlay.emit("niolens://freeze-frame", payload);
    }

    Ok(())
}

fn trigger_capture_overlay(app: &AppHandle) -> Result<(), String> {
    let t0 = std::time::Instant::now();
    let cursor = app
        .cursor_position()
        .ok()
        .map(|p| (p.x.round() as i32, p.y.round() as i32));
    let (frame, is_sample) = match capture_monitor_near(cursor) {
        Ok(img) => (img, false),
        Err(err) => {
            eprintln!("[niolens] capture_monitor_near err={err}");
            (sample_test_frame(), true)
        }
    };
    eprintln!(
        "[niolens] capture_monitor_near took {}ms",
        t0.elapsed().as_millis()
    );
    show_overlay_with_frame(app, frame, is_sample)
}

#[tauri::command]
async fn open_image_in_overlay(app: AppHandle) -> Result<bool, String> {
    let picked = tokio::task::spawn_blocking({
        let app = app.clone();
        move || {
            use tauri_plugin_dialog::DialogExt;
            app.dialog()
                .file()
                .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                .blocking_pick_file()
        }
    })
    .await
    .map_err(|e| format!("File picker failed: {e}"))?;

    let Some(file_path) = picked else {
        return Ok(false);
    };
    let path = file_path
        .into_path()
        .map_err(|e| format!("Invalid image path: {e}"))?;
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    let dyn_img = image::load_from_memory(&bytes).map_err(|e| format!("Unsupported image: {e}"))?;
    show_overlay_with_frame(&app, dyn_img.to_rgba8(), false)?;
    Ok(true)
}

#[tauri::command]
fn load_image_bytes_in_overlay(app: AppHandle, bytes: Vec<u8>) -> Result<(), String> {
    let dyn_img =
        image::load_from_memory(&bytes).map_err(|e| format!("Unsupported image bytes: {e}"))?;
    show_overlay_with_frame(&app, dyn_img.to_rgba8(), false)
}

#[tauri::command]
fn niolens_status(storage: State<'_, StorageState>) -> Result<AppStatus, String> {
    let settings = storage.get_settings()?;
    Ok(AppStatus {
        version: env!("CARGO_PKG_VERSION").to_string(),
        cache: nioxs::model_cache_stats(),
        settings,
        agents: agents::list_agents(),
    })
}

#[tauri::command]
fn list_agents() -> Vec<AgentInfo> {
    agents::list_agents()
}

#[tauri::command]
async fn list_agy_models() -> Vec<AgyModelOption> {
    agents::list_agy_models().await
}

#[tauri::command]
async fn list_nio_models() -> Vec<AgyModelOption> {
    agents::list_nio_models().await
}

#[tauri::command]
fn get_capture_diagnostics() -> CaptureDiagnostics {
    probe_capture_diagnostics()
}

#[tauri::command]
fn open_privacy_settings() -> Result<(), String> {
    launch_privacy_settings()
}

#[tauri::command]
async fn check_for_update() -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))?;

    let resp = client
        .get("https://api.github.com/repos/nio-labs/nio-lens/releases/latest")
        .header("User-Agent", format!("NioLens/{current}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Update check failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub Releases returned HTTP {}", resp.status()));
    }

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse release metadata: {e}"))?;
    let tag = body["tag_name"].as_str().unwrap_or(&current);
    let latest = tag.trim_start_matches('v').to_string();
    let release_url = body["html_url"]
        .as_str()
        .unwrap_or("https://github.com/nio-labs/nio-lens/releases/latest")
        .to_string();

    Ok(UpdateInfo {
        has_update: parse_semver(&latest) > parse_semver(&current),
        current_version: current,
        latest_version: latest,
        release_url,
    })
}

static RESTORE_MAIN_ON_CANCEL: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static FLOATING_PILL_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
async fn start_capture(app: AppHandle) -> Result<(), String> {
    if let Some(main_win) = app.get_webview_window("main")
        && main_win.is_visible().unwrap_or(false)
    {
        RESTORE_MAIN_ON_CANCEL.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = main_win.hide();
        tokio::time::sleep(std::time::Duration::from_millis(220)).await;
    }
    trigger_capture_overlay(&app)
}

#[tauri::command]
fn get_freeze_frame(
    state: State<'_, FreezeFrameState>,
) -> Result<Option<FreezeFramePayload>, String> {
    let guard = state
        .frame
        .lock()
        .map_err(|_| "Freeze-frame lock poisoned".to_string())?;
    let Some(frame) = guard.as_ref() else {
        return Ok(None);
    };
    Ok(Some(FreezeFramePayload {
        width: frame.width(),
        height: frame.height(),
        data_url: to_data_url(frame)?,
        is_sample: false,
    }))
}

#[tauri::command]
fn cancel_capture(app: AppHandle, state: State<'_, FreezeFrameState>) -> Result<(), String> {
    if let Ok(mut guard) = state.frame.lock() {
        *guard = None;
    }
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.hide();
    }
    if RESTORE_MAIN_ON_CANCEL.swap(false, std::sync::atomic::Ordering::SeqCst)
        && let Some(main_win) = app.get_webview_window("main")
    {
        let _ = main_win.unminimize();
        let _ = main_win.show();
        let _ = main_win.set_focus();
    }
    Ok(())
}

fn get_cropped_frame(
    state: &State<'_, FreezeFrameState>,
    rect: CropRect,
) -> Result<image::RgbaImage, String> {
    let guard = state
        .frame
        .lock()
        .map_err(|_| "Freeze-frame lock poisoned".to_string())?;
    let frame = guard
        .as_ref()
        .ok_or_else(|| "No active freeze-frame".to_string())?;
    crop_region(frame, rect)
}

#[tauri::command]
fn copy_selection_image(state: State<'_, FreezeFrameState>, rect: CropRect) -> Result<(), String> {
    let cropped = get_cropped_frame(&state, rect)?;
    copy_image_to_clipboard(&cropped)
}

#[tauri::command]
async fn save_selection_image(
    app: AppHandle,
    state: State<'_, FreezeFrameState>,
    rect: CropRect,
) -> Result<Option<String>, String> {
    let png = {
        let cropped = get_cropped_frame(&state, rect)?;
        encode_png(&cropped)?
    };
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let default_name = format!("niolens-{ms}.png");

    let picked = tokio::task::spawn_blocking(move || {
        use tauri_plugin_dialog::DialogExt;
        app.dialog()
            .file()
            .set_file_name(&default_name)
            .add_filter("PNG Image", &["png"])
            .blocking_save_file()
    })
    .await
    .map_err(|e| format!("Save dialog failed: {e}"))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };

    let path = file_path
        .into_path()
        .map_err(|e| format!("Invalid save path: {e}"))?;
    tokio::fs::write(&path, png)
        .await
        .map_err(|e| format!("Failed to save {}: {e}", path.display()))?;

    Ok(Some(path.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn ocr_selection(
    state: State<'_, FreezeFrameState>,
    rect: CropRect,
    copy_to_clipboard: bool,
) -> Result<String, String> {
    let png = {
        let cropped = get_cropped_frame(&state, rect)?;
        encode_png(&cropped)?
    };
    let text = ocr::extract_text_from_png(&png).await?;
    if copy_to_clipboard && !text.is_empty() {
        copy_text_to_clipboard(&text)?;
    }
    Ok(text)
}

#[tauri::command]
async fn start_nioxs(
    storage: State<'_, StorageState>,
    managed_nioxs: State<'_, ManagedNioxsState>,
) -> Result<(), String> {
    let device = storage
        .get_settings()
        .map(|s| s.compute_device)
        .unwrap_or_else(|_| "auto".to_string());
    nioxs::ensure_nioxs_running(&managed_nioxs, &device).await
}

#[tauri::command]
async fn restart_nioxs(
    storage: State<'_, StorageState>,
    managed_nioxs: State<'_, ManagedNioxsState>,
) -> Result<(), String> {
    nioxs::stop_managed_nioxs(&managed_nioxs);
    tokio::time::sleep(Duration::from_millis(250)).await;
    let device = storage
        .get_settings()
        .map(|s| s.compute_device)
        .unwrap_or_else(|_| "auto".to_string());
    nioxs::ensure_nioxs_running(&managed_nioxs, &device).await
}

#[tauri::command]
async fn download_mink_s(
    app: AppHandle,
    storage: State<'_, StorageState>,
) -> Result<String, String> {
    let endpoint = storage.get_settings().ok().and_then(|s| s.hf_endpoint);
    let path = nioxs::download_model(&app, "mink-s", endpoint.as_deref()).await?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
async fn download_model(
    app: AppHandle,
    storage: State<'_, StorageState>,
    model_id: String,
) -> Result<String, String> {
    let endpoint = storage.get_settings().ok().and_then(|s| s.hf_endpoint);
    let path = nioxs::download_model(&app, &model_id, endpoint.as_deref()).await?;
    Ok(path.to_string_lossy().into_owned())
}

fn decode_session_image(url: &str) -> Option<image::RgbaImage> {
    use base64::Engine as _;
    let b64 = url
        .strip_prefix("data:image/png;base64,")
        .or_else(|| url.strip_prefix("data:image/jpeg;base64,"))
        .or_else(|| url.strip_prefix("data:image/jpg;base64,"))?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    image::load_from_memory(&bytes).ok().map(|d| d.to_rgba8())
}

#[tauri::command]
fn inspect_session_visuals(
    storage: State<'_, StorageState>,
    session_id: String,
) -> Result<String, String> {
    let session = storage
        .get_session(&session_id)?
        .ok_or_else(|| "Session not found".to_string())?;
    let summary = session
        .image_data_url
        .as_deref()
        .and_then(decode_session_image)
        .map(|img| describe_image_visuals(&img))
        .unwrap_or_default();
    Ok(summary)
}

fn format_model_label(active_model: &str, agent_model: Option<&str>) -> String {
    match active_model {
        "mink-s" => "Mink S".to_string(),
        "mink" => "Mink".to_string(),
        _ => {
            if let Some(agent_id) = active_model.strip_prefix("agent:") {
                let agent_label = match agent_id {
                    "agy" => "AGY",
                    "claude" => "Claude",
                    "codex" => "Codex",
                    "gemini" => "Gemini",
                    "nio" => "Nio",
                    other => other,
                };
                if matches!(agent_id, "agy" | "nio")
                    && let Some(sub) = agent_model.map(str::trim).filter(|s| !s.is_empty())
                {
                    return format!("{agent_label} · {sub}");
                }
                agent_label.to_string()
            } else {
                active_model.to_string()
            }
        }
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn ask_selection(
    app: AppHandle,
    state: State<'_, FreezeFrameState>,
    storage: State<'_, StorageState>,
    managed_nioxs: State<'_, ManagedNioxsState>,
    rect: CropRect,
    prompt: String,
    request_id: String,
    model: Option<String>,
    agent_model: Option<String>,
) -> Result<AskResult, String> {
    let (png, thumb_url, visual_summary) = {
        let cropped = get_cropped_frame(&state, rect)?;
        (
            encode_png(&cropped)?,
            to_data_url(&cropped).ok(),
            describe_image_visuals(&cropped),
        )
    };
    let ocr_res = ocr::extract_text_from_png(&png).await;
    let settings = storage.get_settings()?;

    let selected_model = match model {
        Some(m) if !m.is_empty() => m,
        _ => settings.default_model,
    };
    let effective_agent_model = if selected_model == "agent:agy" {
        agent_model.or(settings.agy_model)
    } else {
        agent_model
    };
    let ocr_text = if selected_model.starts_with("agent:") {
        ocr_res.unwrap_or_default()
    } else {
        ocr_res?
    };

    let started = std::time::Instant::now();
    let mut stream_tokens: Option<usize> = None;
    let answer_res = if let Some(agent_id) = selected_model.strip_prefix("agent:") {
        agents::run_agent_stream(
            &app,
            &request_id,
            agent_id,
            &prompt,
            &ocr_text,
            Some(&png),
            effective_agent_model.as_deref(),
        )
        .await
    } else {
        if selected_model == "mink-s" && !nioxs::is_mink_s_ready() {
            return Err("Mink S is not downloaded yet. Download Mink S first.".to_string());
        }
        if selected_model == "mink" && !nioxs::is_mink_ready() {
            return Err("Mink is not downloaded yet. Download Mink first.".to_string());
        }
        nioxs::ensure_nioxs_running(&managed_nioxs, &settings.compute_device).await?;
        let user_content = if ocr_text.trim().is_empty() {
            format!(
                "[Captured image metadata: {visual_summary}. No text was detected by local OCR.]\n\nQuestion: {prompt}"
            )
        } else {
            format!(
                "[Captured image metadata: {visual_summary}]\nScreen capture text (OCR):\n```\n{ocr_text}\n```\n\nQuestion: {prompt}"
            )
        };

        nioxs::chat_stream(
            &app,
            &request_id,
            &selected_model,
            vec![OutgoingMessage {
                role: "user".to_string(),
                content: user_content,
            }],
            settings.stream_timeout_secs,
        )
        .await
        .map(|out| {
            stream_tokens = Some(out.token_count);
            out.text
        })
    };

    let elapsed_ms = started.elapsed().as_millis() as i64;
    let answer = match answer_res {
        Ok(ans) => ans,
        Err(err) => {
            if FLOATING_PILL_ACTIVE.load(std::sync::atomic::Ordering::SeqCst) {
                if let Some(win) = app.get_webview_window("pin") {
                    let _ = win.set_size(tauri::LogicalSize::new(440.0, 340.0));
                }
                let _ = app.emit(
                    "niolens://pin-payload",
                    PinPayload {
                        title: prompt.chars().take(48).collect(),
                        content: String::new(),
                        model: selected_model.clone(),
                        loading: false,
                        request_id: Some(request_id),
                        session_id: None,
                        error: Some(err.clone()),
                    },
                );
            }
            return Err(err);
        }
    };

    let session_id = format!(
        "s-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let title: String = prompt.chars().take(48).collect();
    storage.create_session(
        &session_id,
        &title,
        &selected_model,
        &ocr_text,
        thumb_url.as_deref(),
    )?;
    let model_label = format_model_label(&selected_model, effective_agent_model.as_deref());
    let est_tokens = stream_tokens.unwrap_or_else(|| (answer.chars().count() / 4).max(1));
    let tok_per_sec = if elapsed_ms > 0 && !answer.is_empty() {
        Some((est_tokens as f64) / (elapsed_ms as f64 / 1000.0))
    } else {
        None
    };
    storage.append_message(&session_id, "user", &prompt)?;
    storage.append_message_with_meta(
        &session_id,
        "assistant",
        &answer,
        Some(&model_label),
        Some(elapsed_ms),
        tok_per_sec,
    )?;

    let _ = app.emit("niolens://sessions-updated", ());

    if FLOATING_PILL_ACTIVE.load(std::sync::atomic::Ordering::SeqCst) {
        if let Some(win) = app.get_webview_window("pin") {
            let _ = win.set_size(tauri::LogicalSize::new(440.0, 340.0));
        }
        let _ = app.emit(
            "niolens://pin-payload",
            PinPayload {
                title,
                content: answer.clone(),
                model: selected_model,
                loading: false,
                request_id: Some(request_id),
                session_id: Some(session_id.clone()),
                error: None,
            },
        );
    }

    Ok(AskResult {
        session_id,
        answer,
        ocr_text,
    })
}

#[tauri::command]
fn list_sessions(storage: State<'_, StorageState>) -> Result<Vec<SessionSummary>, String> {
    storage.list_sessions(50)
}

#[tauri::command]
fn create_casual_session(
    app: AppHandle,
    storage: State<'_, StorageState>,
    model: Option<String>,
) -> Result<SessionSummary, String> {
    let settings = storage.get_settings()?;
    let selected_model = match model {
        Some(m) if !m.trim().is_empty() => m,
        _ => settings.default_model,
    };
    let session_id = format!(
        "c-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    storage.create_session(&session_id, "New Chat", &selected_model, "", None)?;
    let _ = app.emit("niolens://sessions-updated", ());
    storage
        .get_session(&session_id)?
        .ok_or_else(|| "Failed to load created chat session".to_string())
}

#[tauri::command]
fn search_sessions(
    storage: State<'_, StorageState>,
    query: String,
) -> Result<Vec<SessionSummary>, String> {
    storage.search_sessions(&query, 50)
}

#[tauri::command]
fn get_session_messages(
    storage: State<'_, StorageState>,
    session_id: String,
) -> Result<Vec<ChatMessage>, String> {
    storage.get_messages(&session_id)
}

#[tauri::command]
fn delete_session(
    app: AppHandle,
    storage: State<'_, StorageState>,
    session_id: String,
) -> Result<(), String> {
    storage.delete_session(&session_id)?;
    let _ = app.emit("niolens://sessions-updated", ());
    Ok(())
}

#[tauri::command]
fn clear_sessions(app: AppHandle, storage: State<'_, StorageState>) -> Result<(), String> {
    storage.clear_all_sessions()?;
    let _ = app.emit("niolens://sessions-updated", ());
    Ok(())
}

#[tauri::command]
fn pin_card(app: AppHandle, title: String, content: String, model: String) -> Result<(), String> {
    let payload = PinPayload {
        title,
        content,
        model,
        loading: false,
        request_id: None,
        session_id: None,
        error: None,
    };
    if let Some(win) = app.get_webview_window("pin") {
        let _ = win.set_size(tauri::LogicalSize::new(440.0, 340.0));
        let _ = win.show();
        let _ = win.set_focus();
    }
    let _ = app.emit("niolens://pin-payload", payload);
    Ok(())
}

#[tauri::command]
fn show_floating_pill(
    app: AppHandle,
    title: String,
    model: String,
    request_id: String,
) -> Result<(), String> {
    FLOATING_PILL_ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.hide();
    }
    let payload = PinPayload {
        title,
        content: String::new(),
        model,
        loading: true,
        request_id: Some(request_id),
        session_id: None,
        error: None,
    };
    if let Some(win) = app.get_webview_window("pin") {
        let _ = win.set_size(tauri::LogicalSize::new(420.0, 52.0));
        let _ = win.show();
        let _ = win.set_focus();
    }
    let _ = app.emit("niolens://pin-payload", payload);
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn update_floating_pill(
    app: AppHandle,
    title: String,
    content: String,
    model: String,
    loading: bool,
    request_id: Option<String>,
    session_id: Option<String>,
    error: Option<String>,
) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("pin") {
        let _ = win.set_size(tauri::LogicalSize::new(440.0, 340.0));
    }
    let payload = PinPayload {
        title,
        content,
        model,
        loading,
        request_id,
        session_id,
        error,
    };
    let _ = app.emit("niolens://pin-payload", payload);
    Ok(())
}

#[tauri::command]
fn open_main_window(app: AppHandle) -> Result<(), String> {
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.unminimize();
        let _ = main_win.show();
        let _ = main_win.set_focus();
    }
    Ok(())
}

#[tauri::command]
fn close_pin_card(app: AppHandle) -> Result<(), String> {
    FLOATING_PILL_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("pin") {
        let _ = win.hide();
    }
    Ok(())
}

#[tauri::command]
fn continue_in_chat(
    app: AppHandle,
    state: State<'_, FreezeFrameState>,
    session_id: String,
) -> Result<(), String> {
    if let Ok(mut guard) = state.frame.lock() {
        *guard = None;
    }
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.hide();
    }
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.unminimize();
        let _ = main_win.show();
        let _ = main_win.set_focus();
        let _ = main_win.emit("niolens://open-session", session_id);
    }
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn send_chat_message(
    app: AppHandle,
    storage: State<'_, StorageState>,
    managed_nioxs: State<'_, ManagedNioxsState>,
    session_id: String,
    prompt: String,
    request_id: String,
    model: Option<String>,
    agent_model: Option<String>,
) -> Result<String, String> {
    let session = storage
        .get_session(&session_id)?
        .ok_or_else(|| "Session not found".to_string())?;
    let history = storage.get_messages(&session_id)?;
    let had_no_history = history.is_empty();
    let settings = storage.get_settings()?;

    let active_model = model.unwrap_or(session.model);
    let effective_agent_model = if active_model == "agent:agy" {
        agent_model.or(settings.agy_model)
    } else {
        agent_model
    };
    let started = std::time::Instant::now();
    let mut stream_tokens: Option<usize> = None;
    let answer = if let Some(agent_id) = active_model.strip_prefix("agent:") {
        let mut transcript = String::new();
        for msg in &history {
            transcript.push_str(&format!("{}: {}\n\n", msg.role, msg.content));
        }
        transcript.push_str(&format!("user: {prompt}"));
        let session_png = session
            .image_data_url
            .as_deref()
            .and_then(decode_session_image)
            .and_then(|img| encode_png(&img).ok());
        agents::run_agent_stream(
            &app,
            &request_id,
            agent_id,
            &transcript,
            &session.ocr_text,
            session_png.as_deref(),
            effective_agent_model.as_deref(),
        )
        .await?
    } else {
        if active_model == "mink-s" && !nioxs::is_mink_s_ready() {
            return Err("Mink S is not downloaded yet. Download Mink S first.".to_string());
        }
        if active_model == "mink" && !nioxs::is_mink_ready() {
            return Err("Mink is not downloaded yet. Download Mink first.".to_string());
        }
        nioxs::ensure_nioxs_running(&managed_nioxs, &settings.compute_device).await?;
        let mut outgoing = Vec::with_capacity(history.len() + 2);
        let visual_summary = session
            .image_data_url
            .as_deref()
            .and_then(decode_session_image)
            .map(|img| describe_image_visuals(&img))
            .filter(|s| !s.is_empty());
        if !session.ocr_text.trim().is_empty() || visual_summary.is_some() {
            let mut ctx = String::new();
            if let Some(vis) = visual_summary {
                ctx.push_str(&format!("[Captured image metadata: {vis}]\n"));
            }
            if !session.ocr_text.trim().is_empty() {
                ctx.push_str(&format!(
                    "Initial screen capture context (OCR):\n```\n{}\n```",
                    session.ocr_text
                ));
            }
            outgoing.push(OutgoingMessage {
                role: "user".to_string(),
                content: ctx,
            });
        }
        for msg in history {
            outgoing.push(OutgoingMessage {
                role: msg.role,
                content: msg.content,
            });
        }
        outgoing.push(OutgoingMessage {
            role: "user".to_string(),
            content: prompt.clone(),
        });

        let out = nioxs::chat_stream(
            &app,
            &request_id,
            &active_model,
            outgoing,
            settings.stream_timeout_secs,
        )
        .await?;
        stream_tokens = Some(out.token_count);
        out.text
    };
    let elapsed_ms = started.elapsed().as_millis() as i64;
    let est_tokens = stream_tokens.unwrap_or_else(|| (answer.chars().count() / 4).max(1));
    let tok_per_sec = if elapsed_ms > 0 && !answer.is_empty() {
        Some((est_tokens as f64) / (elapsed_ms as f64 / 1000.0))
    } else {
        None
    };
    let model_label = format_model_label(&active_model, effective_agent_model.as_deref());
    storage.append_message(&session_id, "user", &prompt)?;
    storage.append_message_with_meta(
        &session_id,
        "assistant",
        &answer,
        Some(&model_label),
        Some(elapsed_ms),
        tok_per_sec,
    )?;
    if had_no_history && session.title == "New Chat" {
        let new_title: String = prompt.trim().chars().take(48).collect();
        if !new_title.is_empty() {
            let _ = storage.update_session_title(&session_id, &new_title);
            let _ = app.emit("niolens://sessions-updated", ());
        }
    }
    Ok(answer)
}

#[tauri::command]
fn get_settings(storage: State<'_, StorageState>) -> Result<LensSettings, String> {
    storage.get_settings()
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    storage: State<'_, StorageState>,
    hotkey_state: State<'_, ActiveHotkeyState>,
    settings: LensSettings,
) -> Result<LensSettings, String> {
    let next_shortcut = parse_shortcut_label(&settings.hotkey)?;
    let mut guard = hotkey_state
        .shortcut
        .lock()
        .map_err(|_| "Hotkey lock poisoned".to_string())?;

    if *guard != next_shortcut {
        let _ = app.global_shortcut().unregister(*guard);
        app.global_shortcut()
            .register(next_shortcut)
            .map_err(|e| format!("Failed to register hotkey {}: {e}", settings.hotkey))?;
        *guard = next_shortcut;
    }

    storage.save_settings(&settings)?;
    let _ = app.emit("niolens://settings-updated", &settings);
    Ok(settings)
}

#[tauri::command]
fn get_watch_status(watcher: State<'_, WatcherState>) -> Result<WatchStatus, String> {
    watch_status_from(&watcher)
}

fn watch_status_from(watcher: &WatcherState) -> Result<WatchStatus, String> {
    let guard = watcher
        .active
        .lock()
        .map_err(|_| "Watcher lock poisoned".to_string())?;
    Ok(match guard.as_ref() {
        Some(cfg) => WatchStatus {
            active: true,
            width: cfg.rect.width,
            height: cfg.rect.height,
            model: cfg.model.clone(),
            errors_only: cfg.errors_only,
        },
        None => WatchStatus {
            active: false,
            width: 0,
            height: 0,
            model: String::new(),
            errors_only: true,
        },
    })
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn start_watch(
    app: AppHandle,
    watcher: State<'_, WatcherState>,
    freeze: State<'_, FreezeFrameState>,
    storage: State<'_, StorageState>,
    rect: CropRect,
    model: Option<String>,
    agent_model: Option<String>,
    errors_only: Option<bool>,
) -> Result<WatchStatus, String> {
    let settings = storage.get_settings()?;
    let active_model = match model {
        Some(m) if !m.is_empty() => m,
        _ => settings.default_model,
    };
    let effective_agent_model = agent_model.or(settings.agy_model);

    {
        let mut guard = watcher
            .active
            .lock()
            .map_err(|_| "Watcher lock poisoned".to_string())?;
        *guard = Some(WatchConfig {
            rect,
            model: active_model,
            agent_model: effective_agent_model,
            errors_only: errors_only.unwrap_or(true),
            last_pixel_hash: 0,
            last_ocr_text: String::new(),
            last_diagnosed_ocr: String::new(),
        });
    }

    if let Ok(mut fguard) = freeze.frame.lock() {
        *fguard = None;
    }
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.hide();
    }
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.unminimize();
        let _ = main_win.show();
        let _ = main_win.set_focus();
    }

    let st = watch_status_from(&watcher)?;
    let _ = app.emit("niolens://watch-status", &st);
    Ok(st)
}

#[tauri::command]
fn stop_watch(app: AppHandle, watcher: State<'_, WatcherState>) -> Result<WatchStatus, String> {
    {
        let mut guard = watcher
            .active
            .lock()
            .map_err(|_| "Watcher lock poisoned".to_string())?;
        *guard = None;
    }
    let st = watch_status_from(&watcher)?;
    let _ = app.emit("niolens://watch-status", &st);
    Ok(st)
}

#[tauri::command]
fn set_watch_errors_only(
    app: AppHandle,
    watcher: State<'_, WatcherState>,
    errors_only: bool,
) -> Result<WatchStatus, String> {
    {
        let mut guard = watcher
            .active
            .lock()
            .map_err(|_| "Watcher lock poisoned".to_string())?;
        if let Some(cfg) = guard.as_mut() {
            cfg.errors_only = errors_only;
        }
    }
    let st = watch_status_from(&watcher)?;
    let _ = app.emit("niolens://watch-status", &st);
    Ok(st)
}

async fn run_watch_tick(app: &AppHandle) {
    let cfg_opt = app
        .state::<WatcherState>()
        .active
        .lock()
        .ok()
        .and_then(|g| g.clone());
    let Some(cfg) = cfg_opt else {
        return;
    };

    let Ok(frame) = capture_monitor_near(None) else {
        return;
    };
    let Ok(cropped) = crop_region(&frame, cfg.rect) else {
        return;
    };
    let pixel_hash = watcher::hash_bytes(cropped.as_raw());
    if pixel_hash == cfg.last_pixel_hash {
        return;
    }

    let Ok(png) = encode_png(&cropped) else {
        return;
    };
    let ocr_text = ocr::extract_text_from_png(&png).await.unwrap_or_default();

    let diff_opt: Option<String> = {
        let state = app.state::<WatcherState>();
        let Ok(mut guard) = state.active.lock() else {
            return;
        };
        let Some(active) = guard.as_mut() else {
            return;
        };
        active.last_pixel_hash = pixel_hash;
        let norm_new = watcher::normalize_ocr_for_diff(&ocr_text);
        let norm_prev = watcher::normalize_ocr_for_diff(&active.last_ocr_text);
        if norm_new.is_empty() || norm_new == norm_prev {
            None
        } else {
            let diff_lines = watcher::extract_diff_lines(&active.last_ocr_text, &ocr_text);
            active.last_ocr_text = ocr_text.clone();
            let passes_filter = !active.errors_only
                || watcher::looks_like_error(&diff_lines)
                || watcher::looks_like_error(&ocr_text);
            let norm_diagnosed = watcher::normalize_ocr_for_diff(&active.last_diagnosed_ocr);
            if passes_filter && norm_new != norm_diagnosed && !diff_lines.is_empty() {
                active.last_diagnosed_ocr = ocr_text.clone();
                Some(diff_lines)
            } else {
                None
            }
        }
    };

    let Some(diff_lines) = diff_opt else {
        return;
    };

    let request_id = format!(
        "watch-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let prompt = format!(
        "Watched region changed. New/changed lines:\n```\n{diff_lines}\n```\n\nDiagnose any error or issue shown and suggest a concise fix."
    );

    let answer_res = if let Some(agent_id) = cfg.model.strip_prefix("agent:") {
        agents::run_agent_stream(
            app,
            &request_id,
            agent_id,
            &prompt,
            &ocr_text,
            Some(&png),
            cfg.agent_model.as_deref(),
        )
        .await
    } else {
        let managed = app.state::<ManagedNioxsState>();
        let device = app
            .state::<StorageState>()
            .get_settings()
            .map(|s| s.compute_device)
            .unwrap_or_else(|_| "auto".to_string());
        if nioxs::ensure_nioxs_running(&managed, &device)
            .await
            .is_err()
        {
            return;
        }
        let timeout_secs = app
            .state::<StorageState>()
            .get_settings()
            .map(|s| s.stream_timeout_secs)
            .unwrap_or(120);
        nioxs::chat_stream(
            app,
            &request_id,
            &cfg.model,
            vec![OutgoingMessage {
                role: "user".to_string(),
                content: format!("Screen capture text (OCR):\n```\n{ocr_text}\n```\n\n{prompt}"),
            }],
            timeout_secs,
        )
        .await
        .map(|out| out.text)
    };

    let Ok(answer) = answer_res else {
        return;
    };

    let session_id = format!("w-{}", request_id);
    let snippet: String = diff_lines
        .lines()
        .next()
        .unwrap_or("Watched alert")
        .chars()
        .take(36)
        .collect();
    let title = format!("[Watch] {snippet}");
    let thumb = to_data_url(&cropped).ok();
    let storage = app.state::<StorageState>();
    if storage
        .create_session(&session_id, &title, &cfg.model, &ocr_text, thumb.as_deref())
        .is_ok()
    {
        let model_label = format_model_label(&cfg.model, cfg.agent_model.as_deref());
        let _ = storage.append_message(&session_id, "user", &prompt);
        let _ = storage.append_message_with_model(
            &session_id,
            "assistant",
            &answer,
            Some(&model_label),
        );
        let _ = app.emit("niolens://sessions-updated", ());
        let _ = app.emit(
            "niolens://watch-alert",
            WatchAlert {
                session_id: session_id.clone(),
                summary: title.clone(),
            },
        );
        let _ = app.emit("niolens://open-session", session_id);
        if storage
            .get_settings()
            .map(|s| s.auto_pin_watch)
            .unwrap_or(false)
        {
            let _ = pin_card(app.clone(), title, answer, cfg.model);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let storage = StorageState::open(&default_db_path()).expect("failed to open NioLens database");
    let initial_settings = storage.get_settings().unwrap_or_default();
    let initial_shortcut = parse_shortcut_label(&initial_settings.hotkey)
        .unwrap_or_else(|_| Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyL));

    tauri::Builder::default()
        .manage(FreezeFrameState::default())
        .manage(ManagedNioxsState::default())
        .manage(WatcherState::default())
        .manage(storage)
        .manage(ActiveHotkeyState {
            shortcut: Mutex::new(initial_shortcut),
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, triggered, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let is_active = app
                        .state::<ActiveHotkeyState>()
                        .shortcut
                        .lock()
                        .map(|s| *s == *triggered)
                        .unwrap_or(false);
                    if is_active {
                        let _ = trigger_capture_overlay(app);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            agents::cleanup_stale_temp_captures();
            let capture_item =
                MenuItem::with_id(app, "capture", "Capture Region", true, None::<&str>)?;
            let open_item = MenuItem::with_id(app, "open", "Open NioLens", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&capture_item, &open_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("NioLens — Screen-to-AI Overlay")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "capture" => {
                        let _ = trigger_capture_overlay(app);
                    }
                    "open" => {
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.unminimize();
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "quit" => {
                        let managed = app.state::<ManagedNioxsState>();
                        nioxs::stop_managed_nioxs(&managed);
                        app.exit(0);
                    }
                    _ => {}
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            if let Err(err) =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tray_builder.build(app)))
            {
                eprintln!("Warning: tray icon unavailable ({err:?}); continuing without tray.");
            }

            let _ = app.global_shortcut().register(initial_shortcut);

            let reaper_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_secs(30));
                loop {
                    ticker.tick().await;
                    let idle_mins = reaper_handle
                        .state::<StorageState>()
                        .get_settings()
                        .map(|s| s.idle_unload_minutes)
                        .unwrap_or(5);
                    let managed = reaper_handle.state::<ManagedNioxsState>();
                    nioxs::reap_if_idle(&managed, idle_mins);
                }
            });
            let watch_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_secs(2));
                loop {
                    ticker.tick().await;
                    run_watch_tick(&watch_handle).await;
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            niolens_status,
            cancel_stream,
            get_system_health,
            vacuum_database,
            list_agents,
            list_agy_models,
            list_nio_models,
            get_capture_diagnostics,
            open_privacy_settings,
            check_for_update,
            start_capture,
            get_freeze_frame,
            open_image_in_overlay,
            load_image_bytes_in_overlay,
            cancel_capture,
            copy_selection_image,
            save_selection_image,
            ocr_selection,
            start_nioxs,
            restart_nioxs,
            download_mink_s,
            download_model,
            ask_selection,
            list_sessions,
            create_casual_session,
            search_sessions,
            get_session_messages,
            inspect_session_visuals,
            delete_session,
            clear_sessions,
            continue_in_chat,
            pin_card,
            show_floating_pill,
            update_floating_pill,
            open_main_window,
            close_pin_card,
            send_chat_message,
            get_settings,
            update_settings,
            get_watch_status,
            start_watch,
            stop_watch,
            set_watch_errors_only,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NioLens");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_release_semver_tags() {
        assert!(parse_semver("v0.4.1") > parse_semver("0.4.0"));
        assert!(parse_semver("v0.5.0") > parse_semver("0.4.9"));
        assert_eq!(parse_semver("v0.4.1"), parse_semver("0.4.1"));
    }
}
