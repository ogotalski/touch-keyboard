//! Касания всего экрана через Raw Input: клавиатура открывается от пальца, а не от мыши или Tab.

use crate::layout::Rect;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, POINT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::POINTER_DEVICE_INFO;
use windows::Win32::UI::Input::Pointer::GetPointerDevices;
use windows::Win32::UI::Input::*;
use windows::core::Result;

const DIGITIZER: u16 = 0x0D;
const TOUCH_SCREEN: u16 = 0x04;
const DESKTOP: u16 = 0x01;
const X: u16 = 0x30;
const Y: u16 = 0x31;

struct Device {
    description: Vec<u8>,
    collection: u16,
    max: (i32, i32),
}

#[derive(Default)]
pub struct TouchWatch {
    devices: HashMap<isize, Option<Device>>,
}

impl TouchWatch {
    pub fn register(hwnd: HWND) -> Result<()> {
        let device = RAWINPUTDEVICE { usUsagePage: DIGITIZER, usUsage: TOUCH_SCREEN, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
        unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) }
    }

    /// Точка касания в пикселях основного экрана.
    pub fn point(&mut self, message: LPARAM) -> Option<POINT> {
        let mut size = 0u32;
        let header = size_of::<RAWINPUTHEADER>() as u32;
        let handle = HRAWINPUT(message.0 as _);
        unsafe { GetRawInputData(handle, RID_INPUT, None, &mut size, header) };
        // Выравнивание RAWINPUT — 8 байт.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let read = unsafe { GetRawInputData(handle, RID_INPUT, Some(buffer.as_mut_ptr() as *mut c_void), &mut size, header) };
        if read == u32::MAX || (read as usize) < size_of::<RAWINPUTHEADER>() {
            return None;
        }
        let raw = buffer.as_ptr() as *const RAWINPUT;
        unsafe {
            let head = (*raw).header;
            if head.dwType != RIM_TYPEHID.0 {
                return None;
            }
            let device = self.devices.entry(head.hDevice.0 as isize).or_insert_with(|| describe(head.hDevice)).as_ref()?;
            let hid = &raw const (*raw).data.hid;
            let report = std::slice::from_raw_parts((&raw const (*hid).bRawData) as *const u8, (*hid).dwSizeHid as usize);
            let value = |usage: u16| {
                let mut v = 0;
                let parsed = PHIDP_PREPARSED_DATA(device.description.as_ptr() as isize);
                (HidP_GetUsageValue(HidP_Input, DESKTOP, device.collection, usage, &mut v, parsed, report) == HIDP_STATUS_SUCCESS).then_some(v as f32)
            };
            let (x, y) = (value(X)? / device.max.0 as f32, value(Y)? / device.max.1 as f32);
            Some(to_screen(x, y, rotation(head.hDevice)))
        }
    }
}

/// Находит, где в отчёте устройства лежат координаты первого пальца.
fn describe(device: HANDLE) -> Option<Device> {
    unsafe {
        let mut size = 0u32;
        GetRawInputDeviceInfoW(device, RIDI_PREPARSEDDATA, None, &mut size);
        let mut description = vec![0u8; size as usize];
        if size == 0 || GetRawInputDeviceInfoW(device, RIDI_PREPARSEDDATA, Some(description.as_mut_ptr() as _), &mut size) == u32::MAX {
            return None;
        }
        let parsed = PHIDP_PREPARSED_DATA(description.as_ptr() as isize);
        let mut caps = HIDP_CAPS::default();
        if HidP_GetCaps(parsed, &mut caps) != HIDP_STATUS_SUCCESS {
            return None;
        }
        let mut count = caps.NumberInputValueCaps;
        let mut values = vec![HIDP_VALUE_CAPS::default(); count as usize];
        if HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut count, parsed) != HIDP_STATUS_SUCCESS {
            return None;
        }
        let find =
            |usage: u16| values.iter().find(|v| v.UsagePage == DESKTOP && !v.IsRange.as_bool() && v.Anonymous.NotRange.Usage == usage && v.LogicalMax > 0);
        let (x, y) = (find(X)?, find(Y)?);
        Some(Device { collection: x.LinkCollection, max: (x.LogicalMax, y.LogicalMax), description })
    }
}

/// Поворот отчётов устройства относительно экрана (DISPLAYCONFIG_ROTATION). Спрашиваем у устройства, а не у экрана:
/// у имитированных касаний координаты уже экранные.
fn rotation(device: HANDLE) -> u32 {
    let mut count = 0;
    unsafe {
        let _ = GetPointerDevices(&mut count, None);
        let mut list = vec![POINTER_DEVICE_INFO::default(); count as usize];
        let _ = GetPointerDevices(&mut count, Some(list.as_mut_ptr()));
        list.iter().find(|d| d.device == device).map_or(0, |d| d.displayOrientation)
    }
}

/// Доли сенсора → пиксели с учётом поворота экрана.
fn to_screen(x: f32, y: f32, rotation: u32) -> POINT {
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let _ = unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut mode) };
    let (x, y) = match rotation {
        2 => (y, 1.0 - x),
        3 => (1.0 - x, 1.0 - y),
        4 => (1.0 - y, x),
        _ => (x, y),
    };
    POINT { x: (x * mode.dmPelsWidth as f32) as i32, y: (y * mode.dmPelsHeight as f32) as i32 }
}

