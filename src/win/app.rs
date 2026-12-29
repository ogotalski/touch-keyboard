//! Окно клавиатуры: принимает касания, исполняет команды ядра, следит за местом на экране.

use super::render::Painter;
use super::shell::{self, Reserve, Sounds};
use super::touch::{Report, Taps, TouchWatch};
use super::{Mailbox, Reply, WM_REPLY, brain, focus, input, update};
use crate::keyboard::{Cmd, Effect, Field, Keyboard, Updates};
use crate::layout::{Language, Legends, base_height, strip_height};
use crate::settings::{AutoShow, Settings};
use crate::theme::{self, Theme};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::Pointer::*;
use windows::Win32::UI::Shell::{NIM_ADD, NIM_DELETE, NIM_MODIFY, NIN_BALLOONUSERCLICK};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCWSTR, Result, w};

pub const CLASS: PCWSTR = w!("TouchKeyboardWindow");
/// Другой запуск программы просит показать клавиатуру.
pub const WM_SHOW_REQUEST: u32 = WM_APP + 2;
const WM_TRAY: u32 = WM_APP + 3;
const WM_RESERVE: u32 = WM_APP + 4;
const WM_REFRESH: u32 = WM_APP + 5;

/// Из tpcshrd.h, в крейте её нет.
const WM_TABLET_QUERYSYSTEMGESTURESTATUS: u32 = 0x02CC;

const TIMER_KEYS: usize = 1;
const TIMER_LANGUAGE: usize = 2;
const TIMER_TAP: usize = 3;
const TIMER_RAISE: usize = 4;

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// Во время вложенных сообщений (SetWindowPos шлёт их сразу) приложение занято — тогда `None`.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

fn now() -> u64 {
    unsafe { GetTickCount64() }
}

struct Surface {
    hwnd: HWND,
    /// Прозрачность холста видна сквозь окно.
    glass: bool,
    target: Option<ID2D1HwndRenderTarget>,
}

impl Surface {
    fn draw(&mut self, painter: &Painter, scale: f32, paint: impl FnOnce(&ID2D1RenderTarget) -> Result<()>) -> Result<()> {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.hwnd, &mut r)? };
        let size = D2D_SIZE_U { width: r.right.max(1) as u32, height: r.bottom.max(1) as u32 };
        let target = match &self.target {
            Some(t) => {
                if unsafe { t.GetPixelSize() } != size {
                    unsafe { t.Resize(&size)? };
                }
                t.clone()
            }
            None => {
                let window = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.hwnd, pixelSize: size, presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY };
                let alpha = if self.glass { D2D1_ALPHA_MODE_PREMULTIPLIED } else { D2D1_ALPHA_MODE_IGNORE };
                let pixels = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: alpha };
                let t = unsafe { painter.d2d.CreateHwndRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: pixels, ..Default::default() }, &window)? };
                self.target = Some(t.clone());
                t
            }
        };
        let result = unsafe {
            target.SetDpi(96.0 * scale, 96.0 * scale);
            target.BeginDraw();
            let painted = paint(&target.cast()?);
            painted.and(target.EndDraw(None, None))
        };
        if result.is_err() {
            // Видеокарту сменили или драйвер перезапустился: следующий кадр создаст холст заново.
            self.target = None;
        }
        result
    }
}

struct App {
    main: Surface,
    popup: Surface,
    painter: Painter,
    kb: Keyboard,
    layouts: Vec<HKL>,
    config: PathBuf,
    scale: f32,
    theme: &'static Theme,
    sounds: Sounds,
    reserve: Reserve,
    /// Над панелью задач какой высоты стоит клавиатура.
    taskbar: i32,
    brain: Sender<brain::Ask>,
    eyes: Sender<focus::Ask>,
    replies: Receiver<Reply>,
    touches: TouchWatch,
    visible: bool,
    /// Экран заблокирован; внутри — открыть ли клавиатуру после разблокировки.
    locked: Option<bool>,
    taps: Taps,
    last_typed: u64,
    caret_pending: bool,
    /// Окно, в которое печатали до того, как коснулись трея.
    last_window: HWND,
    /// Палец, который тащит плавающее окно, и где он его взял.
    drag: Option<(u32, POINT)>,
    mailbox: Mailbox,
    /// Что запустить, когда эта программа закроется: её новую версию или установщик.
    restart: Option<PathBuf>,
}

