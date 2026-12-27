//! Отправка нажатий в окно, которое в фокусе.

use crate::keyboard::{Code, Mods};
use crate::layout::vk;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const EXTENDED: [u16; 13] =
    [vk::PRIOR, vk::NEXT, vk::END, vk::HOME, vk::LEFT, vk::UP, vk::RIGHT, vk::DOWN, vk::INSERT, vk::DELETE, vk::SNAPSHOT, vk::LWIN, VK_RWIN.0];

fn event(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: scan, dwFlags: flags, ..Default::default() } } }
}

fn press(vk: u16, up: bool, hkl: HKL) -> INPUT {
    let scan = unsafe { MapVirtualKeyExW(vk as u32, MAPVK_VK_TO_VSC, hkl) } as u16;
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if EXTENDED.contains(&vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    event(vk, scan, flags)
}

/// Нажатие с модификаторами: они опускаются перед клавишей и поднимаются сразу после.
fn chord(vk: u16, mods: Mods, hkl: HKL) -> Vec<INPUT> {
    let held: Vec<u16> = [(mods.ctrl, VK_CONTROL.0), (mods.alt, VK_MENU.0), (mods.win, VK_LWIN.0), (mods.shift, VK_SHIFT.0)]
        .into_iter()
        .filter_map(|(on, v)| on.then_some(v))
        .collect();
    let mut out: Vec<_> = held.iter().map(|&v| press(v, false, hkl)).collect();
    out.extend([press(vk, false, hkl), press(vk, true, hkl)]);
    out.extend(held.iter().rev().map(|&v| press(v, true, hkl)));
    out
}

/// Клавиша, на которой символ стоит в этой раскладке: (код, нужен ли Shift).
/// `None` — нужен AltGr, это мёртвая клавиша или символа нет: тогда печатаем его как Юникод.
fn key_for(c: char, hkl: HKL) -> Option<(u16, bool)> {
    let mut units = [0u16; 2];
    let [unit] = c.encode_utf16(&mut units) else { return None };
    let found = unsafe { VkKeyScanExW(*unit, hkl) };
    let (code, state) = ((found & 0xFF) as u16, (found >> 8) as u8);
    if found == -1 || state & !1 != 0 {
        return None;
    }
    let is_dead = unsafe { MapVirtualKeyExW(code as u32, MAPVK_VK_TO_CHAR, hkl) } & 0x8000_0000 != 0;
    (!is_dead).then_some((code, state & 1 != 0))
}

fn text_events(s: &str, hkl: HKL, caps_on: bool) -> Vec<INPUT> {
    let mut out = vec![];
    for c in s.chars() {
        if let Some((code, shift)) = key_for(c, hkl) {
            // Включённый на настоящей клавиатуре Caps Lock перевернул бы регистр.
            let shift = shift ^ (caps_on && c.is_alphabetic());
            out.extend(chord(code, Mods { shift, ..Mods::default() }, hkl));
        } else {
            for unit in c.encode_utf16(&mut [0u16; 2]) {
                out.push(event(0, *unit, KEYEVENTF_UNICODE));
                out.push(event(0, *unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
        }
    }
    out
}

fn send(events: &[INPUT]) {
    unsafe { SendInput(events, size_of::<INPUT>() as i32) };
}

pub fn text(s: &str, hkl: HKL) {
    let caps_on = unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 != 0;
    send(&text_events(s, hkl, caps_on));
}

pub fn backspace(count: usize, hkl: HKL) {
    let one = chord(vk::BACK, Mods::default(), hkl);
    send(&one.repeat(count));
}

pub fn key(code: Code, mods: Mods, hkl: HKL) {
    let (code, extra_shift) = match code {
        Code::Vk(v) => (v, false),
        Code::Char(c) => match key_for(c, hkl) {
            Some(found) => found,
            None => return, // такого сочетания в раскладке нет
        },
    };
    send(&chord(code, Mods { shift: mods.shift || extra_shift, ..mods }, hkl));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Раскладка из тех, что уже установлены: ничего не загружаем.
    fn installed(langid: u16) -> Option<HKL> {
        let mut list = [HKL::default(); 32];
        let n = unsafe { GetKeyboardLayoutList(Some(&mut list)) } as usize;
        list[..n].iter().copied().find(|h| h.0 as usize as u16 == langid)
    }

    fn describe(events: &[INPUT]) -> Vec<(u16, u16, bool)> {
        events.iter().map(|e| unsafe { e.Anonymous.ki }).map(|k| (k.wVk.0, k.wScan, k.dwFlags.contains(KEYEVENTF_KEYUP))).collect()
    }

    #[test]
    fn plain_letter_is_a_real_key_press() {
        let Some(en) = installed(0x409) else { return };
        assert_eq!(describe(&text_events("a", en, false)), [(0x41, 0x1E, false), (0x41, 0x1E, true)]);
    }

    #[test]
    fn capital_letter_presses_shift_unless_caps_lock_is_on() {
        let Some(en) = installed(0x409) else { return };
        let codes = |caps| describe(&text_events("A", en, caps)).iter().map(|e| e.0).collect::<Vec<_>>();
        assert_eq!(codes(false), [VK_SHIFT.0, 0x41, 0x41, VK_SHIFT.0]);
        assert_eq!(codes(true), [0x41, 0x41]);
    }

    #[test]
    fn cyrillic_uses_the_key_it_lives_on_so_shortcuts_work() {
        let Some(ru) = installed(0x419) else { return };
        assert_eq!(key_for('с', ru), Some((0x43, false)), "Ctrl+С в русской раскладке — это Ctrl+C");
    }

    #[test]
    fn character_missing_from_the_layout_goes_as_unicode() {
        let Some(en) = installed(0x409) else { return };
        assert_eq!(describe(&text_events("é", en, false)), [(0, 0xE9, false), (0, 0xE9, true)]);
        assert_eq!(text_events("😀", en, false).len(), 4, "суррогатная пара");
    }
}
