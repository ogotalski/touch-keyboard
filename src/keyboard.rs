//! Поведение клавиатуры: касания и время на входе, команды на выходе. Win32 сюда не заходит.

use crate::layout::{Action, Change, GAP, Glyph, Key, Language, Legends, Mod, Page, Panel, Rect, View, upper, vk};
use crate::settings::{SIZE_RANGE, Settings};

const LONG_PRESS_MS: u64 = 300;
const REPEAT_DELAY_MS: u64 = 450;
const REPEAT_MS: u64 = 40;
const DOUBLE_TAP_MS: u64 = 400;
const DOUBLE_SPACE_MS: u64 = 700;
/// Пауза после последнего штриха, когда написанное превращается в текст.
const INK_PAUSE_MS: u64 = 900;
const CARET_STEP: (f32, f32) = (14.0, 36.0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    Vk(u16),
    /// Клавиша, на которой в текущей раскладке стоит этот символ.
    Char(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Close,
    ToggleFloat,
    Emoji,
    Voice,
    Language(usize),
    SettingsChanged,
    CheckUpdates,
    Update,
}

/// Что известно о новой версии программы.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Updates {
    #[default]
    Unknown,
    Checking,
    Latest,
    Failed,
    Available(String),
    Installing(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Letter,
    Function,
    Space,
}

pub type Stroke = Vec<(f32, f32)>;

/// Что оболочка должна сделать в ответ на касание.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Text(String),
    /// Стереть столько символов перед кареткой.
    Backspace(usize),
    Key {
        code: Code,
        mods: Mods,
    },
    Command(Cmd),
    Sound(Sound),
    /// Нужны подсказки; ответ — `set_suggestions` с тем же `seq`.
    Query {
        seq: u64,
        word: String,
        before: Vec<String>,
    },
    /// Нужно распознать штрихи; ответ — `set_ink_candidates`.
    Recognize {
        seq: u64,
        strokes: Vec<Stroke>,
    },
    /// Каретка ушла: текст перед ней неизвестен, пока его не перечитают.
    CaretMoved,
}

/// Поле ввода в фокусе. `before` — текст перед кареткой, если его удалось прочитать.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub before: Option<String>,
    pub password: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Popup {
    pub rect: Rect,
    pub items: Vec<String>,
    pub selected: Option<usize>,
    /// Список (языки) остаётся открытым и ждёт касания; варианты символа живут, пока палец на клавише.
    pub is_menu: bool,
}

impl Popup {
    pub fn item_rect(&self, i: usize) -> Rect {
        let (r, n) = (self.rect.grown(-4.0), self.items.len() as f32);
        if self.is_menu { Rect::new(r.x, r.y + r.h / n * i as f32, r.w, r.h / n) } else { Rect::new(r.x + r.w / n * i as f32, r.y, r.w / n, r.h) }
    }

    fn item_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.items.len()).find(|&i| self.item_rect(i).contains(x, y))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shift {
    Off,
    /// Сама включилась в начале предложения; действует только на буквы.
    Auto,
    Once,
    Locked,
}

#[derive(Clone, Copy, Debug, Default)]
struct Latch {
    on: bool,
    held: bool,
}

impl Latch {
    fn active(self) -> bool {
        self.on || self.held
    }
}

#[derive(Clone, Debug)]
enum Gesture {
    /// Сработает, когда палец отпустят.
    Press,
    Repeat {
        next: u64,
        code: u16,
        mods: Mods,
    },
    /// Удерживаемая клавиша традиционной раскладки печатает снова и снова.
    Retype {
        next: u64,
    },
    Alternates,
    Caret {
        last: (f32, f32),
    },
    Modifier {
        which: Mod,
        was_on: bool,
        used: bool,
    },
    Stroke(Stroke),
    Menu,
    Done,
}

#[derive(Clone, Debug)]
struct Pointer {
    id: u32,
    key: Key,
    start: (f32, f32),
    at: (f32, f32),
    since: u64,
    gesture: Gesture,
}

#[derive(Default)]
struct Ink {
    strokes: Vec<Stroke>,
    seq: u64,
    candidates: Vec<String>,
    /// Когда вставить первого кандидата.
    due: Option<u64>,
    /// Что вставлено последним: выбор другого кандидата заменит это.
    inserted: Option<String>,
}

