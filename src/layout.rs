//! Раскладки как данные: что где лежит, что написано и что делает. Единицы — DIP.

use crate::keyboard::Cmd;
use crate::settings::{AutoShow, Settings};
use crate::theme::THEMES;
use std::collections::HashMap;

/// Коды виртуальных клавиш Windows, которые нужны ядру.
pub mod vk {
    pub const BACK: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const RETURN: u16 = 0x0D;
    pub const ESCAPE: u16 = 0x1B;
    pub const PRIOR: u16 = 0x21;
    pub const NEXT: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const SNAPSHOT: u16 = 0x2C;
    pub const INSERT: u16 = 0x2D;
    pub const DELETE: u16 = 0x2E;
    pub const LWIN: u16 = 0x5B;
    pub const F1: u16 = 0x70;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Rect { x, y, w, h }
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn grown(&self, by: f32) -> Self {
        Rect::new(self.x - by, self.y - by, self.w + by * 2.0, self.h + by * 2.0)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// Язык ввода из списка Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Language {
    pub tag: String,
    pub code: String,
    pub name: String,
}

impl Language {
    pub fn new(tag: &str, code: &str, name: &str) -> Self {
        Language { tag: tag.into(), code: code.into(), name: name.into() }
    }

    /// Ряды букв сенсорной раскладки; для остальных языков показываем традиционную из самой Windows.
    fn letters(&self) -> Option<[&'static str; 3]> {
        match self.tag.split('-').next().unwrap_or_default() {
            "en" => Some(["qwertyuiop", "asdfghjkl", "zxcvbnm"]),
            "de" => Some(["qwertzuiopü", "asdfghjklöä", "yxcvbnm"]),
            "ru" => Some(["йцукенгшщзх", "фывапролджэ", "ячсмитьбю"]),
            _ => None,
        }
    }
}

/// Символы физических клавиш (скан-код → обычный и с Shift) для традиционной раскладки.
#[derive(Clone, Debug, PartialEq)]
pub struct Legends(pub HashMap<u16, (char, char)>);

/// Скан-коды печатных клавиш по рядам.
const SCAN_ROWS: [&[u16]; 4] = [
    &[0x29, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D],
    &[0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x2B],
    &[0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28],
    &[0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35],
];

impl Legends {
    pub fn scan_codes() -> impl Iterator<Item = u16> {
        SCAN_ROWS.iter().flat_map(|r| r.iter().copied())
    }

