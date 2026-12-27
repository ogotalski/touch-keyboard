//! Темы. Светлая снята с встроенной клавиатуры Windows 11.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub name: &'static str,
    pub background: u32,
    pub key: u32,
    pub function: u32,
    pub border: u32,
    pub shadow: u32,
    pub text: u32,
    pub hint: u32,
    pub accent: u32,
    pub accent_text: u32,
}

const LIGHT: Theme = Theme {
    name: "Светлая",
    background: 0xF3F3F3,
    key: 0xFFFFFF,
    function: 0xF9F9F9,
    border: 0xE6E6E6,
    shadow: 0xCCCCCC,
    text: 0x1A1A1A,
    hint: 0x5E5E5E,
    accent: 0x005FB8,
    accent_text: 0xFFFFFF,
};

const DARK: Theme = Theme {
    name: "Тёмная",
    background: 0x202020,
    key: 0x434343,
    function: 0x333333,
    border: 0x2A2A2A,
    shadow: 0x161616,
    text: 0xFFFFFF,
    hint: 0xC5C5C5,
    accent: 0x60CDFF,
    accent_text: 0x003E5C,
};

const fn tinted(base: Theme, name: &'static str, colors: [u32; 5], accent: u32) -> Theme {
    let [background, key, function, border, shadow] = colors;
    Theme { name, background, key, function, border, shadow, accent, ..base }
}

/// Нулевая — «как в системе»: берёт светлую или тёмную.
pub const THEMES: [Theme; 9] = [
    Theme { name: "Система", ..LIGHT },
    LIGHT,
    DARK,
    tinted(LIGHT, "Лёд", [0xDCEBF7, 0xF7FBFF, 0xE8F2FB, 0xCBDFEF, 0xA9C6DC], 0x0F5C97),
    tinted(LIGHT, "Песок", [0xEFE6D8, 0xFFFBF3, 0xF6EEE1, 0xE0D3BF, 0xC6B596], 0x8A5A12),
    tinted(LIGHT, "Сирень", [0xE8E1F3, 0xFDFAFF, 0xF1EBF9, 0xD6CBE8, 0xB9A8D6], 0x6B3FA0),
    tinted(DARK, "Кобальт", [0x0F2547, 0x26477C, 0x1A3561, 0x0C1E3A, 0x081429], 0x8CC8FF),
    tinted(DARK, "Мак", [0x5A1220, 0x93293B, 0x741C2C, 0x480D18, 0x33070F], 0xFFC2B8),
    tinted(DARK, "Лес", [0x14302A, 0x2C5A4E, 0x1F443A, 0x0F2620, 0x091814], 0x9BE8C4),
];

pub fn resolve(index: usize, system_dark: bool) -> &'static Theme {
    match index {
        0 if system_dark => &THEMES[2],
        i => THEMES.get(i).unwrap_or(&THEMES[0]),
    }
}
