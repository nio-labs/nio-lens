mod capture;
mod nioxs;
mod ocr;

use capture::{
    CropRect, FreezeFramePayload, FreezeFrameState, capture_primary_monitor,
    copy_image_to_clipboard, copy_text_to_clipboard, crop_region, encode_png,
    save_image_to_pictures, to_data_url,
};
use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, State,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

const DEFAULT_HOTKEY_LABEL: &str = "Ctrl+Shift+L";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppStatus {
    version: String,
    models_dir: String,
    mink_s_ready: bool,
    hotkey: String,
}

fn trigger_capture_overlay(app: &AppHandle) -> Result<(), String> {
    let frame = capture_primary_monitor()?;
    let payload = FreezeFramePayload {
        width: frame.width(),
        height: frame.height(),
        data_url: to_data_url(&frame)?,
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
fn niolens_status() -> AppStatus {
    AppStatus {
        version: env!("CARGO_PKG_VERSION").to_string(),
        models_dir: nioxs::shared_models_dir().to_string_lossy().into_owned(),
        mink_s_ready: nioxs::is_mink_s_ready(),
        hotkey: DEFAULT_HOTKEY_LABEL.to_string(),
    }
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
fn save_selection_image(
    state: State<'_, FreezeFrameState>,
    rect: CropRect,
) -> Result<String, String> {
    let cropped = get_cropped_frame(&state, rect)?;
    let path = save_image_to_pictures(&cropped)?;
    Ok(path.to_string_lossy().into_owned())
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
    let path = nioxs::download_mink_s(&app).await?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
async fn ask_selection(
    app: AppHandle,
    state: State<'_, FreezeFrameState>,
    rect: CropRect,
    prompt: String,
    request_id: String,
) -> Result<String, String> {
    let png = {
        let cropped = get_cropped_frame(&state, rect)?;
        encode_png(&cropped)?
    };
    let ocr_text = ocr::extract_text_from_png(&png).await.unwrap_or_default();
    nioxs::ask_mink_s_stream(&app, &request_id, &prompt, &ocr_text).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyL);

    tauri::Builder::default()
        .manage(FreezeFrameState::default())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, triggered, event| {
                    if triggered == &shortcut && event.state() == ShortcutState::Pressed {
                        let _ = trigger_capture_overlay(app);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            let capture_item = MenuItem::with_id(
                app,
                "capture",
                "Capture Region (Ctrl+Shift+L)",
                true,
                None::<&str>,
            )?;
            let open_item = MenuItem::with_id(app, "open", "Open NioLens", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&capture_item, &open_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("NioLens — Ctrl+Shift+L to capture")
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
            tray_builder.build(app)?;

            let _ = app.global_shortcut().register(shortcut);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            niolens_status,
            start_capture,
            cancel_capture,
            copy_selection_image,
            save_selection_image,
            ocr_selection,
            download_mink_s,
            ask_selection,
        ])
        .run(tauri::generate_context!())
        .expect("error while running NioLens");
}
