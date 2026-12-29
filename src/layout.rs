//! Раскладки как данные: что где лежит, что написано и что делает. Единицы — DIP.

use crate::keyboard::{Cmd, Updates};
use crate::settings::{AutoShow, MAX_TRANSPARENCY, Settings};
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
            "ru" => Some(["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбюё"]),
            _ => None,
        }
    }
}

/// Символы физических клавиш для традиционной раскладки: скан-код → (обычный, с Shift); отдельно — с AltGr.
#[derive(Clone, Debug, PartialEq)]
pub struct Legends(pub HashMap<u16, (char, char)>, pub HashMap<u16, char>);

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
        Legends(Self::scan_codes().zip(base.chars().zip(shifted.chars())).collect(), HashMap::new())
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
    AltGr,
    Win,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Traditional(bool),
    Ink,
    Size(i32),
    TextSize(usize),
    Theme(usize),
    Transparency(u32),
    AutoShow(AutoShow),
    KeyBackground,
    CtrlInCorner,
    Sounds,
    AutoCaps,
    DoubleTapCaps,
    DoubleSpacePeriod,
    Suggestions,
    SpaceAfterSuggestion,
    Autocorrect,
    PushWindows,
    AboveTaskbar,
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
    CapsLock,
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
    /// Символ с AltGr.
    pub third: Option<char>,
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
    pub alt_gr: bool,
    pub win: bool,
    pub settings: &'a Settings,
    pub languages: &'a [Language],
    pub lang: usize,
    pub legends: &'a Legends,
    pub suggestions: &'a [String],
    pub updates: &'a Updates,
}

pub const GAP: f32 = 4.0;
/// Ширина самой широкой сенсорной раскладки в клавишах.
const WIDEST: f32 = 15.0;
const STRIP: f32 = 52.0;
/// Высота ряда цифр традиционной раскладки в долях остальных рядов.
const DIGITS_ROW: f32 = 0.71;

/// Высота клавиатуры при размере 100 %.
pub fn base_height(traditional: bool) -> f32 {
    if traditional { 456.0 } else { 413.0 }
}

/// Высота верхней полосы.
pub fn strip_height(height: f32, traditional: bool) -> f32 {
    STRIP * (height / base_height(traditional)).clamp(0.7, 1.2)
}

