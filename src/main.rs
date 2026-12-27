#![windows_subsystem = "windows"]

use std::path::PathBuf;
use touch_keyboard::win::app;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

fn main() {
    let (mut config, mut show) = (None, true);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => config = args.next().map(PathBuf::from),
            "--show" => show = true,
            "--background" => show = false,
            _ => {}
        }
    }
    let config = config.unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("TouchKeyboard").join("settings.txt"));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Уже запущена — просим ту показаться и выходим.
        if let Ok(running) = FindWindowW(app::CLASS, None) {
            if show {
                let _ = PostMessageW(running, app::WM_SHOW_REQUEST, WPARAM(0), LPARAM(0));
            }
            return;
        }
        if let Err(e) = app::run(config, show) {
            MessageBoxW(None, &HSTRING::from(format!("Клавиатура не запустилась: {e}")), w!("Сенсорная клавиатура"), MB_ICONERROR);
            std::process::exit(1);
        }
    }
}
