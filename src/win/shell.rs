//! Мелочи вокруг окна: языки Windows, звуки, значок в трее, резерв места на экране, автозапуск.

use crate::keyboard::Sound;
use crate::layout::{Language, Legends};
use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result, w};

// --- языки ---

pub fn languages() -> Vec<(HKL, Language)> {
    let mut list = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut list)) } as usize;
    list[..n].iter().map(|&h| (h, describe(h))).collect()
}

fn describe(hkl: HKL) -> Language {
    let langid = hkl.0 as usize as u32 & 0xFFFF;
    let mut buffer = [0u16; 85];
    let n = unsafe { LCIDToLocaleName(langid, Some(&mut buffer), 0) } as usize;
    let tag = String::from_utf16_lossy(&buffer[..n.saturating_sub(1)]);
    let info = |kind: u32| {
        let mut buffer = [0u16; 128];
        let n = unsafe { GetLocaleInfoEx(&HSTRING::from(&tag), kind, Some(&mut buffer)) } as usize;
        String::from_utf16_lossy(&buffer[..n.saturating_sub(1)])
    };
    let native = info(LOCALE_SNATIVELANGNAME);
    let code: String = native.chars().take(3).collect::<String>().to_uppercase();
    Language::new(&tag, &code, &info(LOCALE_SNATIVEDISPLAYNAME))
}

/// Что написано на печатных клавишах в этой раскладке.
pub fn legends(hkl: HKL) -> Legends {
    let read = |vk: u32, scan: u16, held: &[VIRTUAL_KEY]| {
        let mut state = [0u8; 256];
        held.iter().for_each(|k| state[k.0 as usize] = 0x80);
        let mut out = [0u16; 8];
        // Флаг 4: не трогать состояние мёртвых клавиш в системе.
        let n = unsafe { ToUnicodeEx(vk, scan as u32, &state, &mut out, 4, hkl) };
        if n == 0 { ' ' } else { char::from_u32(out[0] as u32).unwrap_or(' ') }
    };
    let (mut keys, mut alt_gr) = (HashMap::new(), HashMap::new());
    for scan in Legends::scan_codes() {
        let vk = unsafe { MapVirtualKeyExW(scan as u32, MAPVK_VSC_TO_VK, hkl) };
        keys.insert(scan, (read(vk, scan, &[]), read(vk, scan, &[VK_SHIFT])));
        // AltGr для Windows — это Ctrl+Alt.
        let third = read(vk, scan, &[VK_CONTROL, VK_MENU]);
        if third != ' ' && !third.is_control() {
            alt_gr.insert(scan, third);
        }
    }
    Legends(keys, alt_gr)
}

/// Окно, которое получит нажатия, и его раскладка.
pub fn input_target() -> (HWND, HKL) {
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let known = unsafe { GetGUIThreadInfo(0, &mut info) }.is_ok();
    let hwnd = if known && !info.hwndFocus.is_invalid() { info.hwndFocus } else { unsafe { GetForegroundWindow() } };
    let thread = unsafe { GetWindowThreadProcessId(hwnd, None) };
    (hwnd, unsafe { GetKeyboardLayout(thread) })
}

/// Сколько места внизу экрана панель задач занимает сейчас: сложенная меньше своего окна.
pub fn taskbar_height(monitor: RECT) -> i32 {
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut hwnd = HWND::default();
        while let Ok(next) = unsafe { FindWindowExW(None, hwnd, class, None) } {
            hwnd = next;
            let (mut window, mut region) = (RECT::default(), RECT::default());
            let cut = unsafe {
                let _ = GetWindowRect(hwnd, &mut window);
                GetWindowRgnBox(hwnd, &mut region).0 > NULLREGION.0
            };
            if window.left == monitor.left && window.top < monitor.bottom && window.bottom > monitor.top {
                return visible_height(monitor, window, cut.then_some(region));
            }
        }
    }
    0
}

/// `region` — видимая часть окна панели от его угла, если видно не всё.
fn visible_height(monitor: RECT, window: RECT, region: Option<RECT>) -> i32 {
    // Панель, которая прячется сама, уезжает за край экрана.
    if window.bottom > monitor.bottom {
        return 0;
    }
    monitor.bottom - window.top - region.map_or(0, |r| r.top)
}

pub fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buffer) } as usize;
    String::from_utf16_lossy(&buffer[..n])
}

// --- звуки встроенной клавиатуры ---

pub struct Sounds([Option<Vec<u8>>; 3]);

impl Sounds {
    pub fn load() -> Self {
        let windows = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let dir = format!("{windows}\\SystemApps\\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\\InputApp\\Assets\\");
        Sounds(["KbdKeyTapModernUX.wav", "KbdFunctionModernUX.wav", "KbdSpaceBarModernUX.wav"].map(|f| std::fs::read(format!("{dir}{f}")).ok()))
    }

    pub fn play(&self, sound: Sound) {
        let i = match sound {
            Sound::Letter => 0,
            Sound::Function => 1,
            Sound::Space => 2,
        };
        if let Some(wav) = &self.0[i] {
            // Асинхронно из памяти: буфер живёт столько же, сколько приложение.
            let _ = unsafe { PlaySoundW(PCWSTR(wav.as_ptr() as _), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
        }
    }
}

// --- тема, автозапуск ---

fn personalize(value: PCWSTR) -> bool {
    let (mut data, mut size) = (1u32, 4u32);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let status = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, value, RRF_RT_REG_DWORD, None, Some(&mut data as *mut _ as _), Some(&mut size)) };
    status.is_ok() && data == 0
}

