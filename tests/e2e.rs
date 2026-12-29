//! Живые сценарии: собранный exe печатает касаниями в настоящее поле ввода.
//! Нужен разблокированный экран:
//!   cargo test --test e2e -- --ignored --test-threads=1

use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::mpsc;
use std::thread::sleep;
use std::time::{Duration, Instant};

use touch_keyboard::keyboard::Keyboard;
use touch_keyboard::layout::{Language, Legends};
use touch_keyboard::settings::{AutoShow, Settings};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::{EM_SETSEL, POINTER_FEEDBACK_NONE};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::Pointer::*;
use windows::Win32::UI::Shell::{NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const KB_CLASS: PCWSTR = w!("TouchKeyboardWindow");

fn ms(n: u64) {
    sleep(Duration::from_millis(n));
}

fn wait_until(what: &str, mut ok: impl FnMut() -> bool) {
    let t = Instant::now();
    while !ok() {
        assert!(t.elapsed() < Duration::from_secs(5), "не дождались: {what}");
        ms(30);
    }
}

fn touch(x: i32, y: i32, flags: POINTER_FLAGS) {
    let mut c = POINTER_TOUCH_INFO::default();
    c.pointerInfo.pointerType = PT_TOUCH;
    c.pointerInfo.pointerFlags = flags;
    c.pointerInfo.ptPixelLocation = POINT { x, y };
    unsafe { InjectTouchInput(&[c]) }.expect("InjectTouchInput");
}

fn root_at(x: i32, y: i32) -> HWND {
    unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) }
}

fn describe(hwnd: HWND) -> String {
    let (mut class, mut title, mut r) = ([0; 100], [0; 100], RECT::default());
    unsafe {
        GetClassNameW(hwnd, &mut class);
        GetWindowTextW(hwnd, &mut title);
        let _ = GetWindowRect(hwnd, &mut r);
    }
    let text = |s: &[u16]| String::from_utf16_lossy(s).trim_end_matches('\0').to_string();
    format!("{} «{}» {r:?}", text(&class), text(&title))
}

/// Касание, которое никогда не попадёт в чужое окно.
fn touch_window(owner: HWND, x: i32, y: i32, hold: u64) {
    let front = root_at(x, y);
    assert_eq!(front, owner, "под пальцем в {x},{y} чужое окно: {}", describe(front));
    touch(x, y, POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT);
    for _ in 0..hold / 20 {
        ms(20);
        touch(x, y, POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT);
    }
    touch(x, y, POINTER_FLAG_UP);
}

/// Окно с многострочным полем — «приложение», в которое печатают.
struct Target {
    frame: HWND,
    edit: HWND,
    /// Язык, который был до теста.
    was: HKL,
}