/// Где на экране стоит клавиатура, в пикселях.
fn placement(settings: &Settings, traditional: bool, monitor: RECT, work: RECT, scale: f32) -> RECT {
    let (width, height) = ((monitor.right - monitor.left) as f32, (monitor.bottom - monitor.top) as f32);
    let base = base_height(traditional) * scale * settings.size as f32 / 100.0;
    if settings.floating {
        let h = base * 0.72;
        let w = (h * 2.75).min(width);
        let edge = 24.0 * scale;
        let (x, y) = settings.float_pos.unwrap_or((((monitor.left + monitor.right) as f32 / 2.0 - w / 2.0) as i32, (work.bottom as f32 - h - edge) as i32));
        let x = x.min(monitor.right - w as i32).max(monitor.left);
        let y = y.min(monitor.bottom - h as i32).max(monitor.top);
        return RECT { left: x, top: y, right: x + w as i32, bottom: y + h as i32 };
    }
    let bottom = if settings.above_taskbar { work.bottom } else { monitor.bottom };
    let mut h = base.min((bottom - monitor.top) as f32 - height * 0.38);
    if !traditional {
        // На узком экране клавиши упираются в ширину: лишняя высота только съела бы место.
        let dip = h / scale;
        let rows = 4.0 * (width / scale - 8.0) / 13.0;
        h = h.min((strip_height(dip, false) + rows + 4.0) * scale);
    }
    RECT { top: bottom - h.round() as i32, bottom, ..monitor }
}

impl App {
    fn apply(&mut self, effects: Vec<Effect>) {
        let (_, hkl) = shell::input_target();
        for effect in effects {
            if matches!(effect, Effect::Text(_) | Effect::Backspace(_) | Effect::Key { .. }) {
                self.last_typed = now();
                self.caret_pending = false;
            }
            match effect {
                Effect::Text(s) => input::text(&s, hkl),
                Effect::Backspace(n) => input::backspace(n, hkl),
                Effect::Key { code, mods } => input::key(code, mods, hkl),
                Effect::Sound(s) => self.sounds.play(s),
                Effect::Query { seq, word, before } => drop(self.brain.send(brain::Ask::Words { seq, tag: self.tag(), word, before })),
                Effect::Recognize { seq, strokes } => drop(self.brain.send(brain::Ask::Ink { seq, tag: self.tag(), strokes })),
                Effect::CaretMoved => {
                    self.caret_pending = true;
                    drop(self.eyes.send(focus::Ask::Caret));
                }
                Effect::Command(cmd) => self.command(cmd, hkl),
            }
        }
        self.settle();
    }

    fn tag(&self) -> String {
        self.kb.languages()[self.kb.language()].tag.clone()
    }

    fn command(&mut self, cmd: Cmd, hkl: HKL) {
        use crate::keyboard::{Code, Mods};
        let win = Mods { win: true, ..Mods::default() };
        match cmd {
            Cmd::Close => self.hide(),
            // Панель эмодзи, GIF, каомодзи, символов и буфера обмена у Windows общая с её клавиатурой.
            Cmd::Emoji => input::key(Code::Vk(VK_OEM_PERIOD.0), win, hkl),
            Cmd::Voice => input::key(Code::Vk(VK_H.0), win, hkl),
            Cmd::Language(i) => {
                let (hwnd, _) = shell::input_target();
                let _ = unsafe { PostMessageW(hwnd, WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(self.layouts[i].0 as isize)) };
            }
            Cmd::ToggleFloat => {
                self.kb.settings.floating = !self.kb.settings.floating;
                self.settings_changed();
            }
            Cmd::SettingsChanged => self.settings_changed(),
            Cmd::CheckUpdates => {
                self.kb.set_updates(Updates::Checking);
                update::check_in_background(self.mailbox.clone());
            }
            Cmd::Update => self.update(),
        }
    }

