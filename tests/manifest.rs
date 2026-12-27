//! Манифест собранного exe. С `uiAccess` Windows запускает только подписанную программу
//! из Program Files, поэтому в обычную сборку он попадать не должен.

#[test]
fn only_the_uiaccess_build_asks_for_uiaccess() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_touch-keyboard")).unwrap();
    let count = |s: &str| exe.windows(s.len()).filter(|w| *w == s.as_bytes()).count();
    let expected = usize::from(cfg!(feature = "uiaccess"));
    assert_eq!(count("uiAccess=\"true\""), expected);
    assert!(count("</assembly>") <= 1, "манифест должен быть один");
}
