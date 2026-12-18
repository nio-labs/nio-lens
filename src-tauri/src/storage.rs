use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct StorageState {
    pub conn: Mutex<Connection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub model: String,
    pub ocr_text: String,
    pub image_data_url: Option<String>,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_snippet: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: i64,
    pub session_id: String,
    pub role: String,
    pub content: String,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens_per_sec: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayPreset {
    pub label: String,
    pub prompt: String,
}

pub fn default_presets() -> Vec<OverlayPreset> {
    vec![
        OverlayPreset {
            label: "Explain".to_string(),
            prompt: "Explain clearly what is shown in this capture.".to_string(),
        },
        OverlayPreset {
            label: "Fix Error".to_string(),
            prompt: "Diagnose the error shown and give a concise fix.".to_string(),
        },
        OverlayPreset {
            label: "Translate".to_string(),
            prompt: "Translate the text in this capture to English cleanly.".to_string(),
        },
        OverlayPreset {
            label: "Extract Table".to_string(),
            prompt: "Extract any structured data or table as clean Markdown.".to_string(),
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LensSettings {
    pub hotkey: String,
    pub default_model: String,
    pub agy_model: Option<String>,
    pub idle_unload_minutes: u32,
    #[serde(default = "default_presets")]
    pub presets: Vec<OverlayPreset>,
    #[serde(default)]
    pub auto_pin_watch: bool,
    #[serde(default)]
    pub hf_endpoint: Option<String>,
    #[serde(default = "default_stream_timeout_secs")]
    pub stream_timeout_secs: u32,
    #[serde(default = "default_compute_device")]
    pub compute_device: String,
}

fn default_stream_timeout_secs() -> u32 {
    120
}

fn default_compute_device() -> String {
    "auto".to_string()
}

impl Default for LensSettings {
    fn default() -> Self {
        Self {
            hotkey: "Ctrl+Shift+L".to_string(),
            default_model: "mink-s".to_string(),
            agy_model: None,
            idle_unload_minutes: 5,
            presets: default_presets(),
            auto_pin_watch: false,
            hf_endpoint: None,
            stream_timeout_secs: default_stream_timeout_secs(),
            compute_device: default_compute_device(),
        }
    }
}

fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn extract_match_snippet(text: &str, query: &str) -> Option<String> {
    let lower_text = text.to_lowercase();
    let lower_q = query.to_lowercase();
    let idx = lower_text.find(&lower_q)?;
    let start_char = text[..idx].chars().count().saturating_sub(24);
    let snippet: String = text.chars().skip(start_char).take(76).collect();
    let compact = snippet.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() {
        None
    } else if start_char > 0 {
        Some(format!("...{compact}"))
    } else {
        Some(compact)
    }
}

pub fn default_db_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".nioxs").join("niolens.db")
}

impl StorageState {
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        }
        let conn = Connection::open(path).map_err(|e| format!("Failed to open SQLite: {e}"))?;
        Self::init_conn(conn)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory()
            .map_err(|e| format!("Failed to open in-memory DB: {e}"))?;
        Self::init_conn(conn)
    }

    fn init_conn(conn: Connection) -> Result<Self, String> {
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA busy_timeout = 5000;
            PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                model TEXT NOT NULL,
                ocr_text TEXT NOT NULL,
                image_data_url TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            "#,
        )
        .map_err(|e| format!("Failed to initialize SQLite schema: {e}"))?;

        let _ = conn.execute("ALTER TABLE messages ADD COLUMN model TEXT", []);
        let _ = conn.execute("ALTER TABLE messages ADD COLUMN duration_ms INTEGER", []);
        let _ = conn.execute("ALTER TABLE messages ADD COLUMN tokens_per_sec REAL", []);

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn create_session(
        &self,
        id: &str,
        title: &str,
        model: &str,
        ocr_text: &str,
        image_data_url: Option<&str>,
    ) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO sessions (id, title, model, ocr_text, image_data_url, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, title, model, ocr_text, image_data_url, now_epoch_secs()],
        )
        .map_err(|e| format!("Failed to insert session: {e}"))?;
        Ok(())
    }

    pub fn append_message(
        &self,
        session_id: &str,
        role: &str,
        content: &str,
    ) -> Result<(), String> {
        self.append_message_with_model(session_id, role, content, None)
    }

    pub fn append_message_with_model(
        &self,
        session_id: &str,
        role: &str,
        content: &str,
        model: Option<&str>,
    ) -> Result<(), String> {
        self.append_message_with_meta(session_id, role, content, model, None, None)
    }

    pub fn append_message_with_meta(
        &self,
        session_id: &str,
        role: &str,
        content: &str,
        model: Option<&str>,
        duration_ms: Option<i64>,
        tokens_per_sec: Option<f64>,
    ) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        conn.execute(
            "INSERT INTO messages (session_id, role, content, created_at, model, duration_ms, tokens_per_sec)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                session_id,
                role,
                content,
                now_epoch_secs(),
                model,
                duration_ms,
                tokens_per_sec
            ],
        )
        .map_err(|e| format!("Failed to insert message: {e}"))?;
        Ok(())
    }

    pub fn list_sessions(&self, limit: usize) -> Result<Vec<SessionSummary>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, title, model, ocr_text, image_data_url, created_at
                 FROM sessions ORDER BY created_at DESC LIMIT ?1",
            )
            .map_err(|e| format!("Query error: {e}"))?;

        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok(SessionSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    model: row.get(2)?,
                    ocr_text: row.get(3)?,
                    image_data_url: row.get(4)?,
                    created_at: row.get(5)?,
                    match_snippet: None,
                })
            })
            .map_err(|e| format!("Query map error: {e}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Row decode error: {e}"))
    }

    /// Searches sessions by title, OCR text, or any message content, returning matched snippets.
    pub fn search_sessions(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SessionSummary>, String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.list_sessions(limit);
        }
        let escaped = trimmed
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = format!("%{escaped}%");

        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT s.id, s.title, s.model, s.ocr_text, s.image_data_url, s.created_at,
                        (SELECT m.content FROM messages m
                         WHERE m.session_id = s.id AND m.content LIKE ?1 ESCAPE '\\'
                         ORDER BY m.id DESC LIMIT 1) AS matched_msg
                 FROM sessions s
                 WHERE s.title LIKE ?1 ESCAPE '\\'
                    OR s.ocr_text LIKE ?1 ESCAPE '\\'
                    OR EXISTS (
                        SELECT 1 FROM messages m
                        WHERE m.session_id = s.id AND m.content LIKE ?1 ESCAPE '\\'
                    )
                 ORDER BY s.created_at DESC
                 LIMIT ?2",
            )
            .map_err(|e| format!("Query error: {e}"))?;

        let rows = stmt
            .query_map(params![pattern, limit as i64], |row| {
                let title: String = row.get(1)?;
                let ocr_text: String = row.get(3)?;
                let matched_msg: Option<String> = row.get(6)?;
                let snippet = matched_msg
                    .as_deref()
                    .and_then(|txt| extract_match_snippet(txt, trimmed))
                    .or_else(|| extract_match_snippet(&ocr_text, trimmed));
                Ok(SessionSummary {
                    id: row.get(0)?,
                    title,
                    model: row.get(2)?,
                    ocr_text,
                    image_data_url: row.get(4)?,
                    created_at: row.get(5)?,
                    match_snippet: snippet,
                })
            })
            .map_err(|e| format!("Query map error: {e}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Row decode error: {e}"))
    }

    pub fn get_messages(&self, session_id: &str) -> Result<Vec<ChatMessage>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, session_id, role, content, created_at, model, duration_ms, tokens_per_sec
                 FROM messages WHERE session_id = ?1 ORDER BY id ASC",
            )
            .map_err(|e| format!("Query error: {e}"))?;

        let rows = stmt
            .query_map(params![session_id], |row| {
                Ok(ChatMessage {
                    id: row.get(0)?,
                    session_id: row.get(1)?,
                    role: row.get(2)?,
                    content: row.get(3)?,
                    created_at: row.get(4)?,
                    model: row.get(5)?,
                    duration_ms: row.get(6)?,
                    tokens_per_sec: row.get(7)?,
                })
            })
            .map_err(|e| format!("Query map error: {e}"))?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("Row decode error: {e}"))
    }

    pub fn get_session(&self, session_id: &str) -> Result<Option<SessionSummary>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, title, model, ocr_text, image_data_url, created_at
                 FROM sessions WHERE id = ?1",
            )
            .map_err(|e| format!("Query error: {e}"))?;

        let mut rows = stmt
            .query_map(params![session_id], |row| {
                Ok(SessionSummary {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    model: row.get(2)?,
                    ocr_text: row.get(3)?,
                    image_data_url: row.get(4)?,
                    created_at: row.get(5)?,
                    match_snippet: None,
                })
            })
            .map_err(|e| format!("Query map error: {e}"))?;

        match rows.next() {
            Some(row) => row.map(Some).map_err(|e| format!("Row decode error: {e}")),
            None => Ok(None),
        }
    }

    pub fn delete_session(&self, session_id: &str) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        conn.execute("DELETE FROM sessions WHERE id = ?1", params![session_id])
            .map_err(|e| format!("Failed to delete session: {e}"))?;
        Ok(())
    }

    pub fn update_session_title(&self, session_id: &str, title: &str) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        conn.execute(
            "UPDATE sessions SET title = ?1 WHERE id = ?2",
            params![title, session_id],
        )
        .map_err(|e| format!("Failed to update session title: {e}"))?;
        Ok(())
    }

    pub fn clear_all_sessions(&self) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        conn.execute("DELETE FROM sessions", [])
            .map_err(|e| format!("Failed to clear sessions: {e}"))?;
        Ok(())
    }

    pub fn vacuum(&self) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")
            .map_err(|e| format!("Failed to compact database: {e}"))?;
        Ok(())
    }

    pub fn get_settings(&self) -> Result<LensSettings, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        let mut settings = LensSettings::default();
        let mut stmt = conn
            .prepare("SELECT key, value FROM settings")
            .map_err(|e| format!("Query error: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|e| format!("Query map error: {e}"))?;

        for row in rows.flatten() {
            match row.0.as_str() {
                "hotkey" => settings.hotkey = row.1,
                "default_model" => settings.default_model = row.1,
                "agy_model" => {
                    settings.agy_model = if row.1.trim().is_empty() {
                        None
                    } else {
                        Some(row.1)
                    };
                }
                "idle_unload_minutes" => {
                    if let Ok(mins) = row.1.parse::<u32>() {
                        settings.idle_unload_minutes = mins;
                    }
                }
                "presets" => {
                    if let Ok(parsed) = serde_json::from_str::<Vec<OverlayPreset>>(&row.1)
                        && !parsed.is_empty()
                    {
                        settings.presets = parsed;
                    }
                }
                "auto_pin_watch" => {
                    settings.auto_pin_watch = row.1 == "true";
                }
                "hf_endpoint" => {
                    settings.hf_endpoint = if row.1.trim().is_empty() {
                        None
                    } else {
                        Some(row.1)
                    };
                }
                "stream_timeout_secs" => {
                    if let Ok(secs) = row.1.parse::<u32>() {
                        settings.stream_timeout_secs = secs.clamp(30, 600);
                    }
                }
                "compute_device" => {
                    let dev = row.1.trim().to_ascii_lowercase();
                    if matches!(dev.as_str(), "auto" | "cpu" | "gpu") {
                        settings.compute_device = dev;
                    }
                }
                _ => {}
            }
        }
        Ok(settings)
    }

    pub fn save_settings(&self, settings: &LensSettings) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "Storage lock poisoned".to_string())?;
        let presets_json = serde_json::to_string(&settings.presets)
            .map_err(|e| format!("Failed to serialize presets: {e}"))?;
        let pairs = [
            ("hotkey", settings.hotkey.clone()),
            ("default_model", settings.default_model.clone()),
            ("agy_model", settings.agy_model.clone().unwrap_or_default()),
            (
                "idle_unload_minutes",
                settings.idle_unload_minutes.to_string(),
            ),
            ("presets", presets_json),
            (
                "auto_pin_watch",
                if settings.auto_pin_watch {
                    "true".to_string()
                } else {
                    "false".to_string()
                },
            ),
            (
                "hf_endpoint",
                settings.hf_endpoint.clone().unwrap_or_default(),
            ),
            (
                "stream_timeout_secs",
                settings.stream_timeout_secs.clamp(30, 600).to_string(),
            ),
            (
                "compute_device",
                match settings.compute_device.trim().to_ascii_lowercase().as_str() {
                    "cpu" => "cpu".to_string(),
                    "gpu" => "gpu".to_string(),
                    _ => "auto".to_string(),
                },
            ),
        ];
        for (k, v) in pairs {
            conn.execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )
            .map_err(|e| format!("Failed to save setting {k}: {e}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_and_settings_roundtrip() {
        let db = StorageState::open_in_memory().expect("open in-memory db");
        db.create_session("s1", "Explain error", "mink-s", "panic!", None)
            .expect("create session");
        db.append_message("s1", "user", "Explain this")
            .expect("append user");
        db.append_message("s1", "assistant", "It panicked.")
            .expect("append assistant");

        let sessions = db.list_sessions(10).expect("list sessions");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].title, "Explain error");

        let msgs = db.get_messages("s1").expect("get messages");
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1].content, "It panicked.");

        let msg_hits = db.search_sessions("panicked", 10).expect("search messages");
        assert_eq!(msg_hits.len(), 1);
        assert_eq!(msg_hits[0].id, "s1");
        assert!(
            msg_hits[0]
                .match_snippet
                .as_deref()
                .unwrap_or("")
                .contains("panicked")
        );

        let empty_hits = db
            .search_sessions("nonexistent-xyz", 10)
            .expect("search empty");
        assert!(empty_hits.is_empty());

        let updated = LensSettings {
            hotkey: "Alt+Shift+Space".to_string(),
            default_model: "mink".to_string(),
            agy_model: Some("gemini-4-neon-medium".to_string()),
            idle_unload_minutes: 10,
            presets: vec![OverlayPreset {
                label: "Code Review".to_string(),
                prompt: "Review this code snippet.".to_string(),
            }],
            auto_pin_watch: true,
            hf_endpoint: Some("https://mirror.example.com".to_string()),
            stream_timeout_secs: 180,
            compute_device: "gpu".to_string(),
        };
        db.save_settings(&updated).expect("save settings");
        let loaded = db.get_settings().expect("get settings");
        assert_eq!(loaded.hotkey, "Alt+Shift+Space");
        assert_eq!(loaded.default_model, "mink");
        assert_eq!(loaded.agy_model.as_deref(), Some("gemini-4-neon-medium"));
        assert_eq!(loaded.idle_unload_minutes, 10);
        assert_eq!(loaded.stream_timeout_secs, 180);
        assert_eq!(loaded.compute_device, "gpu");
        assert_eq!(loaded.presets.len(), 1);
        assert_eq!(loaded.presets[0].label, "Code Review");
        assert!(loaded.auto_pin_watch);
        assert_eq!(
            loaded.hf_endpoint.as_deref(),
            Some("https://mirror.example.com")
        );

        db.delete_session("s1").expect("delete session");
        assert!(db.list_sessions(10).expect("list after delete").is_empty());

        db.create_session("s2", "Second", "mink-s", "", None)
            .expect("create s2");
        db.update_session_title("s2", "Renamed Casual Chat")
            .expect("update title");
        assert_eq!(
            db.get_session("s2")
                .expect("get s2")
                .expect("s2 exists")
                .title,
            "Renamed Casual Chat"
        );
        db.clear_all_sessions().expect("clear all");
        assert!(db.list_sessions(10).expect("list after clear").is_empty());
    }
}