    pub fn us() -> Self {
        let base = "`1234567890-=qwertyuiop[]\\asdfghjkl;'zxcvbnm,./";
        let shifted = "~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:\"ZXCVBNM<>?";
        Legends(Self::scan_codes().zip(base.chars().zip(shifted.chars())).collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Letters,
    Symbols,
    MoreSymbols,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Keys,
    Settings,
    Ink,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mod {
    Shift,
    Ctrl,
    Alt,
    Win,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Traditional(bool),
    Ink,
    Size(i32),
    TextSize(usize),
    Theme(usize),
    AutoShow(AutoShow),
    KeyBackground,
    Sounds,
    AutoCaps,
    DoubleTapCaps,
    DoubleSpacePeriod,
    Suggestions,
    SpaceAfterSuggestion,
    Autocorrect,
    PushWindows,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    None,
    /// Символ; `shifted` — что даёт явный Shift, если это не просто заглавная буква.
    Char {
        base: char,
        shifted: Option<char>,
    },
    Space,
    Vk(u16),
    Mod(Mod),
    CapsLock,
    Fn,
    Page(Page),
    Panel(Panel),
    Languages,
    Suggestion(usize),
    Set(Change),
    Command(Cmd),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    /// Показать `label`.
    Text,
    Blank,
    /// Символ шрифта Segoe Fluent Icons.
    Icon(char),
    WinLogo,
    EmojiPlus,
    Float,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Letter,
    Function,
    Toolbar,
    Suggestion,
    /// Кнопка настроек; включённая подсвечена.
    Option,
    Caption,
    Swatch(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub rect: Rect,
    /// Имя клавиши; для `Glyph::Text` оно же надпись.
    pub label: String,
    pub glyph: Glyph,
    pub action: Action,
    /// Мелкий символ: вводится взмахом вверх и первым стоит в списке удержания.
    pub flick: Option<char>,
    /// Мелкий символ в углу (цифры над буквами), а не над основным.
    pub flick_in_corner: bool,
    /// Подпись действия сочетания, пока включён Ctrl.
    pub caption: String,
    pub alternates: Vec<String>,
    pub style: Style,
    pub align: Align,
    /// Подсвечена: включённый модификатор, выбранная настройка.
    pub on: bool,
}

/// Всё, от чего зависит вид клавиатуры.
pub struct View<'a> {
    pub size: (f32, f32),
    pub panel: Panel,
    pub page: Page,
    pub fn_on: bool,
    pub upper: bool,
    pub explicit_shift: bool,
    pub locked: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub win: bool,
    pub settings: &'a Settings,
    pub languages: &'a [Language],
    pub lang: usize,
    pub legends: &'a Legends,
    pub suggestions: &'a [String],
}

const GAP: f32 = 4.0;
/// Высота стандартной клавиатуры и её верхней полосы.
pub const BASE_HEIGHT: f32 = 413.0;
const STRIP: f32 = 52.0;

pub fn strip_height(height: f32) -> f32 {
    STRIP * (height / BASE_HEIGHT).clamp(0.7, 1.2)
}

fn key(label: impl Into<String>, action: Action) -> Key {
    Key {
        rect: Rect::default(),
        label: label.into(),
        glyph: Glyph::Text,
        action,
        flick: None,
        flick_in_corner: false,
        caption: String::new(),
        alternates: vec![],
        style: Style::Function,
        align: Align::Center,
        on: false,
    }
}

impl Key {
    fn icon(mut self, c: char) -> Self {
        self.glyph = Glyph::Icon(c);
        self
    }
    fn glyph(mut self, g: Glyph) -> Self {
        self.glyph = g;
        self
    }
    fn align(mut self, a: Align) -> Self {
        self.align = a;
        self
    }
    fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    fn style(mut self, s: Style) -> Self {
        self.style = s;
        self
    }
}

type Row = Vec<(f32, Key)>;

/// Раскладывает ряды по общей сетке и центрирует её по ширине.
fn place(rows: Vec<Row>, units: f32, top: f32, size: (f32, f32), square: bool, out: &mut Vec<Key>) {
    let pitch = (size.1 - top - GAP) / rows.len() as f32;
    let mut unit = (size.0 - GAP * 2.0) / units;
    if square {
        unit = unit.min(pitch);
    }
    let left = (size.0 - unit * units + GAP) / 2.0;
    for (i, row) in rows.into_iter().enumerate() {
        let mut x = left;
        for (w, mut k) in row {
            k.rect = Rect::new(x, top + pitch * i as f32, unit * w - GAP, pitch - GAP);
            x += unit * w;
            out.push(k);
        }
    }
}

impl View<'_> {
    pub fn is_traditional(&self) -> bool {
        self.settings.traditional || self.languages[self.lang].letters().is_none()
    }

    pub fn canvas(&self) -> Option<Rect> {
        let top = strip_height(self.size.1);
        (self.panel == Panel::Ink).then(|| Rect::new(GAP * 2.0, top, self.size.0 * 0.8, self.size.1 - top - GAP * 2.0))
    }

    pub fn build(&self) -> Vec<Key> {
        let mut out = self.toolbar();
        let top = strip_height(self.size.1);
        match self.panel {
            Panel::Settings => place(self.settings_rows(), 13.0, top, self.size, false, &mut out),
            Panel::Ink => self.ink_keys(&mut out),
            Panel::Keys if self.page != Page::Letters => place(self.symbol_rows(), 13.0, top, self.size, true, &mut out),
            Panel::Keys if self.is_traditional() => place(self.traditional_rows(), 16.0, top, self.size, false, &mut out),
            Panel::Keys => place(self.letter_rows(), 13.0, top, self.size, true, &mut out),
        }
        out
    }

    fn toolbar(&self) -> Vec<Key> {
        let strip = strip_height(self.size.1);
        let step = strip * 0.79;
        let side = step - 1.0;
        let y = (strip - side) / 2.0;
        let button = |x: f32, mut k: Key| {
            k.rect = Rect::new(x, y, side, side);
            k.style(Style::Toolbar)
        };
        let w = self.size.0;
        let float_icon = if self.settings.floating { Glyph::Icon('\u{E90E}') } else { Glyph::Float };
        let menu = if self.panel == Panel::Keys { Panel::Settings } else { Panel::Keys };
        let mut out = vec![
            button(GAP, key("Settings", Action::Panel(menu)).icon('\u{E713}').on(self.panel == Panel::Settings)),
            button(GAP + step, key("Emoji", Action::Command(Cmd::Emoji)).glyph(Glyph::EmojiPlus)),
            button(w - GAP - step * 2.0 + 1.0, key("Float", Action::Command(Cmd::ToggleFloat)).glyph(float_icon)),
            button(w - GAP - side, key("Close", Action::Command(Cmd::Close)).icon('\u{E711}')),
        ];
        let (left, right) = (GAP * 2.0 + step * 2.0, w - GAP * 2.0 - step * 2.0);
        let shown = self.suggestions.len().min(((right - left) / 130.0) as usize);
        if shown > 0 && self.panel != Panel::Settings {
            let cell = ((right - left) / shown as f32).min(240.0);
            let start = (w - cell * shown as f32) / 2.0;
            for (i, s) in self.suggestions.iter().take(shown).enumerate() {
                let mut k = key(s.clone(), Action::Suggestion(i)).style(Style::Suggestion);
                k.rect = Rect::new((start + cell * i as f32).max(left), y, cell - GAP, side);
                out.push(k);
            }
        }
        out
    }

    /// Клавиша с символом: регистр, верхний символ и варианты удержания.
    fn char_key(&self, base: char, shifted: Option<char>, digit: Option<char>) -> Key {
        let is_letter = base.is_alphabetic();
        let case = |c: char| if self.upper && is_letter { upper(c) } else { c };
        let (main, flick) = match shifted {
            Some(s) if self.explicit_shift => (s, Some(base)),
            Some(s) => (base, Some(s)),
            None => (case(base), digit),
        };
        let mut k = key(main, Action::Char { base, shifted }).style(Style::Letter);
        k.flick = flick;
        k.flick_in_corner = digit.is_some();
        k.alternates = flick.into_iter().chain(alternates(base).chars().map(case)).map(String::from).collect();
        if self.ctrl {
            // Сочетания живут на физических местах латинских букв, поэтому ы — это тоже «всё».
            k.caption = match base {
                'z' | 'я' => "Отменить",
                'x' | 'ч' => "Вырезать",
                'c' | 'с' => "Копировать",
                'v' | 'м' => "Вставить",
                'a' | 'ф' => "Выделить всё",
                _ => "",
            }
            .into();
        }
        k
    }

    fn shift(&self, align: Align) -> Key {
        key("Shift", Action::Mod(Mod::Shift)).icon('\u{E752}').align(align).on(self.upper || self.explicit_shift)
    }

    fn modifiers(&self) -> Vec<(f32, Key)> {
        vec![
            (1.0, key("Ctrl", Action::Mod(Mod::Ctrl)).on(self.ctrl)),
            (1.0, key("Win", Action::Mod(Mod::Win)).glyph(Glyph::WinLogo).on(self.win)),
            (1.0, key("Alt", Action::Mod(Mod::Alt)).on(self.alt)),
        ]
    }

    fn language_key(&self) -> Key {
        key(self.languages[self.lang].code.clone(), Action::Languages)
    }

    fn letter_rows(&self) -> Vec<Row> {
        let letters = self.languages[self.lang].letters().expect("вызывается только для языков с сенсорной раскладкой");
        let wide = letters[0].chars().count() > 10;
        let edge = if wide { 1.0 } else { 1.5 };
        let plain = |c: char| (1.0, self.char_key(c, None, None));
        let pair = |a: char, b: char| (1.0, self.char_key(a, Some(b), None));

        let mut top: Row = vec![(1.0, key("Esc", Action::Vk(vk::ESCAPE)))];
        let digits = "1234567890".chars().map(Some).chain([None]);
        top.extend(letters[0].chars().zip(digits).map(|(c, d)| (1.0, self.char_key(c, None, d))));
        top.push((if wide { 1.0 } else { 2.0 }, backspace()));

        let mut home: Row = vec![(edge, key("Tab", Action::Vk(vk::TAB)).align(if wide { Align::Center } else { Align::Left }))];
        home.extend(letters[1].chars().map(plain));
        if !wide {
            home.push(pair('\'', '"'));
        }
        home.push((edge, enter()));

        let cyrillic = letters[2].chars().count() == 9;
        let mut bottom: Row = vec![(if cyrillic { 1.0 } else { 2.0 }, self.shift(if cyrillic { Align::Center } else { Align::Left }))];
        bottom.extend(letters[2].chars().map(plain));
        if cyrillic {
            bottom.extend([pair('.', ','), pair('?', '!')]);
        } else {
            bottom.extend([pair(',', ';'), pair('.', ':'), pair('?', '!')]);
        }
        bottom.push((1.0, self.shift(Align::Center)));

        let mut last: Row = vec![(1.0, key("&123", Action::Page(Page::Symbols)))];
        last.extend(self.modifiers());
        last.push((5.0, space()));
        last.push((1.0, key("Voice", Action::Command(Cmd::Voice)).icon('\u{E720}')));
        last.push((1.0, arrow("Left", vk::LEFT, '\u{E76B}')));
        last.push((1.0, arrow("Right", vk::RIGHT, '\u{E76C}')));
        last.push((1.0, self.language_key()));
        vec![top, home, bottom, last]
    }

    fn symbol_rows(&self) -> Vec<Row> {
        let first = self.page == Page::Symbols;
        let sets = if first { ["!@#$%&*", "()-_=+/", ";:'\"\\,?"] } else { ["~`|^°•…", "[]{}<>×", "€£₽©™§№"] };
        let chars = |s: &'static str| s.chars().map(|c| (1.0, self.char_key(c, None, None)));
        let (page, next) = if first { ("1/2", Page::MoreSymbols) } else { ("2/2", Page::Symbols) };

        let mut a: Row = vec![(1.0, key("Esc", Action::Vk(vk::ESCAPE)))];
        a.extend(chars(sets[0]).chain(chars("123")));
        a.push((2.0, backspace()));
        let mut b: Row = vec![(1.0, key("Tab", Action::Vk(vk::TAB)))];
        b.extend(chars(sets[1]).chain(chars("456")));
        b.push((2.0, enter()));
        let mut c: Row = vec![(1.0, key(page, Action::Page(next)))];
        c.extend(chars(sets[2]).chain(chars("789")));
        c.push((1.0, arrow("Up", vk::UP, '\u{E70E}')));
        c.push((1.0, arrow("Down", vk::DOWN, '\u{E70D}')));
        let mut d: Row = vec![(1.0, key("abc", Action::Page(Page::Letters)))];
        d.extend(self.modifiers());
        d.push((4.0, space()));
        d.extend(chars(",0."));
        d.push((1.0, arrow("Left", vk::LEFT, '\u{E76B}')));
        d.push((1.0, arrow("Right", vk::RIGHT, '\u{E76C}')));
        vec![a, b, c, d]
    }

    fn traditional_rows(&self) -> Vec<Row> {
        let scan = |code: &u16| {
            let (base, shifted) = *self.legends.0.get(code).unwrap_or(&(' ', ' '));
            let shifted = (!base.is_alphabetic() || upper(base) != shifted).then_some(shifted);
            (1.0, self.char_key(base, shifted, None))
        };
        let mut a: Row = vec![(1.0, key("Esc", Action::Vk(vk::ESCAPE)))];
        if self.fn_on {
            a.push(scan(&SCAN_ROWS[0][0]));
            a.extend((0..12u16).map(|i| (1.0, key(format!("F{}", i + 1), Action::Vk(vk::F1 + i)))));
        } else {
            a.extend(SCAN_ROWS[0].iter().map(scan));
        }
        a.push((2.0, backspace()));

        let mut b: Row = vec![(1.5, key("Tab", Action::Vk(vk::TAB)).align(Align::Left))];
        b.extend(SCAN_ROWS[1].iter().map(scan));
        b[13].0 = 1.5;
        b.push((1.0, if self.fn_on { key("Ins", Action::Vk(vk::INSERT)) } else { key("Del", Action::Vk(vk::DELETE)) }));

        let mut c: Row = vec![(2.0, key("Caps", Action::CapsLock).align(Align::Left).on(self.locked))];
        c.extend(SCAN_ROWS[2].iter().map(scan));
        c.push((3.0, enter()));

        let mut d: Row = vec![(2.5, self.shift(Align::Left))];
        d.extend(SCAN_ROWS[3].iter().map(scan));
        d.push((1.0, if self.fn_on { key("PgUp", Action::Vk(vk::PRIOR)) } else { arrow("Up", vk::UP, '\u{E70E}') }));
        d.push((2.5, self.shift(Align::Right)));

        let mut e: Row = vec![(1.0, key("Fn", Action::Fn).on(self.fn_on))];
        e.extend(self.modifiers());
        e.push((5.0, space()));
        e.push((1.0, key("Voice", Action::Command(Cmd::Voice)).icon('\u{E720}')));
        e.push((1.0, if self.fn_on { key("PrtSc", Action::Vk(vk::SNAPSHOT)) } else { key("&123", Action::Page(Page::Symbols)) }));
        if self.fn_on {
            e.extend([("Home", vk::HOME), ("PgDn", vk::NEXT), ("End", vk::END)].map(|(l, v)| (1.0, key(l, Action::Vk(v)))));
        } else {
            e.push((1.0, arrow("Left", vk::LEFT, '\u{E76B}')));
            e.push((1.0, arrow("Down", vk::DOWN, '\u{E70D}')));
            e.push((1.0, arrow("Right", vk::RIGHT, '\u{E76C}')));
        }
        e.push((2.0, self.language_key()));
        vec![a, b, c, d, e]
    }

    fn ink_keys(&self, out: &mut Vec<Key>) {
        let canvas = self.canvas().expect("панель рукописного ввода");
        let keys = [backspace().align(Align::Center), enter().align(Align::Center), space(), self.language_key(), key("abc", Action::Panel(Panel::Keys))];
        let x = canvas.x + canvas.w + GAP;
        let pitch = (canvas.h + GAP) / keys.len() as f32;
        for (i, mut k) in keys.into_iter().enumerate() {
            k.rect = Rect::new(x, canvas.y + pitch * i as f32, self.size.0 - x - GAP * 2.0, pitch - GAP);
            out.push(k);
        }
    }

    fn settings_rows(&self) -> Vec<Row> {
        let s = self.settings;
        let title = |t: &str| (2.0, key(t, Action::None).style(Style::Caption).align(Align::Left));
        let option = |w: f32, t: &str, c: Change, on: bool| (w, key(t, Action::Set(c)).style(Style::Option).on(on));
        let mut themes = vec![title("Тема")];
        let w = 11.0 / THEMES.len() as f32;
        themes.extend(THEMES.iter().enumerate().map(|(i, t)| (w, key(t.name, Action::Set(Change::Theme(i))).style(Style::Swatch(i)).on(s.theme == i))));
        vec![
            vec![
                title("Раскладка"),
                option(3.0, "Обычная", Change::Traditional(false), !s.traditional),
                option(4.0, "Традиционная", Change::Traditional(true), s.traditional),
                option(4.0, "Рукописный ввод", Change::Ink, false),
            ],
            vec![
                title("Размер"),
                option(1.0, "−", Change::Size(-10), false),
                (1.5, key(format!("{} %", s.size), Action::None).style(Style::Caption)),
                option(1.0, "+", Change::Size(10), false),
                option(1.5, "Мелкие", Change::TextSize(0), s.text_size == 0),
                option(1.75, "Обычные", Change::TextSize(1), s.text_size == 1),
                option(1.75, "Крупные", Change::TextSize(2), s.text_size == 2),
                option(2.5, "Фон клавиш", Change::KeyBackground, s.key_background),
            ],
            themes,
            vec![
                title("Ввод"),
                option(2.0, "Звук", Change::Sounds, s.sounds),
                option(3.0, "Заглавные в начале", Change::AutoCaps, s.auto_caps),
                option(3.0, "Caps двойным Shift", Change::DoubleTapCaps, s.double_tap_caps),
                option(3.0, "Точка двойным пробелом", Change::DoubleSpacePeriod, s.double_space_period),
            ],
            vec![
                title("Текст"),
                option(2.5, "Подсказки", Change::Suggestions, s.suggestions),
                option(3.0, "Пробел после слова", Change::SpaceAfterSuggestion, s.space_after_suggestion),
                option(2.5, "Автоисправление", Change::Autocorrect, s.autocorrect),
                option(3.0, "Сдвигать окна", Change::PushWindows, s.push_windows),
            ],
            vec![
                title("Открывать"),
                option(3.0, "Только вручную", Change::AutoShow(AutoShow::Never), s.auto_show == AutoShow::Never),
                option(4.0, "Если нет клавиатуры", Change::AutoShow(AutoShow::NoKeyboard), s.auto_show == AutoShow::NoKeyboard),
                option(4.0, "При касании поля", Change::AutoShow(AutoShow::Always), s.auto_show == AutoShow::Always),
            ],
        ]
    }
}

fn space() -> Key {
    key("Space", Action::Space).glyph(Glyph::Blank).style(Style::Letter)
}

fn backspace() -> Key {
    key("Backspace", Action::Vk(vk::BACK)).icon('\u{E750}').align(Align::Right)
}

fn enter() -> Key {
    key("Enter", Action::Vk(vk::RETURN)).icon('\u{E751}').align(Align::Right)
}

fn arrow(label: &str, code: u16, icon: char) -> Key {
    key(label, Action::Vk(code)).icon(icon)
}

pub fn upper(c: char) -> char {
    let mut u = c.to_uppercase();
    match (u.next(), u.next()) {
        (Some(one), None) => one,
        _ => c, // ß → SS: одной буквой не выразить
    }
}

/// Варианты, которые предлагает удержание клавиши.
fn alternates(c: char) -> &'static str {
    match c {
        'a' => "àáâäæãåāą",
        'c' => "çćč",
        'd' => "ďđð",
        'e' => "èéêëēęě",
        'g' => "ğģ",
        'i' => "ìíîïīįı",
        'l' => "łļľ",
        'n' => "ñńņň",
        'o' => "òóôöœõøō",
        'r' => "řŕ",
        's' => "ßśšş",
        't' => "ţťþ",
        'u' => "ùúûüūůű",
        'y' => "ýÿ",
        'z' => "źżž",
        'е' => "ё",
        'ь' => "ъ",
        'г' => "ґ",
        'и' => "і",
        '1' => "¹½⅓¼",
        '2' => "²⅔",
        '3' => "³¾",
        '0' => "°∅",
        '-' => "–—·",
        '\'' => "‘’‚`",
        '"' => "“”„«»",
        '!' => "¡",
        '?' => "¿",
        '.' => "…•",
        '$' => "€£¥₽¢",
        '#' => "№",
        '%' => "‰",
        '&' => "§",
        '=' => "≠≈±",
        '+' => "±",
        '*' => "★×",
        '/' => "÷\\",
        '<' => "≤«‹",
        '>' => "≥»›",
        '(' => "[{<",
        ')' => "]}>",
        _ => "",
    }
}