/// Отчёты сенсора идут чаще; перерыв длиннее — это уже новое касание.
const NEW_TOUCH_MS: u64 = 150;
/// Фокус, сменившийся за это время после касания, сменило касание.
const TOUCH_WINDOW_MS: u64 = 1_500;

/// Последнее касание экрана мимо клавиатуры: по нему она решает, открыться или закрыться самой.
#[derive(Default)]
pub struct Taps {
    from: POINT,
    to: POINT,
    /// Когда касались приложения.
    last: u64,
    /// Когда касались чего угодно, включая клавиатуру.
    last_report: u64,
    on_keyboard: bool,
}

impl Taps {
    /// `true`, если касание относится к приложению, а не к клавиатуре.
    pub fn report(&mut self, p: POINT, on_keyboard: bool, time: u64) -> bool {
        // Чьё касание, решает его начало: клавиатура успевает спрятаться раньше, чем палец оторвётся.
        if time - self.last_report > NEW_TOUCH_MS {
            (self.from, self.on_keyboard) = (p, on_keyboard);
        }
        self.last_report = time;
        if !self.on_keyboard {
            (self.to, self.last) = (p, time);
        }
        !self.on_keyboard
    }

    /// Точка касания, если палец не вели по экрану.
    pub fn tapped(&self, limit: i32) -> Option<POINT> {
        ((self.from.x - self.to.x).abs() < limit && (self.from.y - self.to.y).abs() < limit).then_some(self.to)
    }

    pub fn is_recent(&self, time: u64) -> bool {
        time - self.last < TOUCH_WINDOW_MS
    }

    /// Коснулись ли только что самого поля, а не чего-то, что открыло окно с полем.
    pub fn hit(&self, field: Rect, time: u64) -> bool {
        self.is_recent(time) && field.contains(self.to.x as f32, self.to.y as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELD: Rect = Rect { x: 0.0, y: 0.0, w: 2736.0, h: 1728.0 };
    const CLOSE_BUTTON: POINT = POINT { x: 2690, y: 1050 };

    #[test]
    fn tap_on_a_field_counts() {
        let mut taps = Taps::default();
        assert!(taps.report(POINT { x: 500, y: 300 }, false, 10_000));
        assert!(taps.hit(FIELD, 10_200));
        assert!(!taps.hit(FIELD, 12_000), "фокус сменился сам, намного позже");
    }

    #[test]
    fn touch_that_closed_the_keyboard_does_not_reopen_it() {
        let mut taps = Taps::default();
        assert!(!taps.report(CLOSE_BUTTON, true, 10_000));
        // Клавиатура уже спряталась, а палец ещё не оторвался.
        assert!(!taps.report(CLOSE_BUTTON, false, 10_010), "это всё то же касание");
        assert!(!taps.report(CLOSE_BUTTON, false, 10_140));
        assert!(!taps.report(CLOSE_BUTTON, false, 10_270), "продолжается от прошлого отчёта, а не от начала");
        assert!(!taps.hit(FIELD, 10_400));
        assert!(taps.report(POINT { x: 500, y: 300 }, false, 11_000), "следующее касание снова считается");
        assert!(taps.hit(FIELD, 11_100));
    }

    #[test]
    fn launching_an_app_from_the_taskbar_is_not_a_tap_on_its_field() {
        let mut taps = Taps::default();
        taps.report(POINT { x: 1300, y: 1780 }, false, 10_000);
        assert!(!taps.hit(FIELD, 10_600));
        assert!(taps.is_recent(10_600), "но открытую саму по себе клавиатуру такое касание прячет");
    }

    #[test]
    fn swipe_is_not_a_tap() {
        let mut taps = Taps::default();
        taps.report(POINT { x: 500, y: 900 }, false, 10_000);
        assert!(taps.tapped(40).is_some());
        taps.report(POINT { x: 500, y: 300 }, false, 10_050);
        assert!(taps.tapped(40).is_none());
    }

    #[test]
    fn touch_screens_of_this_machine_report_coordinates() {
        let mut count = 0;
        let item = size_of::<RAWINPUTDEVICELIST>() as u32;
        unsafe { GetRawInputDeviceList(None, &mut count, item) };
        let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
        unsafe { GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut count, item) };
        for device in list {
            let mut info = RID_DEVICE_INFO { cbSize: size_of::<RID_DEVICE_INFO>() as u32, ..Default::default() };
            let mut size = info.cbSize;
            unsafe { GetRawInputDeviceInfoW(device.hDevice, RIDI_DEVICEINFO, Some(&mut info as *mut _ as _), &mut size) };
            let is_touch = info.dwType == RIM_TYPEHID && unsafe { (info.Anonymous.hid.usUsagePage, info.Anonymous.hid.usUsage) } == (DIGITIZER, TOUCH_SCREEN);
            if is_touch {
                assert!(describe(device.hDevice).is_some(), "не нашли X и Y в отчёте сенсора");
                eprintln!("сенсорный экран разобран");
            }
        }
    }
}
