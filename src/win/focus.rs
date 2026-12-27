//! Фоновый поток: какое поле ввода в фокусе и что написано перед кареткой (UI Automation).

use super::{FocusInfo, Mailbox, Reply};
use crate::layout::Rect;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::core::{Result, implement};

/// Сколько символов перед кареткой читать: хватает на слово и конец прошлого предложения.
const CONTEXT: i32 = 64;

pub enum Ask {
    /// Фокус сменился или клавиатуру только что показали.
    Focus,
    /// Коснулись экрана в этой точке: возможно, снова того же поля.
    Tap(f32, f32),
    /// Каретка ушла, перечитать текст.
    Caret,
}

pub fn start(mailbox: Mailbox) -> Sender<Ask> {
    let (tx, rx) = channel::<Ask>();
    let events = tx.clone();
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let Ok(uia) = (unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }) else { return };
        let handler: IUIAutomationFocusChangedEventHandler = FocusEvents(events).into();
        // Без событий клавиатура работает, просто не открывается сама.
        let _ = unsafe { uia.AddFocusChangedEventHandler(None, &handler) };
        while let Ok(mut ask) = rx.recv() {
            // Приложению нужно время обработать нажатие или касание.
            std::thread::sleep(Duration::from_millis(if matches!(ask, Ask::Focus) { 30 } else { 120 }));
            while let Ok(newer) = rx.try_recv() {
                if !matches!(newer, Ask::Caret) {
                    ask = newer;
                }
            }
            let found = unsafe { uia.GetFocusedElement() }.and_then(|e| inspect(&e)).ok().flatten();
            match (ask, found) {
                (Ask::Focus, found) => mailbox.send(Reply::Focus(found)),
                (Ask::Tap(x, y), Some(f)) if f.rect.contains(x, y) => mailbox.send(Reply::Focus(Some(f))),
                (Ask::Tap(..), None) => mailbox.send(Reply::Focus(None)),
                (Ask::Caret, Some(FocusInfo { before: Some(text), .. })) => mailbox.send(Reply::Before(text)),
                _ => {}
            }
        }
    });
    tx
}

#[implement(IUIAutomationFocusChangedEventHandler)]
struct FocusEvents(Sender<Ask>);

impl IUIAutomationFocusChangedEventHandler_Impl for FocusEvents_Impl {
    fn HandleFocusChangedEvent(&self, _: Option<&IUIAutomationElement>) -> Result<()> {
        let _ = self.0.send(Ask::Focus); // ошибка — поток уже завершён
        Ok(())
    }
}

/// `None`, если это не место для ввода текста.
fn inspect(e: &IUIAutomationElement) -> Result<Option<FocusInfo>> {
    unsafe {
        let kind = e.CurrentControlType()?;
        let value = e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok();
        let writable = value.map(|v| v.CurrentIsReadOnly().is_ok_and(|ro| !ro.as_bool()));
        let text = e.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok();
        let class = e.CurrentClassName()?.to_string();
        // Страница браузера — Document только для чтения, лист Word — Document без Value.
        let editable = if kind == UIA_EditControlTypeId {
            writable != Some(false)
        } else if kind == UIA_DocumentControlTypeId {
            writable.unwrap_or(text.is_some())
        } else {
            writable == Some(true) || class == "TermControl" || class == "ConsoleWindowClass"
        };
        if !editable {
            return Ok(None);
        }
        let r = e.CurrentBoundingRectangle()?;
        let password = e.CurrentIsPassword().is_ok_and(|p| p.as_bool());
        let before = text.filter(|_| !password).and_then(|t| text_before_caret(&t).ok());
        Ok(Some(FocusInfo { rect: Rect::new(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32), password, before }))
    }
}

fn text_before_caret(text: &IUIAutomationTextPattern) -> Result<String> {
    unsafe {
        let caret = text.GetSelection()?.GetElement(0)?;
        let range = caret.Clone()?;
        range.MoveEndpointByRange(TextPatternRangeEndpoint_End, &caret, TextPatternRangeEndpoint_Start)?;
        range.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -CONTEXT)?;
        Ok(range.GetText(CONTEXT)?.to_string().replace('\r', "\n"))
    }
}
