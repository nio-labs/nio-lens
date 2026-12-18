use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{
    ImageEncoder, RgbaImage,
    codecs::{
        jpeg::JpegEncoder,
        png::{CompressionType, FilterType, PngEncoder},
    },
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::Mutex;

/// In-memory freeze-frame captured right before showing the selection overlay.
#[derive(Default)]
pub struct FreezeFrameState {
    pub frame: Mutex<Option<RgbaImage>>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FreezeFramePayload {
    pub width: u32,
    pub height: u32,
    pub data_url: String,
    pub is_sample: bool,
}

/// Captures the monitor containing `(cursor_x, cursor_y)` if provided, else primary monitor.
pub fn capture_monitor_near(cursor: Option<(i32, i32)>) -> Result<RgbaImage, String> {
    if let Ok(monitors) = xcap::Monitor::all() {
        let by_cursor = cursor.and_then(|(cx, cy)| {
            monitors.iter().find(|m| {
                let (mx, my) = (m.x().unwrap_or(0), m.y().unwrap_or(0));
                let (mw, mh) = (
                    m.width().unwrap_or(0) as i32,
                    m.height().unwrap_or(0) as i32,
                );
                cx >= mx && cx < mx + mw && cy >= my && cy < my + mh
            })
        });
        if let Some(monitor) = by_cursor
            .or_else(|| monitors.iter().find(|m| m.is_primary().unwrap_or(false)))
            .or_else(|| monitors.first())
        {
            match monitor.capture_image() {
                Ok(img) => return Ok(img),
                Err(err) => {
                    #[cfg(target_os = "linux")]
                    if let Ok(fallback) = linux_x11_or_cli_fallback() {
                        return Ok(fallback);
                    }
                    return Err(format!("Screen capture failed: {err}"));
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    if let Ok(fallback) = linux_x11_or_cli_fallback() {
        return Ok(fallback);
    }

    Err("No monitor found for capture".to_string())
}

#[cfg(target_os = "linux")]
fn linux_x11_or_cli_fallback() -> Result<RgbaImage, String> {
    let x11_err = match linux_x11_root_capture() {
        Ok(img) => return Ok(img),
        Err(e) => e,
    };

    let tmp = std::env::temp_dir().join("niolens-fallback-cap.png");
    let candidates: &[(&str, &[&str])] = &[
        ("grim", &[]),
        ("spectacle", &["-b", "-n", "-o"]),
        ("gnome-screenshot", &["-f"]),
        ("scrot", &["-o"]),
        ("import", &["-window", "root"]),
    ];

    for (cmd, args) in candidates {
        let mut command = std::process::Command::new(cmd);
        command.args(*args).arg(&tmp);
        if let Ok(status) = command.status()
            && status.success()
            && let Ok(bytes) = std::fs::read(&tmp)
        {
            let _ = std::fs::remove_file(&tmp);
            if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                return Ok(dyn_img.to_rgba8());
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    Err(format!("X11/CLI capture fallback unavailable ({x11_err})"))
}

#[cfg(target_os = "linux")]
fn linux_x11_root_capture() -> Result<RgbaImage, String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};

    let (conn, screen_num) =
        x11rb::connect(None).map_err(|e| format!("X11 connect failed: {e}"))?;
    let screen = &conn.setup().roots[screen_num];
    let width = screen.width_in_pixels;
    let height = screen.height_in_pixels;

    let reply = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            screen.root,
            0,
            0,
            width,
            height,
            u32::MAX,
        )
        .map_err(|e| format!("X11 get_image failed: {e}"))?
        .reply()
        .map_err(|e| format!("X11 get_image reply failed: {e}"))?;

    let mut rgba = reply.data;
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        px[3] = 255;
    }

    RgbaImage::from_raw(u32::from(width), u32::from(height), rgba)
        .ok_or_else(|| "Invalid X11 image buffer size".to_string())
}

/// Generates a 1280x720 sample freeze-frame for testing the overlay when OS capture is unavailable.
pub fn sample_test_frame() -> RgbaImage {
    let (w, h) = (1280_u32, 720_u32);
    let mut img = RgbaImage::from_pixel(w, h, image::Rgba([15, 23, 42, 255]));

    for y in 120..600 {
        for x in 200..1080 {
            let is_border = x == 200 || x == 1079 || y == 120 || y == 599;
            let is_header = y < 164;
            let px = if is_border {
                image::Rgba([51, 65, 85, 255])
            } else if is_header {
                image::Rgba([0, 128, 128, 255])
            } else {
                image::Rgba([30, 41, 59, 255])
            };
            img.put_pixel(x, y, px);
        }
    }
    img
}

/// Encodes an RGBA image to lossless PNG bytes using fast compression.
pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut bytes, CompressionType::Fast, FilterType::NoFilter);
    encoder
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(bytes)
}

/// Encodes an RGBA image to a fast base64 JPEG data URL for overlay/thumbnail display.
pub fn to_data_url(img: &RgbaImage) -> Result<String, String> {
    let raw = img.as_raw();
    let mut rgb = Vec::with_capacity((raw.len() / 4) * 3);
    for px in raw.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    let mut bytes = Vec::new();
    let encoder = JpegEncoder::new_with_quality(&mut bytes, 90);
    encoder
        .write_image(
            &rgb,
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| format!("JPEG encode failed: {e}"))?;
    Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)))
}