impl Target {
    fn open() -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || unsafe {
            unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
                unsafe {
                    if m == WM_SETFOCUS {
                        let _ = SetFocus(GetDlgItem(h, 1).unwrap_or_default());
                    }
                    if m == WM_COMMAND && w.0 == 3 {
                        // Вместо кнопки, прямо под пальцем, появляется поле с фокусом.
                        let edit = GetDlgItem(h, 1).unwrap();
                        let _ = SetWindowPos(edit, HWND_TOP, 0, 0, 1120, 440, SWP_SHOWWINDOW);
                        let _ = SetFocus(edit);
                    }
                    if m == WM_DESTROY {
                        PostQuitMessage(0);
                    }
                    DefWindowProcW(h, m, w, l)
                }
            }
            let inst = GetModuleHandleW(None).unwrap();
            let class = w!("TouchKeyboardE2eTarget");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: inst.into(),
                lpszClassName: class,
                hbrBackground: HBRUSH(6 as _),
                ..Default::default()
            });
            let frame =
                CreateWindowExW(WS_EX_TOPMOST, class, w!("touch-keyboard e2e"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 300, 100, 1400, 500, None, None, inst, None)
                    .unwrap();
            let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL) as u32);
            let edit = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), None, style, 220, 0, 900, 440, frame, HMENU(1 as _), inst, None).unwrap();
            for (id, name, y) in [(2, w!("Не поле"), 100), (3, w!("Открыть поле"), 270)] {
                CreateWindowExW(WINDOW_EX_STYLE(0), w!("BUTTON"), name, WS_CHILD | WS_VISIBLE, 0, y, 200, 150, frame, HMENU(id as _), inst, None).unwrap();
            }
            tx.send((frame.0 as isize, edit.0 as isize)).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        });
        let (frame, edit) = rx.recv().unwrap();
        let mut t = Target { frame: HWND(frame as _), edit: HWND(edit as _), was: HKL::default() };
        ms(300);
        t.click();
        wait_until("фокус в тестовом окне", || t.is_foreground());
        t.was = t.language();
        t.set_language(HKL(0x0409_0409 as _));
        wait_until("английский язык", || t.language().0 as usize & 0xFFFF == 0x0409);
        t
    }

    /// Мышью, а не пальцем: от касания поля открылась бы встроенная клавиатура и накрыла нашу.
    fn click(&self) {
        assert_eq!(root_at(900, 350), self.frame, "под мышью чужое окно: экран заблокирован или окно закрыто другим");
        unsafe { SetCursorPos(900, 350) }.unwrap();
        mouse(MOUSEEVENTF_LEFTDOWN);
        mouse(MOUSEEVENTF_LEFTUP);
        ms(200);
    }

    fn language(&self) -> HKL {
        unsafe { GetKeyboardLayout(GetWindowThreadProcessId(self.edit, None)) }
    }

    fn set_language(&self, language: HKL) {
        let _ = unsafe { PostMessageW(self.edit, WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(language.0 as isize)) };
        ms(200);
    }

    /// Касание поля (1) или кнопки (2 и 3). Пауза — чтобы оно не слилось с прошлым касанием.
    fn tap(&self, id: i32) {
        ms(300);
        // На узком экране Windows сдвигает окно, когда клавиатура занимает место внизу, а правый край поля за экраном.
        let mut r = RECT::default();
        unsafe { GetWindowRect(GetDlgItem(self.frame, id).unwrap(), &mut r) }.unwrap();
        touch_window(self.frame, r.left + 100, r.top + 75, 40);
        ms(1_000);
    }

    fn is_foreground(&self) -> bool {
        unsafe { GetForegroundWindow() == self.frame }
    }

    fn text(&self) -> String {
        let mut buf = [0u16; 1024];
        let n = unsafe { SendMessageW(self.edit, WM_GETTEXT, WPARAM(buf.len()), LPARAM(buf.as_mut_ptr() as isize)) };
        String::from_utf16_lossy(&buf[..n.0 as usize])
    }

    fn expect(&self, want: &str) {
        let t = Instant::now();
        while self.text() != want && t.elapsed() < Duration::from_secs(3) {
            ms(30);
        }
        assert_eq!(self.text(), want);
        assert!(self.is_foreground(), "клавиатура увела фокус");
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        self.set_language(self.was);
        unsafe {
            let _ = PostMessageW(self.frame, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        ms(200);
    }
}

/// Запущенная клавиатура и её же раскладка из библиотеки — чтобы знать, где клавиши.
struct Osk {
    child: Child,
    hwnd: HWND,
    model: Keyboard,
    config: PathBuf,
    target: Target,
}

fn command(config: &PathBuf) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_touch-keyboard"));
    c.arg("--config").arg(config).arg("--show");
    c
}

