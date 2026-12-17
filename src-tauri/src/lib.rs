use serde::Serialize;
use std::path::PathBuf;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppStatus {
    version: String,
    models_dir: String,
    mink_s_ready: bool,
}

fn shared_models_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".nioxs").join("models")
}

#[tauri::command]
fn niolens_status() -> AppStatus {
    let models_dir = shared_models_dir();
    let mink_s_ready = std::fs::read_dir(&models_dir)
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
        });

    AppStatus {
        version: env!("CARGO_PKG_VERSION").to_string(),
        models_dir: models_dir.to_string_lossy().into_owned(),
        mink_s_ready,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![niolens_status])
        .run(tauri::generate_context!())
        .expect("error while running NioLens");
}