pub fn is_system_dark() -> bool {
    personalize(w!("SystemUsesLightTheme"))
}

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_NAME: PCWSTR = w!("TouchKeyboard");

pub fn is_autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let command: Vec<u16> = format!("\"{}\" --background\0", exe.display()).encode_utf16().collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME, REG_SZ.0, Some(command.as_ptr() as _), command.len() as u32 * 2);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME);
        }
    }
}

// --- значок в трее ---

pub fn tray(hwnd: HWND, message: u32, action: NOTIFY_ICON_MESSAGE) {
    let mut data = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() };
    if action != NIM_DELETE {
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = message;
        data.hIcon = keyboard_icon(is_system_dark()).unwrap_or_default();
        for (to, from) in data.szTip.iter_mut().zip("Сенсорная клавиатура\0".encode_utf16()) {
            *to = from;
        }
    }
    unsafe {
        let _ = Shell_NotifyIconW(action, &data);
        if !data.hIcon.is_invalid() {
            let _ = DestroyIcon(data.hIcon); // трей хранит свою копию
        }
    }
}

/// Уведомление от значка в трее.
pub fn notify(hwnd: HWND, title: &str, text: &str) {
    let mut data = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, uFlags: NIF_INFO, ..Default::default() };
    // Последний знак остаётся нулём.
    data.szInfoTitle[..63].iter_mut().zip(title.encode_utf16()).for_each(|(to, from)| *to = from);
    data.szInfo[..255].iter_mut().zip(text.encode_utf16()).for_each(|(to, from)| *to = from);
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

/// Глиф клавиатуры из системного шрифта, белый или чёрный под цвет панели задач.
fn keyboard_icon(dark: bool) -> Result<HICON> {
    unsafe {
        let side = GetSystemMetrics(SM_CXSMICON);
        let dc = CreateCompatibleDC(None);
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &BITMAPINFO { bmiHeader: header, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let font = CreateFontW(side, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, ANTIALIASED_QUALITY.0 as u32, 0, w!("Segoe Fluent Icons"));
        let old = (SelectObject(dc, bitmap), SelectObject(dc, font));
        SetTextColor(dc, COLORREF(0xFFFFFF));
        SetBkMode(dc, TRANSPARENT);
        let mut area = RECT { left: 0, top: 0, right: side, bottom: side };
        DrawTextW(dc, &mut [0xE765u16], &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        // Белый текст на чёрном — это и есть прозрачность; цвет заливаем сами.
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (side * side) as usize);
        for p in pixels {
            let alpha = *p & 0xFF;
            *p = alpha << 24 | if dark { alpha * 0x010101 } else { 0 };
        }
        let mask = CreateBitmap(side, side, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: bitmap, ..Default::default() });
        SelectObject(dc, old.0);
        SelectObject(dc, old.1);
        for object in [HGDIOBJ(bitmap.0), HGDIOBJ(mask.0), HGDIOBJ(font.0)] {
            let _ = DeleteObject(object);
        }
        let _ = DeleteDC(dc);
        icon
    }
}

// --- место на экране ---

/// Полоса у нижнего края, которую Windows не отдаёт развёрнутым окнам.
#[derive(Default)]
pub struct Reserve {
    active: bool,
}

impl Reserve {
    fn data(hwnd: HWND) -> APPBARDATA {
        APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uEdge: ABE_BOTTOM, ..Default::default() }
    }

    /// Освобождает всё, что ниже `top`. Место самой панели задач уже занято, поэтому просим только то, что над ней.
    pub fn set(&mut self, hwnd: HWND, message: u32, monitor: RECT, top: i32) {
        let mut data = Self::data(hwnd);
        data.uCallbackMessage = message;
        unsafe {
            if !self.active {
                self.active = SHAppBarMessage(ABM_NEW, &mut data) != 0;
            }
            data.rc = RECT { top, ..monitor };
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
            data.rc.top = top.min(data.rc.bottom);
            SHAppBarMessage(ABM_SETPOS, &mut data);
        }
    }

    pub fn clear(&mut self, hwnd: HWND) {
        if std::mem::take(&mut self.active) {
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut Self::data(hwnd)) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taskbar_height_follows_its_visible_part() {
        let screen = RECT { left: 0, top: 0, right: 2736, bottom: 1824 };
        let window = RECT { top: 1680, ..screen };
        let part = |top| Some(RECT { left: 0, top, right: 2736, bottom: 144 });
        assert_eq!(visible_height(screen, window, part(96)), 48, "сложенная");
        assert_eq!(visible_height(screen, window, part(0)), 144, "раскрывается");
        assert_eq!(visible_height(screen, window, None), 144, "раскрытая");
        assert_eq!(visible_height(screen, RECT { top: 1822, bottom: 1966, ..screen }, None), 0, "спряталась за край");
    }

    #[test]
    fn installed_languages_have_names_and_legends() {
        let list = languages();
        assert!(!list.is_empty());
        for (hkl, language) in list {
            assert_eq!(language.code.chars().count(), 3, "{language:?}");
            assert!(!language.name.is_empty());
            let Legends(keys, alt_gr) = legends(hkl);
            if language.tag == "en-US" {
                assert_eq!(Legends(keys.clone(), alt_gr.clone()), Legends::us());
            }
            if language.tag.starts_with("ru") {
                assert_eq!(language.code, "РУС");
                assert_eq!(keys[&0x10], ('й', 'Й'));
                assert_eq!(alt_gr, [(0x09, '₽')].into());
            }
        }
    }

    #[test]
    fn builtin_key_sounds_are_found() {
        assert!(Sounds::load().0.iter().all(Option::is_some));
    }
}