impl Osk {
    fn start(settings: Settings) -> Self {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = InitializeTouchInjection(1, TOUCH_FEEDBACK_MODE(POINTER_FEEDBACK_NONE.0 as u32));
        }
        let config = std::env::temp_dir().join(format!("touch-keyboard-e2e-{}.txt", std::process::id()));
        std::fs::write(&config, settings.to_text()).unwrap();
        assert!(unsafe { FindWindowW(KB_CLASS, None) }.is_err(), "клавиатура уже запущена: закройте её перед тестами");
        let target = Target::open();
        let child = command(&config).spawn().unwrap();
        let mut hwnd = HWND::default();
        wait_until("окно клавиатуры", || {
            hwnd = unsafe { FindWindowW(KB_CLASS, None) }.unwrap_or_default();
            unsafe { IsWindowVisible(hwnd) }.as_bool()
        });
        ms(500);
        let scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
        let mut r = RECT::default();
        unsafe { GetClientRect(hwnd, &mut r) }.unwrap();
        let languages = vec![Language::new("en-US", "ENG", "English"), Language::new("ru-RU", "РУС", "Русский")];
        let model = Keyboard::new(settings, languages, 0, Legends::us(), (r.right as f32 / scale, r.bottom as f32 / scale));
        Osk { child, hwnd, model, config, target }
    }

    fn point(&self, label: &str) -> (i32, i32) {
        let find = |s: &str| self.model.find(s);
        let i = find(label).or_else(|| find(&label.to_lowercase())).unwrap_or_else(|| panic!("нет клавиши {label}"));
        let (x, y) = self.model.keys()[i].rect.center();
        let scale = unsafe { GetDpiForWindow(self.hwnd) } as f32 / 96.0;
        let mut p = POINT { x: (x * scale) as i32, y: (y * scale) as i32 };
        let _ = unsafe { ClientToScreen(self.hwnd, &mut p) };
        (p.x, p.y)
    }

    fn hold(&self, label: &str, time: u64) {
        assert!(self.target.is_foreground(), "в фокусе чужое окно — печатать нельзя");
        let (x, y) = self.point(label);
        touch_window(self.hwnd, x, y, time);
        ms(60);
    }

    fn tap(&self, label: &str) {
        self.hold(label, 40);
    }

    fn type_keys(&self, s: &str) {
        s.chars().for_each(|c| self.tap(&if c == ' ' { "Space".into() } else { c.to_string() }));
    }
}

impl Drop for Osk {
    fn drop(&mut self) {
        // По-хорошему: так клавиатура успевает вернуть место на экране и убрать значок.
        let _ = unsafe { PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) };
        let t = Instant::now();
        while matches!(self.child.try_wait(), Ok(None)) && t.elapsed() < Duration::from_secs(3) {
            ms(50);
        }
        let _ = self.child.kill();
        let _ = std::fs::remove_file(&self.config);
    }
}

fn plain() -> Settings {
    Settings { sounds: false, auto_caps: false, autocorrect: false, ..Settings::default() }
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn typing_reaches_the_app_and_never_steals_focus() {
    let k = Osk::start(plain());
    k.type_keys("hello world");
    k.target.expect("hello world");
    k.hold("Backspace", 1_500);
    k.target.expect("");
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn latched_ctrl_runs_a_real_shortcut() {
    let k = Osk::start(plain());
    k.type_keys("abc");
    k.target.expect("abc");
    k.tap("Ctrl");
    // Не Ctrl+A: классическое многострочное поле его не понимает.
    k.tap("z");
    k.tap("x");
    k.target.expect("x");
}

fn mouse(flags: MOUSE_EVENT_FLAGS) {
    let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } };
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
}

