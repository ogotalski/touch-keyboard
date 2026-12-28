//! Фоновый поток: какое поле ввода в фокусе и что написано перед кареткой (UI Automation).

use super::{FocusInfo, Mailbox, Reply};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;
use windows::core::{Result, implement};

/// Сколько символов перед кареткой читать: хватает на слово и конец прошлого предложения.
const CONTEXT: i32 = 64;

pub enum Ask {
    /// Фокус сменился или клавиатуру только что показали.
    Focus,
    /// Палец коснулся приложения в этой точке: запомнить, что под ним.
    Touch(POINT),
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
        let mut touched = None;
        while let Ok(mut ask) = rx.recv() {
            if let Ask::Touch(p) = ask {
                // Сразу: от касания на этом месте может появиться другое.
                touched = unsafe { uia.ElementFromPoint(p) }.ok();
                continue;
            }
            // Приложению нужно время обработать нажатие или касание.
            std::thread::sleep(Duration::from_millis(if matches!(ask, Ask::Focus) { 30 } else { 120 }));
            while let Ok(newer) = rx.try_recv() {
                match newer {
                    Ask::Touch(p) => touched = unsafe { uia.ElementFromPoint(p) }.ok(),
                    Ask::Focus => ask = newer,
                    Ask::Caret => {}
                }
            }
            let Ok(focused) = (unsafe { uia.GetFocusedElement() }) else { continue };
            let Ok(Some(mut field)) = inspect(&focused) else { continue };
            if matches!(ask, Ask::Focus) {
                field.touched = touched.as_ref().is_some_and(|e| is_inside(&uia, e, &focused).unwrap_or(false));
                mailbox.send(Reply::Focus(field));
            } else if let Some(text) = field.before {
                mailbox.send(Reply::Before(text));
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

/// Само ли это поле или что-то внутри него.
fn is_inside(uia: &IUIAutomation, element: &IUIAutomationElement, field: &IUIAutomationElement) -> Result<bool> {
    unsafe {
        let parents = uia.RawViewWalker()?;
        let mut element = element.clone();
        while !uia.CompareElements(&element, field)?.as_bool() {
            element = parents.GetParentElement(&element)?; // у корня и у исчезнувшего элемента это ошибка
        }
        Ok(true)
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
            // Редактируемыми себя называют и переключатели на страницах, но текста в них нет.
            (writable == Some(true) && text.is_some()) || class == "TermControl" || class == "ConsoleWindowClass"
        };
        if !editable {
            return Ok(None);
        }
        let password = e.CurrentIsPassword().is_ok_and(|p| p.as_bool());
        let before = text.filter(|_| !password).and_then(|t| text_before_caret(&t).ok());
        Ok(Some(FocusInfo { touched: false, password, before }))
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
