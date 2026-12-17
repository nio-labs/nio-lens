use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::process::Command;

/// Normalizes raw OCR stdout by trimming trailing whitespace per line and collapsing blank noise.
pub fn normalize_ocr_output(raw: &str) -> String {
    raw.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn temp_png_path() -> PathBuf {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("niolens-ocr-{ms}.png"))
}

/// Runs local OCR on PNG bytes using `tesseract` (or OS-native fallback on Windows/macOS).
pub async fn extract_text_from_png(png_bytes: &[u8]) -> Result<String, String> {
    let path = temp_png_path();
    tokio::fs::write(&path, png_bytes)
        .await
        .map_err(|e| format!("Failed to write temp OCR image: {e}"))?;

    let result = run_ocr_on_file(&path).await;
    let _ = tokio::fs::remove_file(&path).await;
    result
}

async fn run_ocr_on_file(path: &std::path::Path) -> Result<String, String> {
    if let Ok(output) = Command::new("tesseract")
        .arg(path)
        .arg("stdout")
        .arg("--psm")
        .arg("6")
        .output()
        .await
        && output.status.success()
    {
        return Ok(normalize_ocr_output(&String::from_utf8_lossy(
            &output.stdout,
        )));
    }

    #[cfg(target_os = "windows")]
    {
        let script = format!(
            r#"Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Foundation, ContentType=WindowsRuntime]
function Await($op, $t) {{
  $m = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.IsGenericMethod }} | Select-Object -First 1
  $task = $m.MakeGenericMethod($t).Invoke($null, @($op))
  $task.Wait()
  $task.Result
}}
$file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync('{}')) ([Windows.Storage.StorageFile])
$stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
$decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
$bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
$res = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
$res.Text"#,
            path.to_string_lossy().replace('\'', "''")
        );
        if let Ok(output) = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output()
            .await
            && output.status.success()
        {
            return Ok(normalize_ocr_output(&String::from_utf8_lossy(
                &output.stdout,
            )));
        }
    }

    #[cfg(target_os = "macos")]
    {
        let swift_code = r#"import Vision
import AppKit
let path = CommandLine.arguments[1]
guard let img = NSImage(contentsOfFile: path),
      let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else { exit(1) }
let req = VNRecognizeTextRequest()
req.recognitionLevel = .accurate
let handler = VNImageRequestHandler(cgImage: cg)
try handler.perform([req])
let lines = (req.results ?? []).compactMap { $0.topCandidates(1).first?.string }
print(lines.joined(separator: "\n"))"#;
        if let Ok(output) = Command::new("swift")
            .args(["-e", swift_code, &path.to_string_lossy()])
            .output()
            .await
            && output.status.success()
        {
            return Ok(normalize_ocr_output(&String::from_utf8_lossy(
                &output.stdout,
            )));
        }
    }

    Err(
        "Local OCR unavailable. Install `tesseract` (`sudo apt install tesseract-ocr` on Linux) and retry."
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_trims_noise() {
        let raw = "  \nerror[E0308]: mismatched types   \n  expected u32   \n\n";
        assert_eq!(
            normalize_ocr_output(raw),
            "error[E0308]: mismatched types\n  expected u32"
        );
    }
}