fn color_name_rgb(r: u8, g: u8, b: u8) -> &'static str {
    let rf = f32::from(r) / 255.0;
    let gf = f32::from(g) / 255.0;
    let bf = f32::from(b) / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 0.08 {
        return if l < 0.12 {
            "black"
        } else if l < 0.35 {
            "dark gray"
        } else if l < 0.72 {
            "gray"
        } else if l < 0.92 {
            "light gray"
        } else {
            "white"
        };
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    if s < 0.18 {
        return if l < 0.35 {
            "dark gray"
        } else if l < 0.75 {
            "gray"
        } else {
            "off-white"
        };
    }
    let mut h = if (max - rf).abs() < f32::EPSILON {
        (gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }
    } else if (max - gf).abs() < f32::EPSILON {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    h *= 60.0;
    match h as u16 {
        0..=14 | 345..=360 => {
            if l < 0.35 {
                "dark red"
            } else if l > 0.7 {
                "pink"
            } else {
                "red"
            }
        }
        15..=40 => {
            if l < 0.35 {
                "brown"
            } else {
                "orange"
            }
        }
        41..=68 => {
            if l < 0.4 {
                "olive"
            } else {
                "yellow"
            }
        }
        69..=155 => {
            if l < 0.32 {
                "dark green"
            } else if l > 0.7 {
                "light green"
            } else {
                "green"
            }
        }
        156..=192 => {
            if l < 0.42 {
                "teal"
            } else {
                "cyan"
            }
        }
        193..=255 => {
            if l < 0.32 {
                "navy blue"
            } else if l > 0.7 {
                "light blue"
            } else {
                "blue"
            }
        }
        256..=295 => {
            if l < 0.35 {
                "dark purple"
            } else {
                "purple"
            }
        }
        _ => {
            if l < 0.35 {
                "magenta"
            } else {
                "pink"
            }
        }
    }
}

/// Summarizes image dimensions and dominant sampled colors for non-vision models.
pub fn describe_image_visuals(img: &RgbaImage) -> String {
    let w = img.width();
    let h = img.height();
    let raw = img.as_raw();
    if w == 0 || h == 0 || raw.len() < 4 {
        return String::new();
    }
    #[derive(Default)]
    struct ColorBucket {
        count: u64,
        sum_r: u64,
        sum_g: u64,
        sum_b: u64,
    }
    let step = ((w * h) / 2048).max(1) as usize;
    let mut buckets: std::collections::HashMap<(u8, u8, u8), ColorBucket> =
        std::collections::HashMap::new();
    let mut total = 0_u64;
    for px in raw.as_chunks::<4>().0.iter().step_by(step) {
        let key = (px[0] >> 4, px[1] >> 4, px[2] >> 4);
        let entry = buckets.entry(key).or_default();
        entry.count += 1;
        entry.sum_r += u64::from(px[0]);
        entry.sum_g += u64::from(px[1]);
        entry.sum_b += u64::from(px[2]);
        total += 1;
    }
    let mut ranked: Vec<ColorBucket> = buckets.into_values().collect();
    ranked.sort_by_key(|b| std::cmp::Reverse(b.count));
    let top: Vec<String> = ranked
        .into_iter()
        .take(3)
        .filter(|b| (b.count * 100) / total.max(1) >= 5)
        .map(|b| {
            let r = (b.sum_r / b.count) as u8;
            let g = (b.sum_g / b.count) as u8;
            let bl = (b.sum_b / b.count) as u8;
            let pct = (b.count * 100) / total.max(1);
            format!(
                "{} (#{:02X}{:02X}{:02X}, {}%)",
                color_name_rgb(r, g, bl),
                r,
                g,
                bl,
                pct
            )
        })
        .collect();
    if top.is_empty() {
        format!("{w}x{h}px")
    } else {
        format!("{w}x{h}px, dominant colors: {}", top.join(", "))
    }
}

/// Crops a region from the freeze-frame, clamping coordinates to image bounds.
pub fn crop_region(frame: &RgbaImage, rect: CropRect) -> Result<RgbaImage, String> {
    let fw = frame.width();
    let fh = frame.height();
    if fw == 0 || fh == 0 {
        return Err("Empty freeze-frame".to_string());
    }

    let x = rect.x.min(fw.saturating_sub(1));
    let y = rect.y.min(fh.saturating_sub(1));
    let w = rect.width.min(fw.saturating_sub(x));
    let h = rect.height.min(fh.saturating_sub(y));

    if w < 4 || h < 4 {
        return Err("Selection is too small".to_string());
    }

    Ok(image::imageops::crop_imm(frame, x, y, w, h).to_image())
}

/// Copies an RGBA image to the system clipboard.
pub fn copy_image_to_clipboard(img: &RgbaImage) -> Result<(), String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    let data = arboard::ImageData {
        width: img.width() as usize,
        height: img.height() as usize,
        bytes: Cow::Borrowed(img.as_raw()),
    };
    clipboard
        .set_image(data)
        .map_err(|e| format!("Failed to copy image: {e}"))
}

