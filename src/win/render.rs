//! Отрисовка через Direct2D — в окно или в PNG.

use crate::keyboard::{Keyboard, Popup};
use crate::layout::{Action, Align, Glyph, Key, Mod, Rect, Style};
use crate::theme::{THEMES, Theme};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{HSTRING, Result, w};

const TEXT: &str = "Segoe UI Variable Text";
const DISPLAY: &str = "Segoe UI Variable Display";
const ICONS: &str = "Segoe Fluent Icons";

pub struct Painter {
    pub d2d: ID2D1Factory,
    write: IDWriteFactory,
    formats: RefCell<HashMap<(&'static str, u32, i32), IDWriteTextFormat>>,
}

/// Кисть, холст и тема на время одного кадра.
struct Frame<'a> {
    painter: &'a Painter,
    rt: &'a ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    theme: &'a Theme,
    text_scale: f32,
    /// Непрозрачность фона и клавиш. Клавиши лежат на фоне, поэтому просвечивают слабее; надписи всегда сплошные.
    opacity: f32,
}

fn color(rgb: u32) -> D2D1_COLOR_F {
    let part = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: 1.0 }
}

/// Доля `amount` цвета `b` в цвете `a`.
fn mix(a: u32, b: u32, amount: f32) -> u32 {
    let part = |shift: u32| {
        let (x, y) = ((a >> shift) & 0xFF, (b >> shift) & 0xFF);
        ((x as f32 + (y as f32 - x as f32) * amount) as u32) << shift
    };
    part(16) | part(8) | part(0)
}

fn rectf(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }
}

fn point(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

impl Painter {
    pub fn new() -> Result<Self> {
        unsafe {
            Ok(Painter {
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                formats: RefCell::default(),
            })
        }
    }

    fn format(&self, font: &'static str, size: f32, align: DWRITE_TEXT_ALIGNMENT) -> Result<IDWriteTextFormat> {
        let key = (font, (size * 4.0) as u32, align.0);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        let f = unsafe {
            let f = self.write.CreateTextFormat(
                &HSTRING::from(font),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("ru-RU"),
            )?;
            f.SetTextAlignment(align)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f
        };
        self.formats.borrow_mut().insert(key, f.clone());
        Ok(f)
    }

    fn frame<'a>(&'a self, rt: &'a ID2D1RenderTarget, theme: &'a Theme, text_size: usize, opacity: f32) -> Result<Frame<'a>> {
        let brush = unsafe { rt.CreateSolidColorBrush(&color(theme.text), None)? };
        Ok(Frame { painter: self, rt, brush, theme, text_scale: [0.82, 1.0, 1.2][text_size.min(2)], opacity })
    }

    /// Рисует клавиатуру между `BeginDraw` и `EndDraw` вызывающего. При `opacity` меньше 1 сквозь фон и клавиши видно то, что под окном.
    pub fn keyboard(&self, rt: &ID2D1RenderTarget, kb: &Keyboard, theme: &Theme, opacity: f32) -> Result<()> {
        let f = self.frame(rt, theme, kb.settings.text_size, opacity)?;
        unsafe {
            if opacity < 1.0 {
                // ClearType на прозрачном холсте оставляет цветную кайму.
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            }
            rt.Clear(Some(&D2D1_COLOR_F { a: opacity, ..color(theme.background) }));
        }
        if !kb.settings.floating {
            f.line((0.0, 0.5), (9999.0, 0.5), 1.0, mix(theme.background, theme.text, 0.23));
        }
        if let Some(canvas) = kb.canvas() {
            f.box_key(canvas, theme.key);
            let mut empty = true;
            for s in kb.strokes() {
                empty = false;
                for pair in s.windows(2) {
                    f.line(pair[0], pair[1], 3.5, theme.accent);
                }
            }
            if empty {
                f.text("Пишите здесь", canvas, TEXT, 22.0, Align::Center, theme.hint)?;
            }
        }
        if kb.settings.floating {
            // Ручка, за которую таскают окно.
            let middle = unsafe { rt.GetSize() }.width / 2.0;
            f.line((middle - 16.0, 5.0), (middle + 16.0, 5.0), 3.0, mix(theme.background, theme.text, 0.5));
        }
        for k in kb.keys() {
            f.key(k, kb.is_pressed(k), kb)?;
        }
        Ok(())
    }

    pub fn popup(&self, rt: &ID2D1RenderTarget, popup: &Popup, kb: &Keyboard, theme: &Theme) -> Result<()> {
        let f = self.frame(rt, theme, kb.settings.text_size, 1.0)?;
        unsafe { rt.Clear(Some(&color(theme.function))) };
        for (i, item) in popup.items.iter().enumerate() {
            // Окно всплывающего списка начинается в его собственном углу.
            let r = popup.item_rect(i);
            let r = Rect::new(r.x - popup.rect.x, r.y - popup.rect.y, r.w, r.h);
            let on = popup.selected == Some(i);
            if popup.is_menu {
                if on {
                    f.fill(r.grown(-1.0), 4.0, mix(theme.function, theme.text, 0.05));
                }
                if i == kb.language() {
                    f.fill(Rect::new(r.x + 1.0, r.y + r.h / 2.0 - 8.0, 3.0, 16.0), 1.5, theme.accent);
                }
                f.text(&kb.languages()[i].code, Rect::new(r.x + 12.0, r.y, 40.0, r.h), TEXT, 13.0, Align::Left, theme.text)?;
                f.text(item, Rect::new(r.x + 50.0, r.y, r.w - 56.0, r.h), TEXT, 16.0, Align::Left, theme.text)?;
                continue;
            }
            if on {
                f.fill(r.grown(-4.5), 4.0, theme.accent);
            }
            f.text(item, r, DISPLAY, (r.h * 0.32).min(r.w * 0.5) * f.text_scale, Align::Center, if on { theme.accent_text } else { theme.text })?;
        }
        Ok(())
    }

    /// Рисует клавиатуру в PNG без окна.
    pub fn save_png(&self, kb: &Keyboard, theme: &Theme, size: (f32, f32), scale: f32, path: &Path) -> Result<()> {
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let (w, h) = ((size.0 * scale) as u32, (size.1 * scale) as u32);
            let bitmap = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES { dpiX: 96.0 * scale, dpiY: 96.0 * scale, ..Default::default() };
            let rt = self.d2d.CreateWicBitmapRenderTarget(&bitmap, &props)?;
            rt.BeginDraw();
            self.keyboard(&rt, kb, theme, 1.0)?;
            rt.EndDraw(None, None)?;

            let stream = wic.CreateStream()?;
            stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
            let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.expect("CreateNewFrame вернул успех без кадра");
            frame.Initialize(None)?;
            frame.WriteSource(&bitmap, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()
        }
    }
}