pub struct Keyboard {
    pub settings: Settings,
    languages: Vec<Language>,
    lang: usize,
    legends: Legends,
    size: (f32, f32),
    panel: Panel,
    page: Page,
    fn_on: bool,
    shift: Shift,
    shift_held: bool,
    last_shift_tap: Option<u64>,
    ctrl: Latch,
    alt: Latch,
    alt_gr: Latch,
    win: Latch,
    keys: Vec<Key>,
    pointers: Vec<Pointer>,
    popup: Option<Popup>,
    /// Текст перед кареткой, насколько он известен; `known_start` — знаем ли, что до него ничего нет.
    before: String,
    known_start: bool,
    password: bool,
    last_space: Option<u64>,
    auto_space: bool,
    suggestions: Vec<String>,
    correction: Option<String>,
    query_seq: u64,
    ink: Ink,
    updates: Updates,
    dirty: bool,
}

impl Keyboard {
    pub fn new(settings: Settings, languages: Vec<Language>, lang: usize, legends: Legends, size: (f32, f32)) -> Self {
        let mut kb = Keyboard {
            settings,
            languages,
            lang,
            legends,
            size,
            panel: Panel::Keys,
            page: Page::Letters,
            fn_on: false,
            shift: Shift::Off,
            shift_held: false,
            last_shift_tap: None,
            ctrl: Latch::default(),
            alt: Latch::default(),
            alt_gr: Latch::default(),
            win: Latch::default(),
            keys: vec![],
            pointers: vec![],
            popup: None,
            before: String::new(),
            known_start: false,
            password: false,
            last_space: None,
            auto_space: false,
            suggestions: vec![],
            correction: None,
            query_seq: 0,
            ink: Ink::default(),
            updates: Updates::default(),
            dirty: true,
        };
        kb.rebuild();
        kb
    }

    // --- состояние для отрисовки ---

    pub fn keys(&self) -> &[Key] {
        &self.keys
    }

    pub fn find(&self, label: &str) -> Option<usize> {
        self.keys.iter().position(|k| k.label == label)
    }

    pub fn popup(&self) -> Option<&Popup> {
        self.popup.as_ref()
    }

    pub fn canvas(&self) -> Option<Rect> {
        self.view().canvas()
    }

    /// Штрихи на поле рукописного ввода, включая незаконченные.
    pub fn strokes(&self) -> impl Iterator<Item = &Stroke> {
        let live = self.pointers.iter().filter_map(|p| if let Gesture::Stroke(s) = &p.gesture { Some(s) } else { None });
        self.ink.strokes.iter().chain(live)
    }

    pub fn is_pressed(&self, key: &Key) -> bool {
        self.pointers.iter().any(|p| p.key.rect == key.rect && !matches!(p.gesture, Gesture::Done | Gesture::Stroke(_) | Gesture::Menu))
    }

    /// Над клавишей открыты её варианты.
    pub fn is_open(&self, key: &Key) -> bool {
        self.pointers.iter().any(|p| p.key.rect == key.rect && matches!(p.gesture, Gesture::Alternates))
    }