/// Copies plain text to the system clipboard.
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("Failed to copy text: {e}"))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureDiagnostics {
    pub os: String,
    pub display_server: String,
    pub monitor_count: usize,
    pub capture_ready: bool,
    pub note: Option<String>,
}

/// Inspects current OS display server, monitor count, and screen capture readiness.
pub fn get_capture_diagnostics() -> CaptureDiagnostics {
    let os = std::env::consts::OS.to_string();
    let monitor_count = xcap::Monitor::all().map(|m| m.len()).unwrap_or(0);

    #[cfg(target_os = "linux")]
    let display_server = {
        let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
        if !session.is_empty() {
            session
        } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            "wayland".to_string()
        } else if std::env::var_os("DISPLAY").is_some() {
            "x11".to_string()
        } else {
            "headless".to_string()
        }
    };
    #[cfg(not(target_os = "linux"))]
    let display_server = os.clone();

    let (capture_ready, note) = if monitor_count > 0 {
        #[cfg(target_os = "macos")]
        {
            let can_cap = xcap::Monitor::all()
                .ok()
                .and_then(|m| m.into_iter().next())
                .and_then(|m| m.capture_image().ok())
                .is_some();
            if can_cap {
                (true, None)
            } else {
                (
                    false,
                    Some("Grant Screen Recording permission in System Settings → Privacy & Security.".to_string()),
                )
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            (true, None)
        }
    } else if display_server == "wayland" {
        (
            false,
            Some("Wayland session detected without xdg-desktop-portal monitor access; install `grim` or enable screen portal.".to_string()),
        )
    } else {
        (
            false,
            Some("No active display monitor detected; you can still Open/Paste/Drop images into the overlay.".to_string()),
        )
    };

    CaptureDiagnostics {
        os,
        display_server,
        monitor_count,
        capture_ready,
        note,
    }
}

/// Opens the OS Screen Recording / Privacy settings panel when supported.
pub fn open_privacy_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
            .spawn()
            .map_err(|e| format!("Failed to open System Settings: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "ms-settings:privacy"])
            .spawn()
            .map_err(|e| format!("Failed to open Windows Privacy Settings: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        Err("Open your desktop environment's Screen Sharing / Portal settings if Wayland capture is blocked.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_region_clamps_bounds() {
        let img = RgbaImage::new(100, 80);
        let cropped = crop_region(
            &img,
            CropRect {
                x: 80,
                y: 60,
                width: 50,
                height: 50,
            },
        )
        .expect("clamped crop should succeed");
        assert_eq!(cropped.width(), 20);
        assert_eq!(cropped.height(), 20);
    }

    #[test]
    fn crop_region_rejects_tiny_selection() {
        let img = RgbaImage::new(100, 80);
        let err = crop_region(
            &img,
            CropRect {
                x: 10,
                y: 10,
                width: 2,
                height: 2,
            },
        )
        .unwrap_err();
        assert!(err.contains("too small"));
    }

    #[test]
    fn reports_capture_diagnostics() {
        let diag = get_capture_diagnostics();
        assert_eq!(diag.os, std::env::consts::OS);
        assert!(!diag.display_server.is_empty());
    }
}
