//! Настройки: файл `ключ=значение`, неизвестное и битое пропускается.

/// Когда показывать клавиатуру самой, если коснулись поля ввода.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoShow {
    Never,
    NoKeyboard,
    Always,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub traditional: bool,
    pub floating: bool,
    /// Левый верхний угол плавающего окна в пикселях экрана.
    pub float_pos: Option<(i32, i32)>,
    /// Высота в процентах от стандартной.
    pub size: u32,
    pub theme: usize,
    /// Прозрачность в процентах.
    pub transparency: u32,
    /// 0 — мелкий, 1 — обычный, 2 — крупный.
    pub text_size: usize,
    pub key_background: bool,
    /// Ctrl в левом нижнем углу; иначе он второй, а в углу `&123`, как у встроенной, или `Fn`.
    pub ctrl_in_corner: bool,
    pub sounds: bool,
    pub auto_caps: bool,
    pub double_tap_caps: bool,
    pub double_space_period: bool,
    pub suggestions: bool,
    pub space_after_suggestion: bool,
    pub autocorrect: bool,
    pub push_windows: bool,
    /// Прижатая клавиатура стоит над панелью задач, а не поверх неё.
    pub above_taskbar: bool,
    pub auto_show: AutoShow,
}

pub const SIZE_RANGE: (u32, u32) = (60, 150);
pub const MAX_TRANSPARENCY: u32 = 80;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            traditional: false,
            floating: false,
            float_pos: None,
            size: 100,
            theme: 0,
            transparency: 40,
            text_size: 1,
            key_background: true,
            ctrl_in_corner: true,
            sounds: true,
            auto_caps: true,
            double_tap_caps: true,
            double_space_period: true,
            suggestions: true,
            space_after_suggestion: true,
            autocorrect: true,
            push_windows: true,
            above_taskbar: true,
            auto_show: AutoShow::NoKeyboard,
        }
    }
}

impl Settings {
    pub fn parse(text: &str) -> Self {
        let mut s = Settings::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let value = value.trim();
            let flag = |old: bool| value.parse().unwrap_or(old);
            match key.trim() {
                "traditional" => s.traditional = flag(s.traditional),
                "floating" => s.floating = flag(s.floating),
                "float_pos" => s.float_pos = value.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))),
                "size" => s.size = value.parse().unwrap_or(s.size).clamp(SIZE_RANGE.0, SIZE_RANGE.1),
                "theme" => s.theme = value.parse().unwrap_or(s.theme),
                "transparency" => s.transparency = value.parse().unwrap_or(s.transparency).min(MAX_TRANSPARENCY),
                "text_size" => s.text_size = value.parse().unwrap_or(s.text_size).min(2),
                "key_background" => s.key_background = flag(s.key_background),
                "ctrl_in_corner" => s.ctrl_in_corner = flag(s.ctrl_in_corner),
                "sounds" => s.sounds = flag(s.sounds),
                "auto_caps" => s.auto_caps = flag(s.auto_caps),
                "double_tap_caps" => s.double_tap_caps = flag(s.double_tap_caps),
                "double_space_period" => s.double_space_period = flag(s.double_space_period),
                "suggestions" => s.suggestions = flag(s.suggestions),
                "space_after_suggestion" => s.space_after_suggestion = flag(s.space_after_suggestion),
                "autocorrect" => s.autocorrect = flag(s.autocorrect),
                "push_windows" => s.push_windows = flag(s.push_windows),
                "above_taskbar" => s.above_taskbar = flag(s.above_taskbar),
                "auto_show" => {
                    s.auto_show = match value {
                        "never" => AutoShow::Never,
                        "always" => AutoShow::Always,
                        _ => AutoShow::NoKeyboard,
                    }
                }
                _ => {}
            }
        }
        s
    }

    pub fn to_text(&self) -> String {
        let auto_show = match self.auto_show {
            AutoShow::Never => "never",
            AutoShow::NoKeyboard => "no_keyboard",
            AutoShow::Always => "always",
        };
        let mut lines = vec![
            format!("traditional={}", self.traditional),
            format!("floating={}", self.floating),
            format!("size={}", self.size),
            format!("theme={}", self.theme),
            format!("transparency={}", self.transparency),
            format!("text_size={}", self.text_size),
            format!("key_background={}", self.key_background),
            format!("ctrl_in_corner={}", self.ctrl_in_corner),
            format!("sounds={}", self.sounds),
            format!("auto_caps={}", self.auto_caps),
            format!("double_tap_caps={}", self.double_tap_caps),
            format!("double_space_period={}", self.double_space_period),
            format!("suggestions={}", self.suggestions),
            format!("space_after_suggestion={}", self.space_after_suggestion),
            format!("autocorrect={}", self.autocorrect),
            format!("push_windows={}", self.push_windows),
            format!("above_taskbar={}", self.above_taskbar),
            format!("auto_show={auto_show}"),
        ];
        if let Some((x, y)) = self.float_pos {
            lines.push(format!("float_pos={x},{y}"));
        }
        lines.join("\n") + "\n"
    }
}