impl Frame<'_> {
    fn paint(&self, rgb: u32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(rgb)) };
        &self.brush
    }

    fn fill(&self, r: Rect, radius: f32, rgb: u32) {
        let rounded = D2D1_ROUNDED_RECT { rect: rectf(r), radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillRoundedRectangle(&rounded, self.paint(rgb)) };
    }

    fn outline(&self, r: Rect, radius: f32, width: f32, rgb: u32) {
        let rounded = D2D1_ROUNDED_RECT { rect: rectf(r), radiusX: radius, radiusY: radius };
        unsafe { self.rt.DrawRoundedRectangle(&rounded, self.paint(rgb), width, None) };
    }

    fn line(&self, a: (f32, f32), b: (f32, f32), width: f32, rgb: u32) {
        unsafe { self.rt.DrawLine(point(a.0, a.1), point(b.0, b.1), self.paint(rgb), width, None) };
    }

    fn text(&self, s: &str, r: Rect, font: &'static str, size: f32, align: Align, rgb: u32) -> Result<()> {
        let align = match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let format = self.painter.format(font, size, align)?;
        let units: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            self.rt.DrawText(
                &units,
                &format,
                &rectf(r),
                self.paint(rgb),
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            )
        };
        Ok(())
    }

    /// Клавиша с рамкой и нижней тенью, как у встроенной.
    fn box_key(&self, r: Rect, face: u32) {
        // Слоем, а не прозрачной кистью: иначе сквозь лицо клавиши просвечивала бы её же тень.
        let layer = D2D1_LAYER_PARAMETERS { contentBounds: rectf(r), maskTransform: Matrix3x2::identity(), opacity: self.opacity, ..Default::default() };
        if self.opacity < 1.0 {
            unsafe { self.rt.PushLayer(&layer, None) };
        }
        self.fill(r, 6.0, self.theme.shadow);
        self.fill(Rect { h: r.h - 1.5, ..r }, 6.0, self.theme.border);
        self.fill(r.grown(-2.0), 4.5, face);
        if self.opacity < 1.0 {
            unsafe { self.rt.PopLayer() };
        }
    }

    fn key(&self, k: &Key, pressed: bool, kb: &Keyboard) -> Result<()> {
        let t = self.theme;
        let mut r = k.rect;
        if kb.is_open(k) {
            self.fill(r, 6.0, t.function); // список над клавишей продолжает её
            return Ok(());
        }
        let menu_open = k.action == Action::Languages && kb.popup().is_some_and(|p| p.is_menu);
        let strong = k.on || menu_open;
        let face = match k.style {
            _ if strong => t.accent,
            Style::Letter => t.key,
            _ => t.function,
        };
        let ink = match k.action {
            _ if strong => t.accent_text,
            Action::None => mix(t.background, t.text, 0.4),
            Action::Mod(Mod::AltGr) => t.accent,
            _ if pressed && matches!(k.style, Style::Letter | Style::Function) => t.hint,
            _ => t.text,
        };
        match k.style {
            Style::Caption => return self.text(&k.label, Rect::new(r.x + 8.0, r.y, r.w - 8.0, r.h), TEXT, 16.0, k.align, t.hint),
            Style::Toolbar | Style::Suggestion => {
                if strong {
                    self.fill(r, 5.0, face);
                } else if pressed {
                    self.fill(r, 5.0, mix(t.background, t.text, 0.12));
                }
            }
            Style::Swatch(i) => return self.swatch(k, &THEMES[i]),
            Style::Option => self.box_key(r, if pressed { mix(face, t.text, 0.14) } else { face }),
            _ if pressed => {
                // Нажатая клавиша утопает: становится меньше и бледнее.
                r = r.grown(-r.h * 0.08);
                self.box_key(r, if strong { face } else { mix(t.background, face, 0.3) });
            }
            _ if !kb.settings.key_background && !strong => {}
            _ => self.box_key(r, face),
        }

        let traditional = kb.is_traditional() && matches!(k.style, Style::Letter | Style::Function);
        // Ряд цифр традиционной раскладки ниже других, а надписи в нём такие же.
        let row = if traditional { kb.keys().last().map_or(r.h, |last| last.rect.h * r.h / k.rect.h) } else { r.h };
        let scale = (row / 85.4).min(r.w / 60.0) * self.text_scale;
        let icon_size = match (k.style, k.label.as_str()) {
            (Style::Toolbar, _) => r.h * 0.43,
            (_, "PrevPage" | "NextPage") => 12.0 * (row / 85.4).min(1.2),
            _ => 24.0 * (row / 85.4).min(1.2),
        };
        let pad = 27.0 * (row / 85.4).min(1.0);
        let inner = match k.align {
            Align::Left => Rect::new(r.x + pad, r.y, r.w - pad, r.h),
            Align::Center => r,
            Align::Right => Rect::new(r.x, r.y, r.w - pad, r.h),
        };
        let (cx, cy) = inner.center();
        match k.glyph {
            Glyph::Blank => {}
            Glyph::Icon(c) => self.text(&c.to_string(), inner, ICONS, icon_size, k.align, ink)?,
            Glyph::CapsLock => {
                self.text("\u{E752}", inner, ICONS, icon_size, k.align, ink)?;
                let x = if k.align == Align::Left { inner.x + icon_size * 0.5 } else { cx };
                let lock = Rect::new(x + icon_size * 0.06, cy + icon_size * 0.08, icon_size * 0.55, icon_size * 0.55);
                self.fill(lock, 2.0, face);
                self.text("\u{E72E}", lock, ICONS, icon_size * 0.5, Align::Center, ink)?;
            }
            Glyph::WinLogo => {
                let side = icon_size * 0.42;
                for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (-1.0, 0.0), (0.0, 0.0)] {
                    let (x, y) = (cx + dx * side + (dx + 0.5) * 1.5, cy + dy * side + (dy + 0.5) * 1.5);
                    self.fill(Rect::new(x, y, side, side), 0.0, ink);
                }
            }
            Glyph::EmojiPlus => {
                self.text("\u{E76E}", Rect { x: r.x - 0.5, ..r }, ICONS, icon_size, Align::Center, ink)?;
                let (x, y, s) = (cx + icon_size * 0.28, cy + icon_size * 0.26, icon_size * 0.27);
                self.fill(Rect::new(x - s, y - s, s * 2.0, s * 2.0).grown(1.0), s + 1.0, t.background);
                self.fill(Rect::new(x - s, y - s, s * 2.0, s * 2.0), s, ink);
                self.line((x - s * 0.5, y), (x + s * 0.5, y), 1.0, t.background);
                self.line((x, y - s * 0.5), (x, y + s * 0.5), 1.0, t.background);
            }
            Glyph::Float => {
                let u = icon_size / 17.0;
                self.outline(Rect::new(cx - 6.5 * u, cy - 6.5 * u, 13.0 * u, 4.0 * u), 1.2, 1.0, ink);
                self.line((cx, cy), (cx, cy + 5.0 * u), 1.0, ink);
                self.line((cx - 2.6 * u, cy + 2.4 * u), (cx, cy), 1.0, ink);
                self.line((cx + 2.6 * u, cy + 2.4 * u), (cx, cy), 1.0, ink);
                self.line((cx - 6.5 * u, cy + 7.0 * u), (cx + 6.5 * u, cy + 7.0 * u), 1.0, ink);
            }
            Glyph::Text => match k.style {
                Style::Letter if traditional => {
                    let pair = if r.h < row { (24.5, 17.0) } else { (28.0, 19.0) };
                    self.letter(k, Rect { y: r.y + r.h * 0.05, ..r }, scale * 0.84, pair, ink)?
                }
                Style::Letter => self.letter(k, r, scale, (30.0, 16.0), ink)?,
                Style::Function => self.text(&k.label, inner, TEXT, if traditional { 20.0 } else { 20.6 } * scale.min(1.2), k.align, ink)?,
                Style::Suggestion => self.text(&k.label, r, TEXT, 18.0 * self.text_scale, Align::Center, ink)?,
                _ => self.text(&k.label, r, TEXT, 15.0, Align::Center, ink)?,
            },
        }
        if !k.caption.is_empty() {
            let strip = Rect::new(r.x, r.y + r.h * 0.72, r.w, r.h * 0.2);
            self.text(&k.caption, strip, TEXT, (r.w / 6.8).min(12.0), Align::Center, t.hint)?;
        }
        Ok(())
    }

    /// `pair` — размеры нижнего и верхнего знака на клавише с двумя знаками.
    fn letter(&self, k: &Key, rect: Rect, scale: f32, pair: (f32, f32), ink: u32) -> Result<()> {
        let r = Rect { y: rect.y - 2.0 * scale, ..rect };
        match k.flick {
            Some(c) if k.flick_in_corner => {
                self.text(
                    &c.to_string(),
                    Rect::new(r.x + 10.0 * scale, r.y + 4.0 * scale, 30.0 * scale, 28.0 * scale),
                    TEXT,
                    20.0 * scale,
                    Align::Left,
                    self.theme.hint,
                )?;
                self.text(&k.label, r, DISPLAY, 30.0 * scale, Align::Center, ink)
            }
            Some(c) => {
                self.text(
                    &c.to_string(),
                    Rect::new(r.x, r.y + r.h * 0.26 - 12.0 * scale, r.w, 24.0 * scale),
                    TEXT,
                    pair.1 * scale,
                    Align::Center,
                    self.theme.hint,
                )?;
                self.text(&k.label, Rect { y: r.y + r.h * 0.13, ..r }, DISPLAY, pair.0 * scale, Align::Center, ink)
            }
            None => self.text(&k.label, r, DISPLAY, 30.0 * scale, Align::Center, ink),
        }?;
        match k.third {
            Some(c) => {
                self.text(&c.to_string(), Rect::new(r.x, r.y + r.h * 0.5, r.w - 7.0 * scale, r.h * 0.5), TEXT, 13.0 * scale, Align::Right, self.theme.accent)
            }
            None => Ok(()),
        }
    }

    fn swatch(&self, k: &Key, theme: &Theme) -> Result<()> {
        let r = k.rect;
        self.fill(r, 6.0, theme.background);
        self.outline(r.grown(-1.0), 6.0, if k.on { 3.0 } else { 1.0 }, if k.on { self.theme.accent } else { self.theme.shadow });
        if r.h < 30.0 {
            // Клавиатура уменьшена: образец клавиши и название вместе не помещаются.
            return self.text(&k.label, r, TEXT, 12.0, Align::Center, theme.text);
        }
        let chip = Rect::new(r.x + r.w * 0.3, r.y + r.h * 0.16, r.w * 0.4, r.h * 0.4);
        self.fill(chip, 4.0, theme.key);
        self.text("A", chip, TEXT, chip.h * 0.7, Align::Center, theme.text)?;
        self.text(&k.label, Rect::new(r.x, r.y + r.h * 0.6, r.w, r.h * 0.34), TEXT, 12.0, Align::Center, theme.text)
    }
}
