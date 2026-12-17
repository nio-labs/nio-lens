use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ImageEncoder, RgbaImage, codecs::png::PngEncoder};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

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
}

/// Captures the primary monitor (or first available monitor) as an RGBA image.
pub fn capture_primary_monitor() -> Result<RgbaImage, String> {
    if let Ok(monitors) = xcap::Monitor::all()
        && let Some(monitor) = monitors
            .iter()
            .find(|m| m.is_primary().unwrap_or(false))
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

    if is_wsl2()
        && let Ok(img) = wsl_powershell_capture()
    {
        return Ok(img);
    }

    let tmp = std::env::temp_dir().join("niolens-fallback-cap.png");
    let candidates: &[(&str, &[&str])] = &[
        ("grim", &[]),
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
fn is_wsl2() -> bool {
    std::fs::read_to_string("/proc/version")
        .map(|s| s.to_ascii_lowercase().contains("microsoft"))
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn wsl_powershell_capture() -> Result<RgbaImage, String> {
    let win_tmp = std::process::Command::new("wslpath")
        .arg("-w")
        .arg(std::env::temp_dir().join("niolens-wsl-cap.png"))
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .ok_or_else(|| "wslpath failed".to_string())?;

    let linux_tmp = std::env::temp_dir().join("niolens-wsl-cap.png");
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
         $b=[System.Windows.Forms.SystemInformation]::VirtualScreen; \
         $bmp=New-Object System.Drawing.Bitmap($b.Width,$b.Height); \
         $g=[System.Drawing.Graphics]::FromImage($bmp); \
         $g.CopyFromScreen($b.Left,$b.Top,0,0,$bmp.Size); \
         $bmp.Save('{}',[System.Drawing.Imaging.ImageFormat]::Png); \
         $g.Dispose(); $bmp.Dispose()",
        win_tmp.replace('\'', "''")
    );

    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status()
        .map_err(|e| format!("powershell.exe failed: {e}"))?;

    if !status.success() {
        let _ = std::fs::remove_file(&linux_tmp);
        return Err("powershell.exe screen capture exited non-zero".to_string());
    }

    let bytes = std::fs::read(&linux_tmp).map_err(|e| format!("Read WSL capture failed: {e}"))?;
    let _ = std::fs::remove_file(&linux_tmp);
    let dyn_img =
        image::load_from_memory(&bytes).map_err(|e| format!("Decode WSL capture failed: {e}"))?;
    Ok(dyn_img.to_rgba8())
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

/// Encodes an RGBA image to PNG bytes.
pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let encoder = PngEncoder::new(&mut bytes);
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

/// Encodes an RGBA image to a base64 PNG data URL for the overlay canvas.
pub fn to_data_url(img: &RgbaImage) -> Result<String, String> {
    let png = encode_png(img)?;
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(png)))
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

/// Saves a cropped PNG under `~/Pictures/NioLens/niolens-<unix_ms>.png`.
pub fn save_image_to_pictures(img: &RgbaImage) -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));

    let dir = home.join("Pictures").join("NioLens");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;

    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = dir.join(format!("niolens-{ms}.png"));
    let png = encode_png(img)?;
    std::fs::write(&path, png).map_err(|e| format!("Failed to save {}: {e}", path.display()))?;
    Ok(path)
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
}