fn press_caps_lock() {
    for flags in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
        let input = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_CAPITAL, dwFlags: flags, ..Default::default() } } };
        unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    }
    ms(200);
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn caps_lock_on_the_real_keyboard_does_not_flip_the_case() {
    let k = Osk::start(plain());
    press_caps_lock();
    k.type_keys("ab");
    let got = k.target.text();
    press_caps_lock();
    assert_eq!(got, "ab");
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn backspace_stops_when_the_mouse_is_released_elsewhere() {
    let k = Osk::start(plain());
    let long: Vec<u16> = "a".repeat(500).encode_utf16().chain([0]).collect();
    unsafe {
        SendMessageW(k.target.edit, WM_SETTEXT, WPARAM(0), LPARAM(long.as_ptr() as isize));
        SendMessageW(k.target.edit, EM_SETSEL, WPARAM(500), LPARAM(500));
    }
    let (x, y) = k.point("Backspace");
    assert_eq!(root_at(x, y), k.hwnd);
    unsafe { SetCursorPos(x, y) }.unwrap();
    mouse(MOUSEEVENTF_LEFTDOWN);
    ms(1_000);
    unsafe { SetCursorPos(900, 350) }.unwrap();
    ms(100);
    mouse(MOUSEEVENTF_LEFTUP);
    ms(300);
    let left = k.target.text().len();
    assert!((1..500).contains(&left), "удерживаемая клавиша должна стирать, осталось {left}");
    ms(1_000);
    assert_eq!(k.target.text().len(), left, "клавиша осталась нажатой");
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn long_press_types_an_accented_letter() {
    let k = Osk::start(plain());
    k.hold("a", 700);
    ms(100);
    let got = k.target.text();
    assert_eq!(got, "á", "отпущенный палец выбирает первый вариант");
}

fn work_bottom() -> i32 {
    let mut r = RECT::default();
    unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.unwrap();
    r.bottom
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn docked_keyboard_gives_the_work_area_back_on_close() {
    let before = work_bottom();
    let k = Osk::start(plain());
    let mut r = RECT::default();
    unsafe { GetWindowRect(k.hwnd, &mut r) }.unwrap();
    assert_eq!(work_bottom(), r.top, "рабочая область должна кончаться над клавиатурой");
    k.tap("Close");
    wait_until("клавиатура скрыта", || !unsafe { IsWindowVisible(k.hwnd) }.as_bool());
    wait_until("рабочая область вернулась", || work_bottom() == before);
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn docked_keyboard_leaves_the_taskbar_visible_unless_told_otherwise() {
    let taskbar = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap();
    let (free, screen) = (work_bottom(), unsafe { GetSystemMetrics(SM_CYSCREEN) });
    assert!(free < screen, "панели задач нет");
    let mut k = Osk::start(plain());
    let hwnd = k.hwnd;
    let bottom = || {
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut r) }.unwrap();
        r.bottom
    };
    assert_eq!(bottom(), free);
    assert_eq!(root_at(200, (free + screen) / 2), taskbar, "панель закрыта");
    k.press("Settings");
    k.press("Над панелью задач");
    assert_eq!(bottom(), screen);
    // Рабочая область сейчас занята самой клавиатурой, а высоту панели нужно помнить.
    k.press("Над панелью задач");
    assert_eq!(bottom(), free);
    k.tap("Close");
    command(&k.config).status().unwrap();
    k.expect_running("показ сразу после закрытия");
    assert_eq!(bottom(), free);
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn second_launch_shows_the_running_keyboard() {
    let k = Osk::start(plain());
    k.tap("Close");
    wait_until("клавиатура скрыта", || !unsafe { IsWindowVisible(k.hwnd) }.as_bool());
    let status = command(&k.config).status().unwrap();
    assert!(status.success());
    wait_until("клавиатура снова видна", || unsafe { IsWindowVisible(k.hwnd) }.as_bool());
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn close_button_keeps_the_keyboard_closed_while_the_field_has_focus() {
    let k = Osk::start(Settings { auto_show: AutoShow::Always, ..plain() });
    // Поле во весь экран над клавиатурой: любое касание, принятое за касание поля, откроет её снова.
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(k.hwnd, &mut r).unwrap();
        MoveWindow(k.target.frame, 0, 0, r.right, r.top, true).unwrap();
        MoveWindow(k.target.edit, 0, 0, r.right, r.top, true).unwrap();
    }
    ms(300);
    k.tap("Close");
    wait_until("клавиатура скрыта", || !unsafe { IsWindowVisible(k.hwnd) }.as_bool());
    ms(1_500);
    assert!(!unsafe { IsWindowVisible(k.hwnd) }.as_bool(), "клавиатура открылась снова сама");
}

impl Osk {
    fn expect_running(&mut self, step: &str) {
        ms(700);
        let status = self.child.try_wait().unwrap();
        assert!(status.is_none(), "{step}: клавиатура завершилась, {status:?}");
        assert!(unsafe { IsWindowVisible(self.hwnd) }.as_bool(), "{step}: клавиатура спряталась");
    }

    /// Нажимает и в модели тоже: дальше клавиши ищутся там, где они теперь на самом деле.
    fn press(&mut self, label: &str) {
        self.tap(label);
        let i = self.model.find(label).unwrap();
        let (x, y) = self.model.keys()[i].rect.center();
        self.model.down(1, x, y, 0);
        self.model.up(1, 40);
        self.expect_running(label);
        let scale = unsafe { GetDpiForWindow(self.hwnd) } as f32 / 96.0;
        let mut r = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut r) }.unwrap();
        self.model.resize((r.right as f32 / scale, r.bottom as f32 / scale));
    }
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn switching_languages_keeps_the_keyboard_running() {
    let mut k = Osk::start(plain());
    for i in 0..6 {
        let russian = k.target.language().0 as usize & 0xFFFF == 0x0419;
        k.model.set_language(russian as usize, Legends::us());
        k.tap(if russian { "РУС" } else { "ENG" });
        k.expect_running(&format!("язык {i}"));
        k.tap("Space");
        k.expect_running(&format!("пробел {i}"));
    }
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn switching_layouts_keeps_the_keyboard_running() {
    let mut k = Osk::start(plain());
    for layout in ["Традиционная", "Обычная", "Рукописный ввод", "Традиционная", "Рукописный ввод", "Обычная"]
    {
        k.press("Settings");
        k.press(layout);
        k.press("Settings");
    }
}

fn press_key(key: VIRTUAL_KEY) {
    for flags in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
        let ki = KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() };
        unsafe { SendInput(&[INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }], size_of::<INPUT>() as i32) };
    }
}

