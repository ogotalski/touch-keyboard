//! Обновление. Тесты с `ignored` ходят за настоящими релизами на GitHub:
//! `cargo test --test update -- --ignored`

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use touch_keyboard::keyboard::Updates;
use touch_keyboard::win::update;

const OURS: &str = env!("CARGO_BIN_EXE_touch-keyboard");
const EDGE: &str = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";

/// Своя папка на тест, пустая.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("touch-keyboard-update-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn only_a_higher_version_is_newer() {
    for (a, b, newer) in [("0.1.2", "0.1.1", true), ("0.1.10", "0.1.9", true), ("1.0.0", "0.9.9", true)] {
        assert_eq!(update::is_newer(a, b), newer, "{a} и {b}");
        assert!(!update::is_newer(b, a), "{b} и {a}");
    }
    assert!(!update::is_newer("0.1.1", "0.1.1"));
    assert!(!update::is_newer("releases", "0.1.1"), "у репозитория без релизов вместо номера страница релизов");
}

#[test]
fn unsigned_and_foreign_programs_are_not_ours() {
    assert!(!update::is_ours(Path::new(OURS)), "сборка без подписи");
    assert!(Path::new(EDGE).exists());
    assert!(!update::is_ours(Path::new(EDGE)), "подписано, но не нами");
}

#[test]
#[ignore = "нужен интернет"]
fn finds_the_latest_release() {
    let latest = update::latest().unwrap();
    assert!(update::is_newer(&latest, "0.1.0"), "{latest}");
}

#[test]
#[ignore = "нужен интернет"]
fn check_says_whether_this_program_is_the_latest() {
    let latest = update::latest().unwrap();
    let want = if update::is_newer(&latest, env!("CARGO_PKG_VERSION")) { Updates::Available(latest) } else { Updates::Latest };
    assert_eq!(update::check(), want);
}

#[test]
#[ignore = "нужен интернет"]
fn signed_release_replaces_the_running_program() {
    let dir = folder("install");
    let exe = dir.join("keyboard.exe");
    // Любая программа, которая работает, пока её не отпустят: её файл занят.
    std::fs::copy(r"C:\Windows\System32\cmd.exe", &exe).unwrap();
    let before = std::fs::read(&exe).unwrap();
    let mut running = Command::new(&exe).args(["/c", "pause"]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();

    update::install(&exe, "0.1.1").unwrap();

    assert!(running.try_wait().unwrap().is_none(), "старая программа должна была ещё работать");
    assert!(update::is_ours(&exe));
    assert_eq!(files(&dir), ["keyboard.exe", "keyboard.exe.old"]);
    assert_eq!(std::fs::read(dir.join("keyboard.exe.old")).unwrap(), before);
    running.stdin.take().unwrap().write_all(b"\n").unwrap();
    running.wait().unwrap();
    update::clean(&exe);
    assert_eq!(files(&dir), ["keyboard.exe"]);

    // Тот же подписанный файл, в котором изменили один байт.
    let mut bytes = std::fs::read(&exe).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&exe, bytes).unwrap();
    assert!(!update::is_ours(&exe), "подделка");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "нужен интернет"]
fn failed_download_leaves_the_program_alone() {
    let dir = folder("missing");
    let exe = dir.join("keyboard.exe");
    std::fs::write(&exe, "старая").unwrap();
    assert!(update::install(&exe, "0.0.0").is_err());
    assert_eq!(files(&dir), ["keyboard.exe"]);
    assert_eq!(std::fs::read(&exe).unwrap(), "старая".as_bytes());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "нужен интернет"]
fn installer_is_downloaded_only_if_it_is_ours() {
    let dir = folder("msi");
    let msi = update::download_installer(&dir, "0.1.4").unwrap();
    assert_eq!(files(&dir), ["touch-keyboard-setup.msi"]);
    assert!(update::is_ours(&msi));

    // Его запустят с правами администратора: подделка не должна пройти.
    let mut bytes = std::fs::read(&msi).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&msi, bytes).unwrap();
    assert!(!update::is_ours(&msi), "подделка");

    std::fs::remove_file(&msi).unwrap();
    assert!(update::download_installer(&dir, "0.0.0").is_err());
    assert_eq!(files(&dir), [""; 0]);
    std::fs::remove_dir_all(dir).unwrap();
}