    fn settings_changed(&mut self) {
        self.save();
        self.refresh_theme();
        self.place();
    }

    fn save(&self) {
        if let Some(dir) = self.config.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Не записалось — клавиатура продолжит работать, настройка доживёт до выхода.
        let _ = std::fs::write(&self.config, self.kb.settings.to_text());
    }

    fn refresh_theme(&mut self) {
        self.theme = theme::resolve(self.kb.settings.theme, shell::is_system_dark());
    }

    // --- показ и место ---

    fn show(&mut self) {
        if let Some(reopen) = &mut self.locked {
            *reopen = true;
            return;
        }
        if !self.visible {
            self.kb.reset();
            self.kb.set_field(Field::default());
            self.refresh_languages();
            self.visible = true;
            unsafe { SetTimer(self.main.hwnd, TIMER_LANGUAGE, 250, None) };
            let _ = self.eyes.send(focus::Ask::Focus);
        }
        self.refresh_theme();
        self.place();
        self.settle();
    }

    fn hide(&mut self) {
        self.visible = false;
        self.drag = None;
        self.kb.reset();
        self.reserve.clear(self.main.hwnd);
        unsafe {
            let _ = KillTimer(self.main.hwnd, TIMER_LANGUAGE);
            let _ = ShowWindow(self.popup.hwnd, SW_HIDE);
            let _ = ShowWindow(self.main.hwnd, SW_HIDE);
        }
    }

    /// Окно поверх всех лежало бы и поверх экрана блокировки.
    fn lock(&mut self) {
        if self.locked.is_none() {
            self.locked = Some(self.visible);
            self.hide();
        }
    }

    fn unlock(&mut self) {
        if self.locked.take() == Some(true) {
            self.show();
        }
    }