fn key(label: impl Into<String>, action: Action) -> Key {
    Key {
        rect: Rect::default(),
        label: label.into(),
        glyph: Glyph::Text,
        action,
        flick: None,
        flick_in_corner: false,
        third: None,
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

/// Раскладывает ряды по сетке и центрирует их по ширине. `units` — ширина рядов в клавишах, `unit` — ширина клавиши,
/// `first` — высота верхнего ряда в долях остальных.
fn place(rows: Vec<Row>, units: f32, unit: f32, first: f32, top: f32, size: (f32, f32), out: &mut Vec<Key>) {
    let pitch = (size.1 - top - GAP) / (rows.len() as f32 - 1.0 + first);
    let left = (size.0 - unit * units + GAP) / 2.0;
    let mut y = top;
    for (i, row) in rows.into_iter().enumerate() {
        let height = if i == 0 { pitch * first } else { pitch };
        let mut x = left;
        for (w, mut k) in row {
            k.rect = Rect::new(x, y, unit * w - GAP, height - GAP);
            x += unit * w;
            out.push(k);
        }
        y += height;
    }
}

impl View<'_> {
    pub fn is_traditional(&self) -> bool {
        self.settings.traditional || self.languages[self.lang].letters().is_none()
    }

    pub fn strip(&self) -> f32 {
        strip_height(self.size.1, self.is_traditional())
    }

    pub fn canvas(&self) -> Option<Rect> {
        let top = self.strip();
        (self.panel == Panel::Ink).then(|| Rect::new(GAP * 2.0, top, self.size.0 * 0.8, self.size.1 - top - GAP * 2.0))
    }

    pub fn build(&self) -> Vec<Key> {
        let mut out = self.toolbar();
        let top = self.strip();
        let stretched = |units: f32| (self.size.0 - GAP * 2.0) / units;
        match self.panel {
            Panel::Settings => place(self.settings_rows(), 13.0, stretched(13.0), 1.0, top, self.size, &mut out),
            Panel::Ink => self.ink_keys(&mut out),
            Panel::Keys if self.is_traditional() => place(self.traditional_rows(), 15.5, stretched(15.5), DIGITS_ROW, top, self.size, &mut out),
            Panel::Keys => {
                // Ширина одна на все языки и страницы, иначе клавиатура прыгала бы при переключении.
                // Её задаёт самая широкая, русская раскладка: в ней клавиши квадратные.
                let width = WIDEST * stretched(WIDEST).min((self.size.1 - top - GAP) / 4.0);
                let (rows, units) = if self.page == Page::Letters { (self.letter_rows(), self.units()) } else { (self.symbol_rows(), 13.0) };
                place(rows, units, width / units, 1.0, top, self.size, &mut out);
            }
        }
        out
    }

    fn toolbar(&self) -> Vec<Key> {
        let strip = self.strip();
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

    /// Клавиша с символом: регистр и мелкий символ.
    fn char_key(&self, base: char, shifted: Option<char>, digit: Option<char>) -> Key {
        let main = match shifted {
            Some(s) if self.explicit_shift => s,
            _ => self.case(base),
        };
        let mut k = key(main, Action::Char { base, shifted }).style(Style::Letter);
        k.flick = if self.explicit_shift { digit } else { shifted.or(digit) };
        k.flick_in_corner = digit.is_some();
        k
    }

    fn case(&self, c: char) -> char {
        if self.upper && c.is_alphabetic() { upper(c) } else { c }
    }

    /// Клавиша сенсорной раскладки: ещё и варианты удержания, а с Ctrl — подпись сочетания.
    fn touch_key(&self, base: char, shifted: Option<char>, digit: Option<char>) -> Key {
        let mut k = self.char_key(base, shifted, digit);
        if self.ctrl {
            k.flick = None;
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
            return k;
        }
        let shown = shifted.filter(|_| self.explicit_shift).unwrap_or(base);
        k.alternates = digit.into_iter().chain(alternates(shown, self.is_russian()).chars().map(|c| self.case(c))).map(String::from).collect();
        k
    }

    fn is_russian(&self) -> bool {
        self.languages[self.lang].tag.starts_with("ru")
    }

    /// Ширина сенсорной раскладки в клавишах.
    fn units(&self) -> f32 {
        if self.is_russian() { WIDEST } else { 13.0 }
    }

    fn shift(&self, align: Align) -> Key {
        let k = key("Shift", Action::Mod(Mod::Shift)).align(align);
        if self.locked {
            return k.glyph(Glyph::CapsLock).on(true);
        }
        // Включилась сама в начале предложения — только светлеет.
        let k = k.icon('\u{E752}').on(self.explicit_shift);
        if self.upper && !self.explicit_shift { k.style(Style::Letter) } else { k }
    }

    fn modifiers(&self) -> [(f32, Key); 3] {
        [
            (1.0, key("Ctrl", Action::Mod(Mod::Ctrl)).on(self.ctrl)),
            (1.0, key("Win", Action::Mod(Mod::Win)).glyph(Glyph::WinLogo).on(self.win)),
            (1.0, key("Alt", Action::Mod(Mod::Alt)).on(self.alt)),
        ]
    }

    /// Начало нижнего ряда: Ctrl и его сосед, кто из них в углу — решает настройка.
    fn last_row(&self, neighbour: Key) -> Row {
        let [ctrl, win, alt] = self.modifiers();
        let neighbour = (1.0, neighbour);
        if self.settings.ctrl_in_corner { vec![ctrl, neighbour, win, alt] } else { vec![neighbour, ctrl, win, alt] }
    }

    fn language_key(&self) -> Key {
        key(self.languages[self.lang].code.clone(), Action::Languages)
    }

    fn letter_rows(&self) -> Vec<Row> {
        let letters = self.languages[self.lang].letters().expect("вызывается только для языков с сенсорной раскладкой");
        let units = self.units();
        let plain = |c: char| (1.0, self.touch_key(c, None, None));
        let pair = |a: char, b: char| (1.0, self.touch_key(a, Some(b), None));

        let mut top: Row = vec![(1.0, key("Esc", Action::Vk(vk::ESCAPE)))];
        let digits = "1234567890".chars().map(Some).chain([None, None]);
        top.extend(letters[0].chars().zip(digits).map(|(c, d)| (1.0, self.touch_key(c, None, d))));
        top.push((units - top.len() as f32, backspace()));

        let mut middle: Row = letters[1].chars().map(plain).collect();
        if self.is_russian() {
            middle.push(pair('?', '!'));
        } else if middle.len() < 10 {
            middle.push(pair('\'', '"'));
        }
        let edge = (units - middle.len() as f32) / 2.0;
        let mut home: Row = vec![(edge, key("Tab", Action::Vk(vk::TAB)).align(if edge > 1.0 { Align::Left } else { Align::Center }))];
        home.extend(middle);
        home.push((edge, enter()));

        let mut bottom: Row = vec![(2.0, self.shift(Align::Left))];
        bottom.extend(letters[2].chars().map(plain));
        if self.is_russian() {
            bottom.extend([pair(',', '-'), pair('.', ':')]);
        } else {
            bottom.extend([pair(',', ';'), pair('.', ':'), pair('?', '!')]);
        }
        bottom.push((1.0, self.shift(Align::Center)));

        let mut last = self.last_row(key("&123", Action::Page(Page::Symbols)));
        last.push((units - 8.0, space()));
        last.push((1.0, voice()));
        last.push((1.0, arrow("Left", vk::LEFT, '\u{E76B}')));
        last.push((1.0, arrow("Right", vk::RIGHT, '\u{E76C}')));
        last.push((1.0, self.language_key()));
        vec![top, home, bottom, last]
    }

    fn symbol_rows(&self) -> Vec<Row> {
        let first = self.page == Page::Symbols;
        let [middle, bottom] = match (first, self.is_russian()) {
            (true, false) => ["!@#$^&_-=+", ";:()/'\"?"],
            (true, true) => ["!@#$₽&_-=+", ";:()/'\"?"],
            (false, false) => ["%[]{}<>€£¥", "*`°×÷~|\\"],
            (false, true) => ["%[]{}<>^€¥", "*№°×÷~|\\"],
        };
        let chars = |s: &'static str| s.chars().map(|c| (1.0, self.touch_key(c, None, None)));
        let turn = |label: &str, icon: char, page: Page| {
            let action = if self.page == page { Action::None } else { Action::Page(page) };
            (1.0, key(label, action).icon(icon))
        };

        let mut a: Row = vec![(1.0, key("Esc", Action::Vk(vk::ESCAPE)))];
        a.extend(chars("1234567890"));
        a.push((2.0, backspace()));
        let mut b: Row = vec![(1.5, key("Tab", Action::Vk(vk::TAB)).align(Align::Left))];
        b.extend(chars(middle));
        b.push((1.5, enter()));
        let mut c: Row = vec![turn("PrevPage", '\u{EDD9}', Page::Symbols), turn("NextPage", '\u{EDDA}', Page::MoreSymbols)];
        c.extend(chars(bottom));
        c.push((1.0, key("Home", Action::Vk(vk::HOME))));
        c.push((1.0, arrow("Up", vk::UP, '\u{E70E}')));
        c.push((1.0, key("End", Action::Vk(vk::END))));
        let mut d = self.last_row(key(if self.is_russian() { "абв" } else { "abc" }, Action::Page(Page::Letters)));
        d.extend(chars(","));
        d.push((4.0, space()));
        d.extend(chars("."));
        d.push((1.0, arrow("Left", vk::LEFT, '\u{E76B}')));
        d.push((1.0, arrow("Down", vk::DOWN, '\u{E70D}')));
        d.push((1.0, arrow("Right", vk::RIGHT, '\u{E76C}')));
        vec![a, b, c, d]
    }

    fn traditional_rows(&self) -> Vec<Row> {
        let scan = |code: &u16| {
            let third = self.legends.1.get(code).copied();
            if self.alt_gr {
                let action = third.map_or(Action::None, |c| Action::Char { base: c, shifted: None });
                return (1.0, key(third.map_or(String::new(), |c| self.case(c).into()), action).style(Style::Letter));
            }
            let (base, shifted) = *self.legends.0.get(code).unwrap_or(&(' ', ' '));
            let shifted = (!base.is_alphabetic() || upper(base) != shifted).then_some(shifted);
            let mut k = self.char_key(base, shifted, None);
            k.third = third;
            (1.0, k)
        };
        let shift = |align: Align| key("Shift", Action::Mod(Mod::Shift)).align(align).on(self.explicit_shift);
        let [ctrl, _, alt] = self.modifiers();
        let right_alt = if self.legends.1.is_empty() { alt } else { (1.0, key("Alt\nGr", Action::Mod(Mod::AltGr)).on(self.alt_gr)) };

        let mut a: Row = vec![(1.0, key("Esc", Action::Vk(vk::ESCAPE)))];
        if self.fn_on {
            a.push(scan(&SCAN_ROWS[0][0]));
            a.extend((0..12u16).map(|i| (1.0, key(format!("F{}", i + 1), Action::Vk(vk::F1 + i)).style(Style::Letter))));
        } else {
            a.extend(SCAN_ROWS[0].iter().map(scan));
        }
        a.push((1.5, backspace()));

        let mut b: Row = vec![(1.5, key("Tab", Action::Vk(vk::TAB)).align(Align::Left))];
        b.extend(SCAN_ROWS[1].iter().map(scan));
        b.push((1.0, if self.fn_on { key("Ins", Action::Vk(vk::INSERT)) } else { key("Del", Action::Vk(vk::DELETE)) }));

        let mut c: Row = vec![(2.0, key("Caps", Action::CapsLock).align(Align::Left).on(self.locked))];
        c.extend(SCAN_ROWS[2].iter().map(scan));
        c.push((2.5, enter().glyph(Glyph::Text)));

        let mut d: Row = vec![(2.5, shift(Align::Left))];
        d.extend(SCAN_ROWS[3].iter().map(scan));
        d.push((1.0, if self.fn_on { key("PgUp", Action::Vk(vk::PRIOR)) } else { arrow("Up", vk::UP, '\u{E70E}') }));
        d.push((2.0, shift(Align::Right)));

        let mut e = self.last_row(key("Fn", Action::Fn).on(self.fn_on));
        e.push((1.0, if self.fn_on { key("PrtSc", Action::Vk(vk::SNAPSHOT)) } else { voice() }));
        e.extend([(4.5, space()), right_alt, ctrl]);
        if self.fn_on {
            e.extend([("Home", vk::HOME), ("PgDn", vk::NEXT), ("End", vk::END)].map(|(l, v)| (1.0, key(l, Action::Vk(v)))));
        } else {
            e.push((1.0, arrow("Left", vk::LEFT, '\u{E76B}')));
            e.push((1.0, arrow("Down", vk::DOWN, '\u{E70D}')));
            e.push((1.0, arrow("Right", vk::RIGHT, '\u{E76C}')));
        }
        e.push((1.0, self.language_key()));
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
        let steps = (0..=MAX_TRANSPARENCY).step_by(10);
        let w = 11.0 / steps.clone().count() as f32;
        let mut transparency = vec![title("Прозрачность")];
        transparency.extend(steps.map(|n| option(w, &format!("{n} %"), Change::Transparency(n), s.transparency == n)));
        let check = Action::Command(Cmd::CheckUpdates);
        let (status, update) = match self.updates {
            Updates::Unknown => (concat!("Версия ", env!("CARGO_PKG_VERSION")).to_string(), check),
            Updates::Checking => ("Проверяю…".to_string(), Action::None),
            Updates::Latest => ("Это последняя версия".to_string(), check),
            Updates::Failed => ("GitHub не отвечает".to_string(), check),
            Updates::Available(version) => (format!("Вышла версия {version}"), Action::Command(Cmd::Update)),
            Updates::Installing(_) => ("Скачиваю…".to_string(), Action::None),
        };
        let button = match self.updates {
            Updates::Available(version) | Updates::Installing(version) => format!("Обновить до {version}"),
            _ => "Проверить обновления".to_string(),
        };
        vec![
            vec![
                title("Раскладка"),
                option(2.0, "Обычная", Change::Traditional(false), !s.traditional),
                option(3.0, "Традиционная", Change::Traditional(true), s.traditional),
                option(3.0, "Рукописный ввод", Change::Ink, false),
                option(3.0, "Ctrl в углу", Change::CtrlInCorner, s.ctrl_in_corner),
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
            transparency,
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
                option(2.5, "Только вручную", Change::AutoShow(AutoShow::Never), s.auto_show == AutoShow::Never),
                option(3.0, "Если нет клавиатуры", Change::AutoShow(AutoShow::NoKeyboard), s.auto_show == AutoShow::NoKeyboard),
                option(2.5, "При касании поля", Change::AutoShow(AutoShow::Always), s.auto_show == AutoShow::Always),
                option(3.0, "Над панелью задач", Change::AboveTaskbar, s.above_taskbar),
            ],
            vec![title("Обновления"), (5.0, key(status, Action::None).style(Style::Caption)), (6.0, key(button, update).style(Style::Option))],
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

fn voice() -> Key {
    key("Voice", Action::Command(Cmd::Voice)).icon('\u{E720}')
}

fn arrow(label: &str, code: u16, icon: char) -> Key {
    key(label, Action::Vk(code)).icon(icon)
}

pub fn upper(c: char) -> char {
    let mut u = c.to_uppercase();
    match (u.next(), u.next()) {
        (Some(one), None) if c != 'µ' => one,
        _ => c, // ß → SS: одной буквой не выразить
    }
}

/// Варианты удержания в порядке встроенной клавиатуры: первый стоит над самой клавишей.
fn alternates(c: char, russian: bool) -> &'static str {
    if russian {
        match c {
            ',' => return "-)_–(",
            '.' => return ":…\";#/?!-,_",
            '?' => return "!¿",
            '$' => return "¥€¢₡₩",
            _ => {}
        }
    }
    match c {
        'w' => "ẃẅẁŵ",
        'e' => "éëèêē",
        't' => "þťţ",
        'y' => "ýÿỳŷ",
        'u' => "úüùûū",
        'i' => "íïìîī",
        'o' => "óöòôōõœø",
        'a' => "áäàâāãæå",
        's' => "šß§",
        'd' => "ð",
        'g' => "ĝ",
        'h' => "ĥ",
        'j' => "ĵ",
        'c' => "çĉ©",
        'n' => "ñ",
        'm' => "µ",
        'у' => "үұў",
        'к' => "ҡқ",
        'е' => "ё",
        'н' => "ңҥ",
        'г' => "ҕғґ",
        'з' => "ҙ",
        'х' => "һ",
        'о' => "ө",
        'э' => "ә",
        'с' => "ҫ",
        'и' => "ії",
        'ь' => "ъ",
        '1' => "¹₁½⅓¼",
        '2' => "²₂⅔",
        '3' => "³₃¾",
        '4' => "⁴₄",
        '5' => "⁵₅",
        '6' => "⁶₆",
        '7' => "⁷₇",
        '8' => "⁸₈",
        '9' => "⁹₉",
        '0' => "⁰₀°",
        ',' => ";",
        '.' => ":?!-;,_…",
        '?' => "!)/#(-@_¿‽",
        '\'' => "\"”’‘“`",
        '"' => "‘’“”»«",
        '!' => "¡‼‽",
        '#' => "№∞",
        '$' => "¥﷼₩₪₦₹£€¢¤",
        '^' => "¨¸´`¯√",
        '_' => "‾",
        '-' => "–—―_~¬·",
        '=' => "¬≠≈≉≡",
        '+' => "∑∩∪±",
        '(' => "<[{«⁽",
        ')' => ">]}»⁾",
        '/' => "÷√∫∂",
        '%' => "‰",
        '<' => "«⊂⟨‹≤",
        '>' => "»⊃⟩›≥",
        '€' => "£",
        '£' | '¥' => "€",
        '*' => "×",
        '°' => "ºª•",
        '~' => "¨¸´`¯",
        '|' => "¦‖",
        _ => "",
    }
}
