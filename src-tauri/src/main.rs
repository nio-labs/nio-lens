#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
fn configure_linux_webkit_env() {
    if std::env::var_os("WSL_DISTRO_NAME").is_some()
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
    {
        // SAFETY: Called once at process startup before spawning any threads.
        unsafe {
            if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
                std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
            }
            if std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_none() {
                std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
            }
        }
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    configure_linux_webkit_env();

    nio_lens_lib::run();
}