    fn place(&mut self) {
        if !self.visible {
            return;
        }
        let hwnd = self.main.hwnd;
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut same) = (96, 96);
        unsafe {
            // Плавающая остаётся там, где её оставили; прижатая идёт на экран рабочего окна.
            let at = if self.kb.settings.floating { hwnd } else { GetForegroundWindow() };
            let monitor = MonitorFromWindow(at, MONITOR_DEFAULTTOPRIMARY);
            let _ = GetMonitorInfoW(monitor, &mut info);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        }
        self.scale = dpi as f32 / 96.0;
        let docked = !self.kb.settings.floating;
        self.taskbar = shell::taskbar_height(info.rcMonitor);
        let work = RECT { bottom: info.rcMonitor.bottom - self.taskbar, ..info.rcWork };
        let r = placement(&self.kb.settings, self.kb.is_traditional(), info.rcMonitor, work, self.scale);
        let corners = if docked { DWMWCP_DONOTROUND } else { DWMWCP_ROUND };
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const _ as _, size_of_val(&corners) as u32);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        if docked && self.kb.settings.push_windows {
            self.reserve.set(hwnd, WM_RESERVE, info.rcMonitor, r.top);
        } else {
            self.reserve.clear(hwnd);
        }
        self.kb.resize(((r.right - r.left) as f32 / self.scale, (r.bottom - r.top) as f32 / self.scale));
    }

    /// «Пуск» поднимает панель задач в свой слой окон, а закрывшись, оставляет её поверх нижнего края клавиатуры.
    fn raise(&self) {
        if self.visible && !self.kb.settings.floating {
            for hwnd in [self.main.hwnd, self.popup.hwnd] {
                let _ = unsafe { SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
            }
        }
    }

    fn refresh_languages(&mut self) {
        let (layouts, languages): (Vec<_>, Vec<_>) = shell::languages().into_iter().unzip();
        if layouts != self.layouts && !layouts.is_empty() {
            self.layouts = layouts;
            self.kb.set_languages(languages);
            self.kb.set_language(0, shell::legends(self.layouts[0]));
        }
        self.follow_language();
    }

    /// Раскладка у каждого окна своя: показываем ту, что действует там, куда печатаем.
    fn follow_language(&mut self) {
        let (_, hkl) = shell::input_target();
        if let Some(i) = self.layouts.iter().position(|&h| h == hkl)
            && i != self.kb.language()
        {
            let was = self.kb.is_traditional();
            self.kb.set_language(i, shell::legends(hkl));
            if self.kb.is_traditional() != was {
                self.place(); // у традиционной раскладки другая высота
            }
        }
    }

    /// Складная панель задач о себе не сообщает, и рабочая область от неё не меняется.
    fn follow_taskbar(&mut self) {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = unsafe { GetMonitorInfoW(MonitorFromWindow(self.main.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info) };
        let settings = &self.kb.settings;
        if settings.above_taskbar && !settings.floating && shell::taskbar_height(info.rcMonitor) != self.taskbar {
            self.place();
        }
    }

    /// Доводит экран и таймер до состояния ядра.
    fn settle(&mut self) {
        let hwnd = self.main.hwnd;
        unsafe {
            match self.kb.next_deadline() {
                Some(at) => drop(SetTimer(hwnd, TIMER_KEYS, at.saturating_sub(now()).max(10) as u32, None)),
                None => drop(KillTimer(hwnd, TIMER_KEYS)),
            }
        }
        if !self.kb.take_dirty() || !self.visible {
            return;
        }
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
            let Some(popup) = self.kb.popup() else {
                let _ = ShowWindow(self.popup.hwnd, SW_HIDE);
                return;
            };
            let mut origin = POINT::default();
            let _ = ClientToScreen(hwnd, &mut origin);
            let px = |v: f32| (v * self.scale).round() as i32;
            let r = popup.rect;
            let _ = SetWindowPos(self.popup.hwnd, HWND_TOPMOST, origin.x + px(r.x), origin.y + px(r.y), px(r.w), px(r.h), SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = InvalidateRect(self.popup.hwnd, None, false);
        }
    }

    fn paint(&mut self, hwnd: HWND) {
        let (kb, theme, painter) = (&self.kb, self.theme, &self.painter);
        let opacity = if self.main.glass { 1.0 - kb.settings.transparency as f32 / 100.0 } else { 1.0 };
        // Неудачный кадр не повод падать: холст пересоздастся при следующей перерисовке.
        let _ = if hwnd == self.popup.hwnd {
            let Some(popup) = kb.popup() else { return };
            self.popup.draw(painter, self.scale, |rt| painter.popup(rt, popup, kb, theme))
        } else {
            self.main.draw(painter, self.scale, |rt| painter.keyboard(rt, kb, theme, opacity))
        };
    }

    // --- касания ---

    fn pointer(&mut self, message: u32, id: u32) {
        let mut info = POINTER_INFO::default();
        if unsafe { GetPointerInfo(id, &mut info) }.is_err() {
            return;
        }
        let screen = info.ptPixelLocation;
        let mut p = screen;
        let _ = unsafe { ScreenToClient(self.main.hwnd, &mut p) };
        let (x, y) = (p.x as f32 / self.scale, p.y as f32 / self.scale);
        if let Some((finger, grip)) = self.drag
            && finger == id
        {
            unsafe {
                let _ = SetWindowPos(self.main.hwnd, None, screen.x - grip.x, screen.y - grip.y, 0, 0, SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER);
            }
            if message == WM_POINTERUP {
                self.drag = None;
                self.kb.settings.float_pos = Some((screen.x - grip.x, screen.y - grip.y));
                self.save();
            }
            return;
        }
        let effects = match message {
            WM_POINTERDOWN if !info.pointerFlags.contains(POINTER_FLAG_FIRSTBUTTON) => return,
            WM_POINTERDOWN if self.kb.is_grip(x, y) => {
                self.drag = Some((id, p));
                return;
            }
            WM_POINTERDOWN => self.kb.down(id, x, y, now()),
            WM_POINTERUPDATE => self.kb.moved(id, x, y, now()),
            _ => self.kb.up(id, now()),
        };
        self.apply(effects);
    }

    /// Касание где угодно на экране.
    fn screen_touched(&mut self, message: LPARAM) {
        let Some(p) = self.touches.point(message) else { return };
        let on_keyboard = self.visible && self.covers(p);
        match self.taps.report(p, on_keyboard, now()) {
            Report::OnKeyboard => return,
            Report::Began => drop(self.eyes.send(focus::Ask::Touch(p))),
            Report::Continues => {}
        }
        // Отчёты идут, пока палец на экране; таймер сработает, когда его уберут.
        unsafe { SetTimer(self.main.hwnd, TIMER_TAP, 180, None) };
    }

    fn covers(&self, p: POINT) -> bool {
        let mut r = RECT::default();
        unsafe { GetWindowRect(self.main.hwnd, &mut r).is_ok() && PtInRect(&r, p).as_bool() }
    }

    fn timer(&mut self, id: usize) {
        match id {
            TIMER_KEYS => {
                let effects = self.kb.tick(now());
                self.apply(effects);
            }
            TIMER_LANGUAGE => {
                self.follow_language();
                self.follow_taskbar();
                self.settle();
            }
            TIMER_RAISE => {
                let _ = unsafe { KillTimer(self.main.hwnd, TIMER_RAISE) };
                self.raise();
            }
            _ => {
                let _ = unsafe { KillTimer(self.main.hwnd, TIMER_TAP) };
                // Поле могло быть в фокусе и раньше, тогда о касании никто не сообщит.
                if self.taps.is_tap(self.tap_limit(), now()) {
                    let _ = self.eyes.send(focus::Ask::Focus);
                }
            }
        }
    }

    // --- ответы фоновых потоков ---

    fn replies(&mut self) {
        while let Ok(reply) = self.replies.try_recv() {
            match reply {
                Reply::Words { seq, list, correction } => self.kb.set_suggestions(seq, list, correction),
                Reply::Ink { seq, list } => self.kb.set_ink_candidates(seq, list, now()),
                // Если успели допечатать, прочитанное уже устарело.
                Reply::Before(text) if std::mem::take(&mut self.caret_pending) => self.kb.set_before(text),
                Reply::Before(_) => {}
                Reply::Focus(field) => self.focus_changed(field),
                Reply::NewVersion(version) => {
                    // Напоминать о той же версии каждый день незачем, она есть в меню значка.
                    let found = Updates::Available(version.clone());
                    if *self.kb.updates() != found {
                        shell::notify(self.main.hwnd, &format!("Вышла версия {version}"), "Нажмите, чтобы обновить клавиатуру.");
                    }
                    self.kb.set_updates(found);
                }
                Reply::Checked(result) => self.kb.set_updates(result),
                Reply::Updated { done: Ok(exe), .. } => {
                    self.restart = Some(exe);
                    let _ = unsafe { PostMessageW(self.main.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
                Reply::Updated { version, done: Err(e) } => {
                    shell::notify(self.main.hwnd, "Клавиатура не обновилась", &e.message());
                    self.kb.set_updates(Updates::Available(version));
                }
            }
        }
        self.settle();
    }

    fn focus_changed(&mut self, field: super::FocusInfo) {
        if !self.visible && field.touched && self.taps.is_tap(self.tap_limit(), now()) && self.may_open_itself() {
            self.show();
        }
        if now() - self.last_typed > 300 {
            self.kb.set_field(Field { before: field.before, password: field.password });
        }
    }

    /// Насколько палец может сдвинуться, чтобы это осталось касанием.
    fn tap_limit(&self) -> i32 {
        (20.0 * self.scale) as i32
    }

    fn may_open_itself(&self) -> bool {
        match self.kb.settings.auto_show {
            AutoShow::Never => false,
            AutoShow::Always => true,
            // Ноль — планшет без подключённой клавиатуры.
            AutoShow::NoKeyboard => unsafe { GetSystemMetrics(SM_CONVERTIBLESLATEMODE) == 0 },
        }
    }

    fn update(&mut self) {
        // Второе нажатие не должно начать вторую загрузку.
        let Updates::Available(version) = self.kb.updates().clone() else { return };
        self.kb.set_updates(Updates::Installing(version.clone()));
        update::install_in_background(version, self.mailbox.clone());
        self.settle();
    }

    /// Значок в трее забирает фокус себе; возвращаем его окну, в которое печатали.
    fn return_focus(&self) {
        let front = unsafe { GetForegroundWindow() };
        if (is_shell(front) || front.is_invalid() || front == self.main.hwnd) && !self.last_window.is_invalid() {
            let _ = unsafe { SetForegroundWindow(self.last_window) };
        }
    }
}

fn is_shell(hwnd: HWND) -> bool {
    // Впереди бывает и внутреннее окно панели задач.
    let window = unsafe { GetAncestor(hwnd, GA_ROOT) };
    matches!(
        shell::class_name(window).as_str(),
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow" | "TopLevelWindowForOverflowXamlIsland"
    )
}

fn tray_menu(hwnd: HWND) {
    const SHOW: usize = 1;
    const AUTOSTART: usize = 2;
    const QUIT: usize = 3;
    const UPDATE: usize = 4;
    let autostart = shell::is_autostart();
    let updates = with_app(|a| a.kb.updates().clone());
    let choice = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let check = if autostart { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING, SHOW, w!("Показать или скрыть"));
        let _ = AppendMenuW(menu, MF_STRING | check, AUTOSTART, w!("Запускать вместе с Windows"));
        if let Some(Updates::Available(version)) = updates {
            let _ = AppendMenuW(menu, MF_STRING, UPDATE, &HSTRING::from(format!("Обновить до {version}")));
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, QUIT, w!("Выход"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Без этого меню не закроется при касании мимо.
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        choice.0 as usize
    };
    with_app(|a| a.return_focus());
    match choice {
        SHOW => drop(with_app(toggle)),
        AUTOSTART => shell::set_autostart(!autostart),
        UPDATE => drop(with_app(App::update)),
        QUIT => drop(unsafe { DestroyWindow(hwnd) }),
        _ => {}
    }
}

fn toggle(a: &mut App) {
    if a.visible {
        a.hide();
    } else {
        a.return_focus();
        a.show();
    }
}

unsafe extern "system" fn foreground_changed(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    if !is_shell(hwnd) {
        with_app(|a| {
            // «Пуск» и поиск после закрытия остаются невидимыми окнами: вернув им фокус, печатали бы в никуда.
            if shell::class_name(hwnd) != "Windows.UI.Core.CoreWindow" {
                a.last_window = hwnd;
            }
            // Панель задач возвращается из слоя «Пуска» уже после смены окна, примерно через 0,1 с.
            unsafe { SetTimer(a.main.hwnd, TIMER_RAISE, 300, None) };
        });
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let id = (w.0 & 0xFFFF) as u32;
    let handled = match message {
        // Главное свойство экранной клавиатуры: касание никогда не забирает фокус.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_POINTERACTIVATE => return LRESULT(PA_NOACTIVATE as isize),
        // Без жестов пера и «удержания = правая кнопка»: они задерживают касания.
        WM_TABLET_QUERYSYSTEMGESTURESTATUS => return LRESULT(0x0001_0219),
        WM_ERASEBKGND => return LRESULT(1),
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP => with_app(|a| a.pointer(message, id)),
        WM_POINTERCAPTURECHANGED => with_app(|a| {
            a.kb.cancel(id);
            a.settle();
        }),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            unsafe { BeginPaint(hwnd, &mut ps) };
            with_app(|a| a.paint(hwnd));
            let _ = unsafe { EndPaint(hwnd, &ps) };
            Some(())
        }
        WM_TIMER => with_app(|a| a.timer(w.0)),
        WM_INPUT => {
            with_app(|a| a.screen_touched(l));
            None // WM_INPUT обязан дойти до DefWindowProc
        }
        WM_REPLY => with_app(|a| a.replies()),
        WM_SHOW_REQUEST => with_app(|a| a.show()),
        WM_TRAY => match l.0 as u32 {
            WM_LBUTTONUP => with_app(toggle),
            NIN_BALLOONUSERCLICK => with_app(App::update),
            WM_RBUTTONUP => {
                tray_menu(hwnd);
                Some(())
            }
            _ => Some(()),
        },
        // Делаем после того, как Windows закончит рассылку: сейчас приложение может быть занято.
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            let _ = unsafe { PostMessageW(hwnd, WM_REFRESH, WPARAM((message == WM_DISPLAYCHANGE) as usize), LPARAM(0)) };
            None
        }
        WM_REFRESH => with_app(|a| {
            a.refresh_theme();
            shell::tray(a.main.hwnd, WM_TRAY, NIM_MODIFY);
            if w.0 != 0 {
                a.place();
            }
            let _ = unsafe { InvalidateRect(a.main.hwnd, None, false) };
            a.settle();
        }),
        WM_WTSSESSION_CHANGE => match w.0 as u32 {
            WTS_SESSION_LOCK => with_app(App::lock),
            WTS_SESSION_UNLOCK => with_app(App::unlock),
            _ => None,
        },
        WM_DESTROY => {
            with_app(|a| {
                a.reserve.clear(a.main.hwnd);
                shell::tray(a.main.hwnd, WM_TRAY, NIM_DELETE);
            });
            unsafe { PostQuitMessage(0) };
            Some(())
        }
        _ if message == taskbar_created() => {
            shell::tray(hwnd, WM_TRAY, NIM_ADD);
            Some(())
        }
        _ => None,
    };
    if handled.is_some() { LRESULT(0) } else { unsafe { DefWindowProcW(hwnd, message, w, l) } }
}

/// Пустая область размытия включает прозрачность отдельных точек, а само размытие — нет.
fn make_translucent(hwnd: HWND) -> Result<()> {
    unsafe {
        let nothing = CreateRectRgn(0, 0, -1, -1);
        let blur = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION, fEnable: true.into(), hRgnBlur: nothing, ..Default::default() };
        let result = DwmEnableBlurBehindWindow(hwnd, &blur);
        let _ = DeleteObject(nothing);
        result
    }
}

/// Проводник перезапустился и забыл значок.
fn taskbar_created() -> u32 {
    thread_local!(static MESSAGE: u32 = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    MESSAGE.with(|m| *m)
}

pub fn run(config: PathBuf, show: bool) -> Result<()> {
    unsafe {
        let _ = EnableMouseInPointer(true);
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        for class in [CLASS, w!("TouchKeyboardPopup")] {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            });
        }
        let create = |class: PCWSTR| {
            let style = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            CreateWindowExW(style, class, w!("Сенсорная клавиатура"), WS_POPUP, 0, 0, 10, 10, None, None, instance, None)
        };
        let (hwnd, popup) = (create(CLASS)?, create(w!("TouchKeyboardPopup"))?);
        for window in [hwnd, popup] {
            let off = BOOL(0);
            for feedback in 1..=11 {
                let _ = SetWindowFeedbackSetting(window, FEEDBACK_TYPE(feedback), 0, size_of::<BOOL>() as u32, Some(&off as *const _ as _));
            }
        }
        let corners = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(popup, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const _ as _, size_of_val(&corners) as u32);

        let settings = Settings::parse(&std::fs::read_to_string(&config).unwrap_or_default());
        let (tx, replies) = channel();
        let mailbox = Mailbox::new(tx, hwnd);
        let (layouts, mut languages): (Vec<_>, Vec<_>) = shell::languages().into_iter().unzip();
        if languages.is_empty() {
            languages.push(Language::new("en-US", "ENG", "English"));
        }
        let legends = layouts.first().map_or_else(Legends::us, |&h| shell::legends(h));
        let app = App {
            main: Surface { hwnd, glass: make_translucent(hwnd).is_ok(), target: None },
            popup: Surface { hwnd: popup, glass: false, target: None },
            painter: Painter::new()?,
            theme: theme::resolve(settings.theme, shell::is_system_dark()),
            kb: Keyboard::new(settings, languages, 0, legends, (1368.0, base_height(false))),
            layouts,
            config,
            scale: 1.0,
            sounds: Sounds::load(),
            reserve: Reserve::default(),
            taskbar: 0,
            brain: brain::start(mailbox.clone()),
            eyes: focus::start(mailbox.clone()),
            replies,
            touches: TouchWatch::default(),
            visible: false,
            locked: None,
            taps: Taps::default(),
            last_typed: 0,
            caret_pending: false,
            last_window: GetForegroundWindow(),
            drag: None,
            mailbox,
            restart: None,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        // Без сенсорного экрана клавиатура просто не открывается сама.
        let _ = TouchWatch::register(hwnd);
        let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        shell::tray(hwnd, WM_TRAY, NIM_ADD);
        with_app(|a| update::start(a.mailbox.clone()));
        // У сборки с uiAccess прав больше, чем у Проводника, и его сообщение отбросили бы.
        let _ = ChangeWindowMessageFilterEx(hwnd, taskbar_created(), MSGFLT_ALLOW, None);
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        if show {
            with_app(|a| a.show());
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
    // Иначе COM-объекты освобождались бы уже при выгрузке процесса, а там можно зависнуть.
    let restart = APP.with(|a| a.take()).and_then(|a| Some((a.restart?, a.config, a.visible)));
    if let Some((new, config, visible)) = restart {
        let show = if visible { "--show" } else { "--background" };
        if cfg!(feature = "uiaccess") {
            update::run_installer(&new, &std::env::current_exe()?, &config, show)?;
        } else {
            std::process::Command::new(new).arg("--config").arg(config).arg(show).spawn()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SURFACE: RECT = RECT { left: 0, top: 0, right: 2736, bottom: 1824 };
    const WORK: RECT = RECT { bottom: 1728, ..SURFACE };

    /// Встроенная закрывает панель задач.
    fn over_taskbar() -> Settings {
        Settings { above_taskbar: false, ..Settings::default() }
    }

    #[test]
    fn docked_keyboard_stands_on_the_taskbar_without_shrinking() {
        let r = placement(&Settings::default(), false, SURFACE, RECT { bottom: 1776, ..SURFACE }, 2.0);
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 950, 2736, 1776));
    }

    #[test]
    fn docked_keyboard_matches_the_builtin_one_on_surface() {
        let r = placement(&over_taskbar(), false, SURFACE, WORK, 2.0);
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 998, 2736, 1824));
    }

    #[test]
    fn traditional_keyboard_matches_the_builtin_one_on_surface() {
        assert_eq!(placement(&over_taskbar(), true, SURFACE, WORK, 2.0).top, 912);
    }

    #[test]
    fn portrait_keyboard_is_no_taller_than_its_keys() {
        let portrait = RECT { right: 1824, bottom: 2736, ..SURFACE };
        let r = placement(&Settings::default(), false, portrait, portrait, 2.0);
        let height = r.bottom - r.top;
        assert!((600..700).contains(&height), "{height}");
    }

    #[test]
    fn huge_keyboard_leaves_room_for_the_app() {
        let r = placement(&Settings { size: 150, traditional: true, ..Settings::default() }, true, SURFACE, WORK, 2.0);
        assert!(r.top >= 1824 * 38 / 100);
    }

    #[test]
    fn floating_keyboard_stays_on_screen() {
        let lost = Settings { floating: true, float_pos: Some((9000, -500)), ..Settings::default() };
        let r = placement(&lost, false, SURFACE, WORK, 2.0);
        assert!(r.left >= 0 && r.right <= 2736 && r.top >= 0 && r.bottom <= 1824, "{r:?}");
    }
}
