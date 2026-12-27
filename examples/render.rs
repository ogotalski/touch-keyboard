//! Рисует все виды клавиатуры в PNG: `cargo run --example render -- <папка>`.

use std::path::PathBuf;
use touch_keyboard::keyboard::{Field, Keyboard};
use touch_keyboard::layout::{Language, Legends, base_height};
use touch_keyboard::settings::Settings;
use touch_keyboard::theme;
use touch_keyboard::win::render::Painter;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

fn main() -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let dir = PathBuf::from(std::env::args().nth(1).expect("папка для PNG"));
    std::fs::create_dir_all(&dir).expect("не создать папку");
    let painter = Painter::new()?;
    let shot = |name: &str, lang: usize, settings: Settings, taps: &[&str]| {
        let size = if name.contains("portrait") { (912.0, 340.0) } else { (1368.0, base_height(settings.traditional)) };
        let languages = vec![Language::new("en-US", "ENG", "English"), Language::new("ru-RU", "РУС", "Русский")];
        let theme = theme::resolve(settings.theme, false);
        let mut kb = Keyboard::new(settings, languages, lang, Legends::us(), size);
        kb.set_field(Field { before: Some(String::new()), password: false });
        for (i, label) in taps.iter().enumerate() {
            let key = &kb.keys()[kb.find(label).unwrap_or_else(|| panic!("нет {label}"))];
            let ((x, y), t) = (key.rect.center(), 10_000 * (i as u64 + 1));
            kb.down(1, x, y, t);
            kb.up(1, t + 50);
        }
        painter.save_png(&kb, theme, size, 2.0, &dir.join(format!("{name}.png")))
    };
    let base = Settings::default;
    shot("en", 0, base(), &[])?;
    shot("ru", 1, base(), &[])?;
    shot("ctrl", 0, base(), &["Shift", "Ctrl"])?;
    shot("symbols", 0, base(), &["&123"])?;
    shot("symbols2", 0, base(), &["&123", "NextPage"])?;
    shot("traditional", 0, Settings { traditional: true, ..base() }, &[])?;
    shot("symbols_ru", 1, base(), &["&123"])?;
    shot("dark", 0, Settings { theme: 2, ..base() }, &[])?;
    shot("settings", 0, base(), &["Settings"])?;
    shot("ink", 0, base(), &["Settings", "Рукописный ввод"])?;
    shot("portrait", 1, base(), &[])
}