    /// Свободное место верхней полосы: за него таскают плавающую клавиатуру.
    pub fn is_grip(&self, x: f32, y: f32) -> bool {
        self.settings.floating && y < self.view().strip() && self.popup.is_none() && self.hit(x, y).is_none()
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    pub fn is_traditional(&self) -> bool {
        self.view().is_traditional()
    }

    pub fn languages(&self) -> &[Language] {
        &self.languages
    }

    pub fn language(&self) -> usize {
        self.lang
    }

    // --- события извне ---

    pub fn resize(&mut self, size: (f32, f32)) {
        self.size = size;
        self.pointers.clear();
        self.popup = None;
        self.rebuild();
    }

    pub fn set_languages(&mut self, languages: Vec<Language>) {
        self.lang = self.lang.min(languages.len().saturating_sub(1));
        self.languages = languages;
        self.rebuild();
    }

    pub fn set_language(&mut self, lang: usize, legends: Legends) {
        self.lang = lang;
        self.legends = legends;
        self.suggestions.clear();
        self.correction = None;
        self.rebuild();
    }

    /// Фокус перешёл в другое поле.
    pub fn set_field(&mut self, field: Field) {
        self.password = field.password;
        self.known_start = field.before.is_some();
        self.before = field.before.unwrap_or_default();
        self.suggestions.clear();
        self.correction = None;
        self.auto_space = false;
        self.ink.inserted = None;
        self.update_auto_shift();
        self.rebuild();
    }

    /// Текст перед кареткой перечитан после её перемещения.
    pub fn set_before(&mut self, before: String) {
        self.before = before;
        self.known_start = true;
        self.update_auto_shift();
        self.rebuild();
    }

    pub fn set_suggestions(&mut self, seq: u64, list: Vec<String>, correction: Option<String>) {
        if seq != self.query_seq || self.panel != Panel::Keys {
            return;
        }
        self.suggestions = if self.settings.suggestions { list } else { vec![] };
        self.correction = correction.filter(|_| self.settings.autocorrect);
        self.rebuild();
    }

    pub fn updates(&self) -> &Updates {
        &self.updates
    }

    pub fn set_updates(&mut self, updates: Updates) {
        self.updates = updates;
        self.rebuild();
    }

    pub fn set_ink_candidates(&mut self, seq: u64, list: Vec<String>, now: u64) {
        if seq != self.ink.seq || self.ink.strokes.is_empty() {
            return;
        }
        self.suggestions = list.clone();
        self.ink.candidates = list;
        self.ink.due = Some(now + INK_PAUSE_MS);
        self.rebuild();
    }

    /// Возвращает клавиатуру к буквам, отпускает всё нажатое. Нужно перед показом.
    pub fn reset(&mut self) {
        self.pointers.clear();
        self.popup = None;
        self.page = Page::Letters;
        self.fn_on = false;
        self.shift = Shift::Off;
        self.shift_held = false;
        (self.ctrl, self.alt, self.alt_gr, self.win) = Default::default();
        self.open_panel(Panel::Keys);
        self.update_auto_shift();
        self.rebuild();
    }

    // --- касания ---

    pub fn down(&mut self, id: u32, x: f32, y: f32, now: u64) -> Vec<Effect> {
        let mut out = vec![];
        self.pointers.retain(|p| p.id != id);
        let mut p = Pointer { id, key: Key::none(), start: (x, y), at: (x, y), since: now, gesture: Gesture::Done };

        if let Some(menu) = self.popup.as_mut().filter(|m| m.is_menu) {
            menu.selected = menu.item_at(x, y);
            if menu.selected.is_some() {
                p.gesture = Gesture::Menu;
            } else {
                self.popup = None;
            }
            self.pointers.push(p);
            self.dirty = true;
            return out;
        }

        // Второй палец пришёл раньше, чем отпустили первый: первая буква печатается первой.
        for i in 0..self.pointers.len() {
            if matches!(self.pointers[i].gesture, Gesture::Press) {
                let earlier = self.pointers[i].clone();
                self.pointers[i].gesture = Gesture::Done;
                self.release(earlier, now, &mut out);
            }
        }

        if self.canvas().is_some_and(|c| c.contains(x, y)) {
            if self.ink.strokes.is_empty() {
                self.suggestions.clear();
                self.ink.inserted = None;
            }
            self.ink.due = None;
            p.gesture = Gesture::Stroke(vec![(x, y)]);
            self.pointers.push(p);
            self.rebuild();
            return out;
        }

        let Some(i) = self.hit(x, y) else { return out };
        p.key = self.keys[i].clone();
        if self.settings.sounds {
            out.push(Effect::Sound(match p.key.action {
                Action::Char { .. } => Sound::Letter,
                Action::Space => Sound::Space,
                _ => Sound::Function,
            }));
        }
        p.gesture = match p.key.action {
            Action::None => Gesture::Done,
            Action::Mod(which) => self.press_modifier(which, now),
            Action::Vk(vk::BACK) if !self.ink.strokes.is_empty() => {
                self.clear_ink();
                Gesture::Done
            }
            Action::Vk(code) => {
                self.flush_ink(&mut out);
                let mods = self.mods();
                self.press_vk(code, mods, &mut out);
                self.finish_commit(&mut out);
                let repeats = matches!(code, vk::BACK | vk::DELETE | vk::LEFT | vk::RIGHT | vk::UP | vk::DOWN | vk::PRIOR | vk::NEXT);
                if repeats { Gesture::Repeat { next: now + REPEAT_DELAY_MS, code, mods } } else { Gesture::Press }
            }
            _ => Gesture::Press,
        };
        self.pointers.push(p);
        self.rebuild();
        out
    }

    pub fn moved(&mut self, id: u32, x: f32, y: f32, _now: u64) -> Vec<Effect> {
        let mut out = vec![];
        let Some(i) = self.pointers.iter().position(|p| p.id == id) else { return out };
        self.pointers[i].at = (x, y);
        let p = self.pointers[i].clone();
        match p.gesture {
            Gesture::Press if p.key.action == Action::Space && ((x - p.start.0).abs() > CARET_STEP.0 * 1.5 || (y - p.start.1).abs() > CARET_STEP.1) => {
                self.pointers[i].gesture = Gesture::Caret { last: p.start };
                self.drag_caret(i, &mut out);
            }
            Gesture::Caret { .. } => self.drag_caret(i, &mut out),
            Gesture::Alternates | Gesture::Menu => self.slide_popup(&p.key.rect, x, y),
            Gesture::Stroke(_) => {
                if let Gesture::Stroke(points) = &mut self.pointers[i].gesture {
                    points.push((x, y));
                    self.dirty = true;
                }
            }
            _ => {}
        }
        out
    }

    pub fn up(&mut self, id: u32, now: u64) -> Vec<Effect> {
        let mut out = vec![];
        if let Some(i) = self.pointers.iter().position(|p| p.id == id) {
            let p = self.pointers.remove(i);
            self.release(p, now, &mut out);
            self.rebuild();
        }
        out
    }

    /// Система забрала касание: ничего не вводим.
    pub fn cancel(&mut self, id: u32) {
        let Some(i) = self.pointers.iter().position(|p| p.id == id) else { return };
        match self.pointers.remove(i).gesture {
            Gesture::Alternates | Gesture::Menu => self.popup = None,
            Gesture::Modifier { which, was_on, .. } => match which {
                Mod::Shift => {
                    self.shift_held = false;
                    self.shift = Shift::Off;
                }
                other => *self.latch(other) = Latch { on: was_on, held: false },
            },
            _ => {}
        }
        self.rebuild();
    }

    pub fn tick(&mut self, now: u64) -> Vec<Effect> {
        let mut out = vec![];
        for i in 0..self.pointers.len() {
            let p = self.pointers[i].clone();
            match p.gesture {
                Gesture::Press if wants_alternates(&p) && now >= p.since + LONG_PRESS_MS => {
                    self.pointers[i].gesture = Gesture::Alternates;
                    self.open_alternates(&p);
                }
                Gesture::Press if self.repeats(&p) && now >= p.since + REPEAT_DELAY_MS => self.pointers[i].gesture = Gesture::Retype { next: now },
                _ => {}
            }
            match self.pointers[i].gesture {
                Gesture::Retype { mut next } => {
                    while now >= next {
                        self.activate(&p.key.action, now, &mut out);
                        next += REPEAT_MS;
                    }
                    self.pointers[i].gesture = Gesture::Retype { next };
                }
                Gesture::Repeat { mut next, code, mods } => {
                    while now >= next {
                        self.press_vk(code, mods, &mut out);
                        next += REPEAT_MS;
                    }
                    if let Gesture::Repeat { next: n, .. } = &mut self.pointers[i].gesture {
                        *n = next;
                    }
                }
                _ => {}
            }
        }
        if self.ink.due.is_some_and(|due| now >= due) {
            self.flush_ink(&mut out);
        }
        if !out.is_empty() {
            self.finish_commit(&mut out);
            self.rebuild();
        }
        out
    }

    /// Когда в следующий раз понадобится `tick`.
    pub fn next_deadline(&self) -> Option<u64> {
        let pointers = self.pointers.iter().filter_map(|p| match p.gesture {
            Gesture::Press if wants_alternates(p) => Some(p.since + LONG_PRESS_MS),
            Gesture::Press if self.repeats(p) => Some(p.since + REPEAT_DELAY_MS),
            Gesture::Repeat { next, .. } | Gesture::Retype { next } => Some(next),
            _ => None,
        });
        pointers.chain(self.ink.due).min()
    }

    // --- внутреннее ---

    fn view(&self) -> View<'_> {
        View {
            size: self.size,
            panel: self.panel,
            page: self.page,
            fn_on: self.fn_on,
            upper: self.shift_held || self.shift != Shift::Off,
            explicit_shift: self.explicit_shift(),
            locked: self.shift == Shift::Locked,
            ctrl: self.ctrl.active(),
            alt: self.alt.active(),
            alt_gr: self.alt_gr.active(),
            win: self.win.active(),
            settings: &self.settings,
            languages: &self.languages,
            lang: self.lang,
            legends: &self.legends,
            suggestions: &self.suggestions,
            updates: &self.updates,
        }
    }

