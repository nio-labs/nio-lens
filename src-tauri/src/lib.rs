mod agents;
mod capture;
mod nioxs;
mod ocr;
mod storage;

use agents::{AgentInfo, AgyModelOption};
use capture::{
    CropRect, FreezeFramePayload, FreezeFrameState, capture_primary_monitor,
    copy_image_to_clipboard, copy_text_to_clipboard, crop_region, encode_png, sample_test_frame,
    to_data_url,
};
use nioxs::{CacheStats, OutgoingMessage};
use serde::Serialize;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use storage::{ChatMessage, LensSettings, SessionSummary, StorageState, default_db_path};
use tauri::{
    AppHandle, Emitter, Manager, State,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

struct ActiveHotkeyState {
    shortcut: Mutex<Shortcut>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppStatus {
    version: String,
    cache: CacheStats,
    settings: LensSettings,
    agents: Vec<AgentInfo>,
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

fn trigger_capture_overlay(app: &AppHandle) -> Result<(), String> {
    let (frame, is_sample) = match capture_primary_monitor() {
        Ok(img) => (img, false),
        Err(_) => (sample_test_frame(), true),
    };
    let payload = FreezeFramePayload {
        width: frame.width(),
        height: frame.height(),
        data_url: to_data_url(&frame)?,
        is_sample,
    };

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
fn start_capture(app: AppHandle) -> Result<(), String> {
    trigger_capture_overlay(&app)
}

#[tauri::command]
fn cancel_capture(app: AppHandle, state: State<'_, FreezeFrameState>) -> Result<(), String> {
    if let Ok(mut guard) = state.frame.lock() {
        *guard = None;
    }
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.hide();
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
async fn download_mink_s(app: AppHandle) -> Result<String, String> {
    let path = nioxs::download_model(&app, "mink-s").await?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
async fn download_model(app: AppHandle, model_id: String) -> Result<String, String> {
    let path = nioxs::download_model(&app, &model_id).await?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn ask_selection(
    app: AppHandle,
    state: State<'_, FreezeFrameState>,
    storage: State<'_, StorageState>,
    rect: CropRect,
    prompt: String,
    request_id: String,
    model: Option<String>,
    agent_model: Option<String>,
) -> Result<AskResult, String> {
    let (png, thumb_url) = {
        let cropped = get_cropped_frame(&state, rect)?;
        (encode_png(&cropped)?, to_data_url(&cropped).ok())
    };
    let ocr_text = ocr::extract_text_from_png(&png).await.unwrap_or_default();
    let settings = storage.get_settings()?;

    let selected_model = match model {
        Some(m) if !m.is_empty() => m,
        _ => settings.default_model,
    };
    let effective_agent_model = agent_model.or(settings.agy_model);

    let answer = if let Some(agent_id) = selected_model.strip_prefix("agent:") {
        agents::run_agent_stream(
            &app,
            &request_id,
            agent_id,
            &prompt,
            &ocr_text,
            Some(&png),
            effective_agent_model.as_deref(),
        )
        .await?
    } else {
        let user_content = if ocr_text.trim().is_empty() {
            prompt.clone()
        } else {
            format!("Screen capture text (OCR):\n```\n{ocr_text}\n```\n\nQuestion: {prompt}")
        };

        nioxs::chat_stream(
            &app,
            &request_id,
            &selected_model,
            vec![OutgoingMessage {
                role: "user".to_string(),
                content: user_content,
            }],
        )
        .await?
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
    storage.append_message(&session_id, "user", &prompt)?;
    storage.append_message(&session_id, "assistant", &answer)?;

    let _ = app.emit("niolens://sessions-updated", ());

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
        let _ = main_win.show();
        let _ = main_win.set_focus();
        let _ = main_win.emit("niolens://open-session", session_id);
    }
    Ok(())
}

#[tauri::command]
async fn send_chat_message(
    app: AppHandle,
    storage: State<'_, StorageState>,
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
    let settings = storage.get_settings()?;

    let active_model = model.unwrap_or(session.model);
    let effective_agent_model = agent_model.or(settings.agy_model);
    let answer = if let Some(agent_id) = active_model.strip_prefix("agent:") {
        let mut transcript = String::new();
        for msg in &history {
            transcript.push_str(&format!("{}: {}\n\n", msg.role, msg.content));
        }
        transcript.push_str(&format!("user: {prompt}"));
        agents::run_agent_stream(
            &app,
            &request_id,
            agent_id,
            &transcript,
            &session.ocr_text,
            None,
            effective_agent_model.as_deref(),
        )
        .await?
    } else {
        let mut outgoing = Vec::with_capacity(history.len() + 1);
        if !session.ocr_text.trim().is_empty() {
            outgoing.push(OutgoingMessage {
                role: "user".to_string(),
                content: format!(
                    "Initial screen capture context (OCR):\n```\n{}\n```",
                    session.ocr_text
                ),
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

        nioxs::chat_stream(&app, &request_id, &active_model, outgoing).await?
    };
    storage.append_message(&session_id, "user", &prompt)?;
    storage.append_message(&session_id, "assistant", &answer)?;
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let storage = StorageState::open(&default_db_path()).expect("failed to open NioLens database");
    let initial_settings = storage.get_settings().unwrap_or_default();
    let initial_shortcut = parse_shortcut_label(&initial_settings.hotkey)
        .unwrap_or_else(|_| Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyL));

    tauri::Builder::default()
        .manage(FreezeFrameState::default())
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
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "quit" => {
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
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            niolens_status,
            list_agents,
            list_agy_models,
            start_capture,
            cancel_capture,
            copy_selection_image,
            save_selection_image,
            ocr_selection,
            download_mink_s,
            download_model,
            ask_selection,
            list_sessions,
            get_session_messages,
            delete_session,
            continue_in_chat,
            send_chat_message,
            get_settings,
            update_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NioLens");
}
