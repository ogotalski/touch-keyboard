//! Обновление: раз в день узнаёт номер последнего релиза на GitHub, а по просьбе ставит его на место программы.

use super::{Mailbox, Reply};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::{CERT_E_UNTRUSTEDROOT, E_FAIL, HWND};
use windows::Win32::Networking::WinInet::*;
use windows::Win32::Security::WinTrust::*;
use windows::core::{Error, HRESULT, HSTRING, PCWSTR, Result, w};

const RELEASES: &str = "https://github.com/ogotalski/touch-keyboard/releases";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Им подписаны релизы. Чужой файл не поставится, даже если подменят сам релиз.
const CERTIFICATE: &[u8] = include_bytes!("../../touch-keyboard.cer");

/// Проверяет обновления, пока программа работает.
pub fn start(mailbox: Mailbox) {
    std::thread::spawn(move || {
        // После входа в Windows сеть появляется не сразу, а после обновления старая программа ещё закрывается.
        std::thread::sleep(Duration::from_secs(10));
        if let Ok(exe) = std::env::current_exe() {
            clean(&exe);
        }
        loop {
            let hours = match latest() {
                Ok(version) => {
                    if is_newer(&version, CURRENT) {
                        mailbox.send(Reply::NewVersion(version));
                    }
                    24
                }
                Err(_) => 1, // нет сети
            };
            std::thread::sleep(Duration::from_secs(hours * 3600));
        }
    });
}

/// Ставит версию в фоне и отвечает, что запускать.
pub fn install_in_background(version: String, mailbox: Mailbox) {
    std::thread::spawn(move || {
        let done = std::env::current_exe().map_err(Error::from).and_then(|exe| install(&exe, &version).map(|()| exe));
        mailbox.send(Reply::Updated { version, done });
    });
}

/// Страница, где версию можно скачать самому.
pub fn page(version: &str) -> String {
    format!("{RELEASES}/tag/v{version}")
}

pub fn is_newer(version: &str, than: &str) -> bool {
    let parse = |s: &str| s.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u32>>>();
    parse(version).is_some_and(|v| Some(v) > parse(than))
}

/// Номер последнего релиза: страница `latest` перенаправляет на страницу с ним в адресе.
pub fn latest() -> Result<String> {
    let page = Response::open(&format!("{RELEASES}/latest"), INTERNET_FLAG_NO_AUTO_REDIRECT)?;
    let location = page.location()?;
    Ok(location.rsplit('/').next().unwrap_or_default().trim_start_matches('v').to_string())
}

/// Меняет файл программы на подписанный релиз. Работающий exe нельзя перезаписать, но можно переименовать.
pub fn install(exe: &Path, version: &str) -> Result<()> {
    let bytes = Response::open(&format!("{RELEASES}/download/v{version}/touch-keyboard-portable.exe"), 0)?.read()?;
    let (new, old) = (beside(exe, "new"), beside(exe, "old"));
    std::fs::write(&new, bytes)?;
    if !is_ours(&new) {
        let _ = std::fs::remove_file(&new);
        return Err(error("у скачанного файла чужая подпись"));
    }
    std::fs::rename(exe, &old)?;
    std::fs::rename(&new, exe).inspect_err(|_| {
        let _ = std::fs::rename(&old, exe);
    })?;
    Ok(())
}

/// Убирает прошлую версию, оставшуюся после обновления.
pub fn clean(exe: &Path) {
    let _ = std::fs::remove_file(beside(exe, "old"));
}

fn beside(exe: &Path, extension: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(".");
    name.push(extension);
    name.into()
}

fn error(message: &str) -> Error {
    Error::new(E_FAIL, message)
}

/// Цела ли подпись и наша ли она. Доверяет ли Windows сертификату, неважно: он самоподписанный.
pub fn is_ours(exe: &Path) -> bool {
    let path = HSTRING::from(exe);
    let mut file = WINTRUST_FILE_INFO { cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(path.as_ptr()), ..Default::default() };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    unsafe {
        let status = HRESULT(WinVerifyTrust(HWND::default(), &mut action, &mut data as *mut _ as _));
        let ours = (status.is_ok() || status == CERT_E_UNTRUSTEDROOT) && signer(&data) == Some(CERTIFICATE);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND::default(), &mut action, &mut data as *mut _ as _);
        ours
    }
}

/// Сертификат, которым подписан проверенный файл. Живёт, пока проверку не закрыли.
unsafe fn signer(data: &WINTRUST_DATA) -> Option<&[u8]> {
    unsafe {
        let provider = WTHelperProvDataFromStateData(data.hWVTStateData).as_mut()?;
        let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0).as_mut()?;
        let certificate = WTHelperGetProvCertFromChain(signer, 0).as_ref()?.pCert.as_ref()?;
        Some(std::slice::from_raw_parts(certificate.pbCertEncoded, certificate.cbCertEncoded as usize))
    }
}

/// Ответ сервера; сеть настроена как в Windows, вместе с прокси.
struct Response {
    session: *mut c_void,
    request: *mut c_void,
}

impl Response {
    fn open(url: &str, flags: u32) -> Result<Self> {
        unsafe {
            let session = InternetOpenW(w!("touch-keyboard"), INTERNET_OPEN_TYPE_PRECONFIG.0, None, None, 0);
            if session.is_null() {
                return Err(Error::from_win32());
            }
            let flags = flags | INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_COOKIES | INTERNET_FLAG_NO_UI;
            let request = InternetOpenUrlW(session, &HSTRING::from(url), None, flags, 0);
            let failed = request.is_null().then(Error::from_win32);
            let response = Response { session, request };
            failed.map_or(Ok(response), Err)
        }
    }

    fn location(&self) -> Result<String> {
        let mut text = [0u16; 512];
        let mut size = size_of_val(&text) as u32;
        unsafe { HttpQueryInfoW(self.request, HTTP_QUERY_LOCATION, Some(text.as_mut_ptr() as _), &mut size, None)? };
        Ok(String::from_utf16_lossy(&text[..size as usize / 2]))
    }

    fn read(&self) -> Result<Vec<u8>> {
        let (mut status, mut size) = (0u32, size_of::<u32>() as u32);
        unsafe { HttpQueryInfoW(self.request, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, Some(&mut status as *mut _ as _), &mut size, None)? };
        if status != 200 {
            return Err(error(&format!("GitHub ответил {status}")));
        }
        let (mut all, mut part) = (Vec::new(), vec![0u8; 64 * 1024]);
        loop {
            let mut count = 0;
            unsafe { InternetReadFile(self.request, part.as_mut_ptr() as _, part.len() as u32, &mut count)? };
            if count == 0 {
                return Ok(all);
            }
            all.extend_from_slice(&part[..count as usize]);
        }
    }
}

impl Drop for Response {
    fn drop(&mut self) {
        unsafe {
            if !self.request.is_null() {
                let _ = InternetCloseHandle(self.request);
            }
            let _ = InternetCloseHandle(self.session);
        }
    }
}