/// «Пуск» открывается поверх клавиатуры и поднимает над ней панель задач. Закрылся — клавиатура снова вся сверху.
#[test]
#[ignore = "нужен разблокированный экран"]
fn keyboard_is_on_top_again_after_the_start_menu_closes() {
    let k = Osk::start(plain());
    k.tap("Win");
    k.tap("Win"); // первое касание только зажимает её
    wait_until("открылся «Пуск»", || !k.target.is_foreground());
    ms(1_000);
    press_key(VK_ESCAPE);
    wait_until("«Пуск» закрылся", || k.target.is_foreground());
    ms(1_000);
    let mut r = RECT::default();
    unsafe { GetWindowRect(k.hwnd, &mut r) }.unwrap();
    for (x, y) in [(r.left + 9, r.top + 9), (r.right - 9, r.top + 9), (r.left + 9, r.bottom - 9), (r.right - 9, r.bottom - 9)] {
        assert_eq!(root_at(x, y), k.hwnd, "угол {x},{y} закрыт другим окном");
    }
}

fn tap_center(r: RECT) {
    let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    touch(x, y, POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT);
    ms(40);
    touch(x, y, POINTER_FLAG_UP);
    ms(1_000);
}

/// Значок клавиатуры среди скрытых; `None`, если их список закрыт.
fn hidden_icon() -> Option<RECT> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
        let list = uia.ElementFromHandle(FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None).ok()?).ok()?;
        let ours = uia.CreatePropertyCondition(UIA_NamePropertyId, &windows::core::VARIANT::from("Сенсорная клавиатура")).unwrap();
        let r = list.FindFirst(TreeScope_Descendants, &ours).and_then(|e| e.CurrentBoundingRectangle()).ok()?;
        (r.right > r.left).then_some(r)
    }
}

