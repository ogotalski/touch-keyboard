//! Оболочка для Windows: окно, отрисовка, ввод, подсказки, слежение за фокусом.

pub mod app;
pub mod brain;
pub mod focus;
pub mod input;
pub mod render;
pub mod shell;
pub mod touch;
pub mod update;

use crate::keyboard::Updates;
use std::sync::mpsc::Sender;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// В очереди ответов что-то появилось.
pub const WM_REPLY: u32 = WM_APP + 1;

/// Ответ фонового потока оконному.
pub enum Reply {
    Words {
        seq: u64,
        list: Vec<String>,
        correction: Option<String>,
    },
    Ink {
        seq: u64,
        list: Vec<String>,
    },
    /// В фокусе поле ввода.
    Focus(FocusInfo),
    /// Текст перед кареткой после её перемещения.
    Before(String),
    /// Вышла новая версия.
    NewVersion(String),
    /// Чем кончилась проверка по просьбе из настроек.
    Checked(Updates),
    /// Её скачали; внутри — что пора запустить вместо этой программы.
    Updated {
        version: String,
        done: windows::core::Result<std::path::PathBuf>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct FocusInfo {
    /// Палец в последний раз коснулся именно этого поля.
    pub touched: bool,
    pub password: bool,
    pub before: Option<String>,
}

/// Почтовый ящик оконного потока.
#[derive(Clone)]
pub struct Mailbox {
    tx: Sender<Reply>,
    hwnd: isize,
}

impl Mailbox {
    pub fn new(tx: Sender<Reply>, hwnd: HWND) -> Self {
        Mailbox { tx, hwnd: hwnd.0 as isize }
    }

    fn send(&self, reply: Reply) {
        // Обе ошибки значат одно: окно уже закрыто, отвечать некому.
        if self.tx.send(reply).is_ok() {
            let _ = unsafe { PostMessageW(HWND(self.hwnd as _), WM_REPLY, WPARAM(0), LPARAM(0)) };
        }
    }
}