    fn rebuild(&mut self) {
        self.keys = self.view().build();
        self.dirty = true;
    }

    fn repeats(&self, p: &Pointer) -> bool {
        self.is_traditional() && matches!(p.key.action, Action::Char { .. })
    }

    /// Клавиша под точкой; промежутки между клавишами делятся поровну.
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.keys.iter().position(|k| k.rect.grown(2.0).contains(x, y))
    }

    fn explicit_shift(&self) -> bool {
        self.shift_held || self.shift == Shift::Once
    }

    fn mods(&self) -> Mods {
        Mods { ctrl: self.ctrl.active(), alt: self.alt.active(), win: self.win.active(), shift: self.explicit_shift() }
    }

    fn latch(&mut self, which: Mod) -> &mut Latch {
        match which {
            Mod::Ctrl => &mut self.ctrl,
            Mod::Alt => &mut self.alt,
            Mod::AltGr => &mut self.alt_gr,
            Mod::Win | Mod::Shift => &mut self.win,
        }
    }

    fn press_modifier(&mut self, which: Mod, now: u64) -> Gesture {
        if which == Mod::Shift {
            let was_on = self.shift != Shift::Off;
            let double = self.last_shift_tap.is_some_and(|t| now - t < DOUBLE_TAP_MS);
            self.last_shift_tap = Some(now);
            self.shift = match self.shift {
                Shift::Locked => Shift::Off,
                _ if double && self.settings.double_tap_caps => Shift::Locked,
                Shift::Off => Shift::Once,
                Shift::Auto | Shift::Once => Shift::Off,
            };
            if self.shift == Shift::Locked {
                self.last_shift_tap = None;
            }
            self.shift_held = true;
            return Gesture::Modifier { which, was_on, used: false };
        }
        let latch = self.latch(which);
        let was_on = latch.on;
        *latch = Latch { on: !was_on, held: true };
        Gesture::Modifier { which, was_on, used: false }
    }

    fn release(&mut self, p: Pointer, now: u64, out: &mut Vec<Effect>) {
        match p.gesture {
            Gesture::Press => {
                let (dx, dy) = (p.at.0 - p.start.0, p.at.1 - p.start.1);
                let flicked = dy < -p.key.rect.h * 0.4 && dx.abs() < dy.abs();
                match p.key.flick {
                    Some(c) if flicked => {
                        self.type_char(c, now, out);
                        self.finish_commit(out);
                    }
                    _ if p.key.rect.grown(p.key.rect.h * 0.4).contains(p.at.0, p.at.1) => self.activate(&p.key.action, now, out),
                    _ => {}
                }
            }
            Gesture::Alternates => {
                let picked = self.popup.take().and_then(|m| Some(m.items[m.selected?].clone()));
                if let Some(c) = picked.and_then(|s| s.chars().next()) {
                    self.type_char(c, now, out);
                    self.finish_commit(out);
                }
            }
            Gesture::Menu => {
                if let Some(i) = self.popup.take().and_then(|m| m.selected) {
                    out.push(Effect::Command(Cmd::Language(i)));
                }
            }
            Gesture::Modifier { which: Mod::Shift, used, .. } => {
                self.shift_held = false;
                if used {
                    self.shift = Shift::Off;
                    self.update_auto_shift();
                }
            }
            Gesture::Modifier { which, was_on, used } => {
                let latch = self.latch(which);
                latch.held = false;
                if used {
                    latch.on = false;
                } else if was_on && which == Mod::Win {
                    out.push(Effect::Key { code: Code::Vk(vk::LWIN), mods: Mods::default() });
                }
            }
            Gesture::Stroke(points) => {
                self.ink.strokes.push(points);
                self.ink.seq += 1;
                out.push(Effect::Recognize { seq: self.ink.seq, strokes: self.ink.strokes.clone() });
            }
            Gesture::Repeat { .. } | Gesture::Retype { .. } | Gesture::Caret { .. } | Gesture::Done => {}
        }
    }

    fn activate(&mut self, action: &Action, now: u64, out: &mut Vec<Effect>) {
        match *action {
            Action::Char { base, shifted } => {
                self.flush_ink(out);
                let mods = self.mods();
                if mods.ctrl || mods.alt || mods.win {
                    out.push(Effect::Key { code: Code::Char(base), mods });
                    self.forget_text(out);
                } else {
                    let c = match shifted {
                        Some(s) if mods.shift => s,
                        None if base.is_alphabetic() && (self.shift_held || self.shift != Shift::Off) => upper(base),
                        _ => base,
                    };
                    self.type_char(c, now, out);
                }
                self.finish_commit(out);
            }
            Action::Space => {
                self.flush_ink(out);
                let mods = self.mods();
                if mods.ctrl || mods.alt || mods.win {
                    out.push(Effect::Key { code: Code::Char(' '), mods });
                    self.forget_text(out);
                } else {
                    self.type_char(' ', now, out);
                }
                self.finish_commit(out);
            }
            Action::CapsLock => self.shift = if self.shift == Shift::Locked { Shift::Off } else { Shift::Locked },
            Action::Fn => self.fn_on = !self.fn_on,
            Action::Page(page) => self.page = page,
            Action::Panel(panel) => self.open_panel(panel),
            // Из двух языков выбирать нечего: сразу другой.
            Action::Languages if self.languages.len() == 2 => out.push(Effect::Command(Cmd::Language(1 - self.lang))),
            Action::Languages => self.open_languages(),
            Action::Suggestion(i) => self.pick_suggestion(i, out),
            Action::Set(change) => self.change_setting(change, out),
            Action::Command(cmd) => out.push(Effect::Command(cmd)),
            Action::Vk(_) | Action::Mod(_) | Action::None => {} // уже сработали при касании
        }
    }

    fn open_panel(&mut self, panel: Panel) {
        self.panel = panel;
        if matches!(self.updates, Updates::Latest | Updates::Failed) {
            self.updates = Updates::Unknown; // к следующему разу устареет
        }
        self.suggestions.clear();
        self.clear_ink();
    }

    fn change_setting(&mut self, change: Change, out: &mut Vec<Effect>) {
        let s = &mut self.settings;
        let flip = |b: &mut bool| *b = !*b;
        match change {
            Change::Ink => return self.open_panel(Panel::Ink),
            Change::Traditional(on) => s.traditional = on,
            Change::Size(by) => s.size = s.size.saturating_add_signed(by).clamp(SIZE_RANGE.0, SIZE_RANGE.1),
            Change::TextSize(n) => s.text_size = n,
            Change::Theme(n) => s.theme = n,
            Change::Transparency(n) => s.transparency = n,
            Change::AutoShow(when) => s.auto_show = when,
            Change::KeyBackground => flip(&mut s.key_background),
            Change::CtrlInCorner => flip(&mut s.ctrl_in_corner),
            Change::Sounds => flip(&mut s.sounds),
            Change::AutoCaps => flip(&mut s.auto_caps),
            Change::DoubleTapCaps => flip(&mut s.double_tap_caps),
            Change::DoubleSpacePeriod => flip(&mut s.double_space_period),
            Change::Suggestions => flip(&mut s.suggestions),
            Change::SpaceAfterSuggestion => flip(&mut s.space_after_suggestion),
            Change::Autocorrect => flip(&mut s.autocorrect),
            Change::PushWindows => flip(&mut s.push_windows),
            Change::AboveTaskbar => flip(&mut s.above_taskbar),
        }
        self.update_auto_shift();
        out.push(Effect::Command(Cmd::SettingsChanged));
    }

    // --- всплывающие списки ---

    /// Первый вариант стоит над клавишей, остальные идут вправо; не поместились — влево; не поместились
    /// и там — вправо до края, а остаток влево.
    fn open_alternates(&mut self, p: &Pointer) {
        let (key, all) = (p.key.rect, &p.key.alternates);
        let strip = self.view().strip();
        let rows = self.keys.iter().filter(|k| k.rect.y >= strip);
        let (left, right) = rows.fold((f32::MAX, 0.0f32), |(l, r), k| (l.min(k.rect.x), r.max(k.rect.x + k.rect.w)));
        let cell = key.w + GAP;
        let fits = |room: f32| ((room + GAP) / cell + 0.01) as usize;
        let (n, to_right, to_left) = (all.len(), fits(right - key.x), fits(key.x + key.w - left));
        let before = if n <= to_right {
            0
        } else if n <= to_left {
            n - 1
        } else {
            n - to_right
        };
        let items = all[n - before..].iter().rev().chain(&all[..n - before]).cloned().collect();
        let h = key.h + 14.0;
        let rect = Rect::new(key.x - GAP / 2.0 - 4.0 - cell * before as f32, (key.y + 2.0 - h).max(5.0), cell * n as f32 + 8.0, h);
        self.popup = Some(Popup { rect, items, selected: Some(before), is_menu: false });
        self.dirty = true;
    }

    fn open_languages(&mut self) {
        let Some(key) = self.keys.iter().find(|k| k.action == Action::Languages) else { return };
        let items: Vec<_> = self.languages.iter().map(|l| l.name.clone()).collect();
        let (w, h) = (240.0, 48.0 * items.len() as f32 + 8.0);
        let x = (key.rect.x + key.rect.w - w).max(4.0);
        self.popup = Some(Popup { rect: Rect::new(x, key.rect.y - h - 6.0, w, h), items, selected: Some(self.lang), is_menu: true });
    }

    /// Палец скользит по вариантам: выбирается ближайший по горизонтали, далеко вниз — отмена.
    fn slide_popup(&mut self, key: &Rect, x: f32, y: f32) {
        let Some(m) = self.popup.as_mut() else { return };
        m.selected = if m.is_menu {
            m.item_at(x, y)
        } else if y > key.y + key.h * 1.6 {
            None
        } else {
            let r = m.rect.grown(-4.0);
            m.item_at(x.clamp(r.x, r.x + r.w - 0.1), r.y + r.h / 2.0)
        };
        self.dirty = true;
    }

    fn drag_caret(&mut self, i: usize, out: &mut Vec<Effect>) {
        let at = self.pointers[i].at;
        let Gesture::Caret { mut last } = self.pointers[i].gesture else { return };
        let mods = Mods { shift: self.explicit_shift(), ..Mods::default() };
        while (at.0 - last.0).abs() >= CARET_STEP.0 {
            let right = at.0 > last.0;
            self.press_vk(if right { vk::RIGHT } else { vk::LEFT }, mods, out);
            last.0 += if right { CARET_STEP.0 } else { -CARET_STEP.0 };
        }
        while (at.1 - last.1).abs() >= CARET_STEP.1 {
            let down = at.1 > last.1;
            self.press_vk(if down { vk::DOWN } else { vk::UP }, mods, out);
            last.1 += if down { CARET_STEP.1 } else { -CARET_STEP.1 };
        }
        self.pointers[i].gesture = Gesture::Caret { last };
        self.rebuild();
    }

    // --- текст ---

    fn press_vk(&mut self, code: u16, mut mods: Mods, out: &mut Vec<Effect>) {
        if code == vk::BACK {
            mods.shift = false;
        }
        out.push(Effect::Key { code: Code::Vk(code), mods });
        self.auto_space = false;
        match code {
            vk::BACK if mods == Mods::default() => {
                self.before.pop();
            }
            vk::RETURN if mods == Mods::default() => {
                self.before.push('\n');
                out.push(Effect::CaretMoved);
            }
            _ => self.forget_text(out),
        }
    }

    fn forget_text(&mut self, out: &mut Vec<Effect>) {
        self.before.clear();
        self.known_start = false;
        out.push(Effect::CaretMoved);
    }

    fn insert(&mut self, text: &str, out: &mut Vec<Effect>) {
        self.before.push_str(text);
        out.push(Effect::Text(text.into()));
    }

    fn erase(&mut self, count: usize, out: &mut Vec<Effect>) {
        if count > 0 {
            let keep = self.before.chars().count().saturating_sub(count);
            self.before = self.before.chars().take(keep).collect();
            out.push(Effect::Backspace(count));
        }
    }

    fn word(&self) -> &str {
        let start = self.before.char_indices().rev().take_while(|(_, c)| is_word_char(*c)).last();
        start.map_or("", |(i, _)| &self.before[i..])
    }

    fn type_char(&mut self, c: char, now: u64, out: &mut Vec<Effect>) {
        let punctuation = ".,!?;:…".contains(c);
        if std::mem::take(&mut self.auto_space) && (punctuation || c == ')') && self.before.ends_with(' ') {
            self.erase(1, out);
        }
        if (punctuation || c == ' ')
            && !self.word().is_empty()
            && let Some(fixed) = self.correction.take()
        {
            self.erase(self.word().chars().count(), out);
            self.insert(&fixed, out);
        }
        let quick = self.last_space.take().is_some_and(|t| now - t < DOUBLE_SPACE_MS);
        if c == ' ' {
            let mut tail = self.before.chars().rev();
            let after_word = tail.next() == Some(' ') && tail.next().is_some_and(|p| p.is_alphanumeric() || ")\"'»”".contains(p));
            if quick && after_word && self.settings.double_space_period && !self.password {
                self.erase(1, out);
                return self.insert(". ", out);
            }
            self.last_space = Some(now);
        }
        self.insert(&c.to_string(), out);
    }

    fn pick_suggestion(&mut self, i: usize, out: &mut Vec<Effect>) {
        let Some(chosen) = self.suggestions.get(i).cloned() else { return };
        if self.panel == Panel::Ink {
            if !self.ink.strokes.is_empty() {
                self.ink.candidates = vec![chosen];
                return self.flush_ink(out);
            }
            if let Some(old) = self.ink.inserted.take() {
                self.erase(old.chars().count(), out);
            }
            let text = chosen + " ";
            self.insert(&text, out);
            self.ink.inserted = Some(text);
            return;
        }
        self.erase(self.word().chars().count(), out);
        self.insert(&chosen, out);
        if self.settings.space_after_suggestion {
            self.insert(" ", out);
            self.auto_space = true;
        }
        self.finish_commit(out);
    }

    /// После любого ввода: одноразовые модификаторы гаснут, регистр и подсказки пересчитываются.
    fn finish_commit(&mut self, out: &mut Vec<Effect>) {
        for p in &mut self.pointers {
            if let Gesture::Modifier { used, .. } = &mut p.gesture {
                *used = true;
            }
        }
        self.last_shift_tap = None;
        if self.shift == Shift::Once {
            self.shift = Shift::Off;
        }
        (self.ctrl.on, self.alt.on, self.alt_gr.on, self.win.on) = (false, false, false, false);
        self.update_auto_shift();
        self.ask_suggestions(out);
    }

    fn update_auto_shift(&mut self) {
        if !matches!(self.shift, Shift::Off | Shift::Auto) {
            return;
        }
        let text = self.before.trim_end();
        let fresh = if text.is_empty() {
            self.known_start || self.before.ends_with('\n')
        } else {
            self.before.ends_with('\n') || (self.before.ends_with(char::is_whitespace) && text.ends_with(['.', '!', '?', '…']))
        };
        let wanted = fresh && self.settings.auto_caps && !self.password;
        self.shift = if wanted { Shift::Auto } else { Shift::Off };
    }

    fn ask_suggestions(&mut self, out: &mut Vec<Effect>) {
        self.correction = None;
        self.query_seq += 1;
        if self.panel != Panel::Keys {
            return;
        }
        if self.password || !(self.settings.suggestions || self.settings.autocorrect) {
            self.suggestions.clear();
            return;
        }
        let word = self.word().to_string();
        let sentence = self.before.rsplit(['.', '!', '?', '\n']).next().unwrap_or_default();
        let mut before: Vec<_> = sentence.split(|c| !is_word_char(c)).filter(|w| !w.is_empty()).map(String::from).collect();
        if !word.is_empty() {
            before.pop();
        }
        if word.is_empty() && before.is_empty() {
            self.suggestions.clear();
            return;
        }
        before.drain(..before.len().saturating_sub(3));
        out.push(Effect::Query { seq: self.query_seq, word, before });
    }

    // --- рукописный ввод ---

    fn clear_ink(&mut self) {
        // Номер распознавания растёт и дальше, чтобы опоздавший ответ не подошёл.
        self.ink = Ink { seq: self.ink.seq + 1, ..Ink::default() };
        self.suggestions.clear();
    }

    /// Превращает написанное в текст, не дожидаясь паузы.
    fn flush_ink(&mut self, out: &mut Vec<Effect>) {
        self.ink.due = None;
        if self.ink.strokes.is_empty() {
            return;
        }
        self.ink.strokes.clear();
        self.ink.seq += 1;
        self.dirty = true;
        if let Some(best) = std::mem::take(&mut self.ink.candidates).into_iter().next() {
            let text = best + " ";
            self.insert(&text, out);
            self.ink.inserted = Some(text);
        }
    }
}

impl Key {
    fn none() -> Self {
        Key {
            rect: Rect::default(),
            label: String::new(),
            glyph: Glyph::Blank,
            action: Action::None,
            flick: None,
            flick_in_corner: false,
            third: None,
            caption: String::new(),
            alternates: vec![],
            style: crate::layout::Style::Caption,
            align: crate::layout::Align::Center,
            on: false,
        }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || c == '\'' || c == '’'
}

/// Палец лежит на месте на клавише, у которой есть варианты.
fn wants_alternates(p: &Pointer) -> bool {
    let still = (p.at.0 - p.start.0).abs() < 14.0 && (p.at.1 - p.start.1).abs() < 14.0;
    still && matches!(p.key.action, Action::Char { .. }) && !p.key.alternates.is_empty()
}