/// Касание панели задач закрывает «Пуск», но его невидимое окно остаётся: печатать надо в приложение, а не туда.
#[test]
#[ignore = "нужен разблокированный экран"]
fn keyboard_opened_from_the_tray_over_the_start_menu_types_into_the_app() {
    let k = Osk::start(plain());
    k.type_keys("ab");
    k.tap("Close");
    press_key(VK_LWIN);
    wait_until("открылся «Пуск»", || !k.target.is_foreground());
    ms(1_000);
    let icon = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: k.hwnd, uID: 1, ..Default::default() };
    // Пока значок скрыт, это место стрелки, которая открывает список скрытых.
    tap_center(unsafe { Shell_NotifyIconGetRect(&icon) }.unwrap());
    let visible = || unsafe { IsWindowVisible(k.hwnd) }.as_bool();
    if !visible() {
        let r = hidden_icon().expect("значка нет и среди скрытых");
        tap_center(r);
    }
    wait_until("клавиатура открыта", visible);
    assert!(k.target.is_foreground(), "фокус не вернулся в приложение");
    k.type_keys("c");
    k.target.expect("abc");
    // Список скрытых значков сам не закрывается, а от касания стрелки открывается снова. Следующим тестам он мешал бы.
    if let Ok(list) = unsafe { FindWindowW(w!("TopLevelWindowForOverflowXamlIsland"), None) } {
        let _ = unsafe { ShowWindow(list, SW_HIDE) };
        wait_until("список скрытых значков закрыт", || !unsafe { IsWindowVisible(list) }.as_bool());
    }
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn keyboard_opens_on_a_tap_on_the_field() {
    let k = Osk::start(Settings { auto_show: AutoShow::Always, ..plain() });
    k.tap("Close");
    k.target.tap(1);
    assert!(unsafe { IsWindowVisible(k.hwnd) }.as_bool());
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn keyboard_stays_closed_when_a_field_only_gets_the_focus() {
    let k = Osk::start(Settings { auto_show: AutoShow::Always, ..plain() });
    k.tap("Close");
    k.target.tap(3);
    assert!(!unsafe { IsWindowVisible(k.hwnd) }.as_bool(), "коснулись кнопки, а не поля");
    k.target.tap(1);
    assert!(unsafe { IsWindowVisible(k.hwnd) }.as_bool(), "а теперь самого поля");
}

/// Переключатель в браузере тоже называет себя редактируемым.
#[test]
#[ignore = "нужен разблокированный экран"]
fn keyboard_tells_a_field_on_a_page_from_a_switch() {
    let k = Osk::start(Settings { auto_show: AutoShow::Always, ..plain() });
    k.tap("Close");
    let _ = unsafe { ShowWindow(k.target.frame, SW_HIDE) };
    let dir = std::env::temp_dir().join(format!("touch-keyboard-page-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let page = dir.join("page.html");
    let html = "<title>touch-keyboard page</title><style>* { margin: 0 } button, input { display: block; width: 100vw; height: 45vh }</style>\
        <div role=radiogroup tabindex=0><button role=radio aria-checked=true>Switch</button></div><input>";
    std::fs::write(&page, html).unwrap();
    let mut browser = Command::new(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
        .arg(format!("--app=file:///{}", page.display()))
        .arg(format!("--user-data-dir={}", dir.join("profile").display()))
        .arg("--no-first-run")
        .spawn()
        .unwrap();
    let mut window = HWND::default();
    let started = Instant::now();
    while window.is_invalid() && started.elapsed() < Duration::from_secs(30) {
        ms(200);
        window = unsafe { FindWindowW(None, w!("touch-keyboard page")) }.unwrap_or_default();
    }
    unsafe { SetWindowPos(window, HWND_TOPMOST, 0, 0, 900, 600, SWP_SHOWWINDOW) }.unwrap();
    ms(3_000);
    let opens = |y| {
        touch_window(window, 400, y, 40);
        ms(1_500);
        unsafe { IsWindowVisible(k.hwnd) }.as_bool()
    };
    // Сначала поле: первое касание застаёт страницу, которую ещё никто не читал.
    let field = opens(450);
    let (x, y) = k.point("Close");
    touch_window(k.hwnd, x, y, 40);
    ms(500);
    let switch = opens(200);
    let _ = browser.kill();
    let _ = browser.wait();
    let _ = std::fs::remove_dir_all(dir);
    assert_eq!((field, switch), (true, false), "открылась ли от поля и от переключателя");
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn only_the_close_button_hides_the_keyboard() {
    let k = Osk::start(Settings { auto_show: AutoShow::Always, ..plain() });
    k.type_keys("ab");
    k.target.expect("ab");
    k.target.tap(2);
    assert!(unsafe { IsWindowVisible(k.hwnd) }.as_bool(), "клавиатура спряталась сама");
    k.tap("Close");
    ms(500);
    assert!(!unsafe { IsWindowVisible(k.hwnd) }.as_bool());
}

/// Точки экрана в прямоугольнике.
#[test]
#[ignore = "нужен разблокированный экран"]
fn locked_screen_hides_the_keyboard_until_it_is_unlocked() {
    let k = Osk::start(plain());
    let session = |event: u32| unsafe { SendMessageW(k.hwnd, WM_WTSSESSION_CHANGE, WPARAM(event as usize), LPARAM(0)) };
    let visible = || unsafe { IsWindowVisible(k.hwnd) }.as_bool();
    let free = work_bottom();
    session(WTS_SESSION_LOCK);
    assert!(!visible(), "видна на экране блокировки");
    wait_until("место на экране возвращено", || work_bottom() > free);
    command(&k.config).status().unwrap();
    ms(500);
    assert!(!visible(), "открылась на экране блокировки");
    session(WTS_SESSION_UNLOCK);
    assert!(visible(), "не вернулась после разблокировки");
    // Закрытая до блокировки сама не открывается.
    k.tap("Close");
    wait_until("клавиатура скрыта", || !visible());
    session(WTS_SESSION_LOCK);
    session(WTS_SESSION_UNLOCK);
    assert!(!visible(), "открылась сама после разблокировки");
}

fn picture(r: RECT) -> Vec<u32> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    unsafe {
        let screen = GetDC(None);
        let copy = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(copy, bitmap);
        BitBlt(copy, 0, 0, w, h, screen, r.left, r.top, SRCCOPY).unwrap();
        let points = (0..w * h).map(|i| GetPixel(copy, i % w, i / w).0).collect();
        SelectObject(copy, old);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(copy);
        ReleaseDC(None, screen);
        points
    }
}

/// Ходит за номером последнего релиза на GitHub.
#[test]
#[ignore = "нужен разблокированный экран"]
fn update_check_in_the_settings_shows_its_result() {
    let mut k = Osk::start(Settings { theme: 1, transparency: 0, ..plain() });
    k.press("Settings");
    let (x, y) = k.point(&format!("Версия {}", env!("CARGO_PKG_VERSION")));
    let status = RECT { left: x - 100, top: y - 10, right: x + 100, bottom: y + 10 };
    let version = picture(status);
    ms(1_000);
    assert!(picture(status) == version, "надпись меняется сама");
    k.tap("Проверить обновления");
    ms(10_000);
    let result = picture(status);
    assert!(result != version, "на месте версии нет результата проверки");
    ms(1_000);
    assert!(picture(status) == result, "проверка не закончилась");
    k.expect_running("проверка обновлений");
}

/// Зелёный канал фона и клавиши, когда под клавиатурой пурпурное окно: в нём самом зелёного нет.
fn green_over_magenta(transparency: u32) -> (u32, u32) {
    let k = Osk::start(Settings { theme: 1, transparency, ..plain() });
    let mut r = RECT::default();
    let green = |x: i32, y: i32| unsafe {
        let screen = GetDC(None);
        let color = GetPixel(screen, x, y).0;
        ReleaseDC(None, screen);
        (color >> 8) & 0xFF
    };
    let below = unsafe {
        GetWindowRect(k.hwnd, &mut r).unwrap();
        let style = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        let below = CreateWindowExW(style, w!("STATIC"), None, WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, None, None).unwrap();
        SetWindowPos(below, k.hwnd, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW).unwrap();
        let dc = GetDC(below);
        let brush = CreateSolidBrush(COLORREF(0xFF00FF));
        FillRect(dc, &RECT { left: 0, top: 0, right: r.right - r.left, bottom: r.bottom - r.top }, brush);
        ReleaseDC(below, dc);
        let _ = DeleteObject(brush);
        below
    };
    ms(500);
    let (x, y) = k.point("Space");
    let seen = (green((r.left + r.right) / 2, r.top + 30), green(x, y));
    let _ = unsafe { DestroyWindow(below) };
    seen
}

#[test]
#[ignore = "нужен разблокированный экран"]
fn keyboard_is_as_translucent_as_the_settings_say() {
    assert_eq!(green_over_magenta(0), (0xF3, 0xFF), "непрозрачная");
    let (background, key) = green_over_magenta(60);
    assert!((0x50..0x80).contains(&background), "фон: {background:#x}");
    assert!((0x90..0xC0).contains(&key), "клавиша лежит на фоне и просвечивает слабее: {key:#x}");
}
