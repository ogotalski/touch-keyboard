//! Поведение клавиатуры глазами пальца и текстового поля. Win32 здесь нет.

use touch_keyboard::keyboard::{Cmd, Code, Effect, Field, Keyboard, Mods, Updates};
use touch_keyboard::layout::{Language, Legends, Style, vk};
use touch_keyboard::settings::Settings;

/// Клавиатура, палец и поле, которое исполняет её команды.
struct Rig {
    kb: Keyboard,
    now: u64,
    text: String,
    keys: Vec<(Code, Mods)>,
    commands: Vec<Cmd>,
    query: Option<(u64, String)>,
}

impl Rig {
    fn new(lang: &str, settings: Settings) -> Self {
        let languages = vec![Language::new("en-US", "ENG", "English"), Language::new("ru-RU", "РУС", "Русский")];
        let current = languages.iter().position(|l| l.tag.starts_with(lang)).unwrap();
        let kb = Keyboard::new(settings, languages, current, Legends::us(), (1368.0, 413.0));
        Rig { kb, now: 1_000, text: String::new(), keys: vec![], commands: vec![], query: None }
    }

    fn en() -> Self {
        Self::new("en", Settings::default())
    }

    /// Пустое поле в фокусе: клавиатура знает, что перед кареткой ничего нет.
    fn focused(mut self) -> Self {
        self.kb.set_field(Field { before: Some(String::new()), password: false });
        self
    }

    fn apply(&mut self, effects: Vec<Effect>) {
        for e in effects {
            match e {
                Effect::Text(s) => self.text.push_str(&s),
                Effect::Backspace(n) => self.text = self.text.chars().take(self.text.chars().count() - n).collect(),
                Effect::Key { code, mods } => {
                    if code == Code::Vk(vk::BACK) && mods == Mods::default() {
                        self.text.pop();
                    }
                    self.keys.push((code, mods));
                }
                Effect::Command(c) => self.commands.push(c),
                Effect::Query { seq, word, .. } => self.query = Some((seq, word)),
                _ => {}
            }
        }
    }

    fn center(&self, label: &str) -> (f32, f32) {
        let i = self.kb.find(label).unwrap_or_else(|| panic!("нет клавиши {label:?}"));
        self.kb.keys()[i].rect.center()
    }

    fn down(&mut self, id: u32, label: &str) {
        let (x, y) = self.center(label);
        let e = self.kb.down(id, x, y, self.now);
        self.apply(e);
    }

    fn move_by(&mut self, id: u32, label: &str, dx: f32, dy: f32) {
        let (x, y) = self.center(label);
        let e = self.kb.moved(id, x + dx, y + dy, self.now);
        self.apply(e);
    }

    fn up(&mut self, id: u32) {
        let e = self.kb.up(id, self.now);
        self.apply(e);
    }

    fn wait(&mut self, ms: u64) {
        for _ in 0..ms / 10 {
            self.now += 10;
            let e = self.kb.tick(self.now);
            self.apply(e);
        }
    }

    fn tap(&mut self, label: &str) {
        self.down(1, label);
        self.wait(50);
        self.up(1);
        self.wait(50);
    }

    fn type_keys(&mut self, labels: &str) {
        labels.chars().for_each(|c| self.tap(&if c == ' ' { "Space".to_string() } else { c.to_string() }));
    }

    fn hold(&mut self, label: &str, ms: u64) {
        self.down(1, label);
        self.wait(ms);
    }

    /// Надписи клавиш по рядам, без верхней полосы.
    fn rows(&self) -> Vec<String> {
        let mut rows: Vec<(f32, Vec<&str>)> = vec![];
        for k in self.kb.keys().iter().filter(|k| !matches!(k.style, Style::Toolbar | Style::Suggestion)) {
            match rows.last_mut() {
                Some((y, row)) if *y == k.rect.y => row.push(&k.label),
                _ => rows.push((k.rect.y, vec![&k.label])),
            }
        }
        rows.into_iter().map(|(_, row)| row.join(" ")).collect()
    }

    fn popup_items(&self) -> String {
        self.kb.popup().expect("всплывающие варианты").items.concat()
    }
}

fn mods(ctrl: bool, alt: bool, shift: bool, win: bool) -> Mods {
    Mods { ctrl, alt, shift, win }
}

// --- буквы и Shift ---

#[test]
fn letters_type_in_lower_case_when_context_is_unknown() {
    let mut r = Rig::en();
    r.type_keys("hello");
    assert_eq!(r.text, "hello");
}

#[test]
fn shift_tap_capitalises_one_letter() {
    let mut r = Rig::en();
    r.tap("Shift");
    r.tap("A");
    r.tap("b");
    assert_eq!(r.text, "Ab");
}

#[test]
fn double_tap_on_shift_locks_caps_until_next_tap() {
    let mut r = Rig::en();
    r.tap("Shift");
    r.tap("Shift");
    r.type_keys("ABC");
    r.tap("Shift");
    r.tap("d");
    assert_eq!(r.text, "ABCd");
}

#[test]
fn double_tap_on_shift_does_not_lock_when_disabled() {
    let mut r = Rig::new("en", Settings { double_tap_caps: false, ..Settings::default() });
    r.tap("Shift");
    r.tap("Shift");
    r.tap("a");
    assert_eq!(r.text, "a");
}

#[test]
fn held_shift_capitalises_while_finger_is_down() {
    let mut r = Rig::en();
    r.down(7, "Shift");
    r.type_keys("AB");
    r.up(7);
    r.tap("c");
    assert_eq!(r.text, "ABc");
}

#[test]
fn shift_turns_paired_key_into_its_upper_symbol() {
    let mut r = Rig::en();
    r.tap(",");
    r.tap("Shift");
    r.tap(";");
    assert_eq!(r.text, ",;");
}

#[test]
fn overlapping_fingers_keep_typing_order() {
    let mut r = Rig::en();
    r.down(1, "t");
    r.down(2, "o");
    r.up(2);
    r.up(1);
    assert_eq!(r.text, "to");
}

#[test]
fn finger_dragged_far_away_types_nothing() {
    let mut r = Rig::en();
    r.down(1, "t");
    r.move_by(1, "t", 300.0, 0.0);
    r.up(1);
    assert_eq!(r.text, "");
}

// --- удержание, взмах, повтор ---

#[test]
fn long_press_offers_accents_and_sliding_picks_one() {
    let mut r = Rig::en();
    r.down(1, "e");
    r.wait(600);
    let popup = r.kb.popup().expect("всплывающие варианты").clone();
    assert!(popup.items.contains(&"é".to_string()));
    let i = popup.items.iter().position(|s| s == "é").unwrap();
    let (x, y) = popup.item_rect(i).center();
    let e = r.kb.moved(1, x, y, r.now);
    r.apply(e);
    r.up(1);
    assert_eq!(r.text, "é");
    assert!(r.kb.popup().is_none());
}

#[test]
fn hold_opens_the_list_after_300_ms() {
    let mut r = Rig::en();
    r.hold("e", 290);
    assert!(r.kb.popup().is_none());
    r.wait(20);
    assert!(r.kb.popup().is_some());
}

#[test]
fn releasing_after_a_hold_types_the_first_variant() {
    let mut r = Rig::en();
    for key in ["e", "a", ".", "?", "'", "f"] {
        r.hold(key, 400);
        r.up(1);
    }
    assert_eq!(r.text, "3á:!\"f", "у f вариантов нет, она печатает себя");
}

#[test]
fn variants_run_to_the_right_or_back_to_the_left_like_the_builtin_ones() {
    let mut r = Rig::en();
    for (key, want) in [("e", "3éëèêē"), ("o", "øœõōôòöó9"), (".", "…_,;-!?:"), ("?", "‽¿_@-(#/)!")] {
        r.hold(key, 400);
        assert_eq!(r.popup_items(), want);
        r.kb.cancel(1);
    }
    r.tap("&123");
    r.hold("$", 400);
    assert_eq!(r.popup_items(), "¤¢¥﷼₩₪₦₹£€", "справа место кончилось, остаток ушёл влево");
}

#[test]
fn popup_has_its_first_variant_right_above_the_key() {
    for lang in ["en", "ru"] {
        for page in [&[][..], &["&123"], &["&123", "NextPage"]] {
            let mut r = Rig::new(lang, Settings::default());
            page.iter().for_each(|k| r.tap(k));
            for k in r.kb.keys().to_vec().into_iter().filter(|k| !k.alternates.is_empty()) {
                r.hold(&k.label, 400);
                let popup = r.kb.popup().unwrap();
                let i = popup.selected.expect("первый вариант выбран сразу");
                assert_eq!(popup.items[i], k.alternates[0]);
                assert!((popup.item_rect(i).center().0 - k.rect.center().0).abs() < 1.0, "{} не над клавишей", k.label);
                let p = popup.rect;
                assert!(p.x >= 0.0 && p.x + p.w <= 1368.0 && p.y >= 0.0, "{}: список вне клавиатуры {p:?}", k.label);
                r.kb.cancel(1);
            }
        }
    }
}

#[test]
fn german_letters_are_reachable_from_english_layout() {
    for (key, want) in [("a", "ä"), ("o", "ö"), ("u", "ü"), ("s", "ß")] {
        let mut r = Rig::en();
        r.down(1, key);
        r.wait(600);
        assert!(r.kb.popup().unwrap().items.contains(&want.to_string()), "{key} → {want}");
    }
}

#[test]
fn accents_follow_shift_case() {
    let mut r = Rig::en();
    r.tap("Shift");
    r.down(1, "E");
    r.wait(600);
    assert!(r.kb.popup().unwrap().items.contains(&"É".to_string()));
}

#[test]
fn flick_up_types_the_small_symbol() {
    let mut r = Rig::en();
    r.down(1, "q");
    r.move_by(1, "q", 0.0, -60.0);
    r.up(1);
    assert_eq!(r.text, "1");
}

#[test]
fn held_backspace_repeats() {
    let mut r = Rig::en();
    r.type_keys("abcdefgh");
    r.down(1, "Backspace");
    r.wait(1_000);
    r.up(1);
    assert!(r.text.len() < 4, "осталось {:?}", r.text);
}

#[test]
fn dragging_along_space_moves_the_caret_instead_of_typing() {
    let mut r = Rig::en();
    r.down(1, "Space");
    r.move_by(1, "Space", 60.0, 0.0);
    r.up(1);
    assert_eq!(r.text, "");
    assert!(!r.keys.is_empty() && r.keys.iter().all(|k| k.0 == Code::Vk(vk::RIGHT)));
}

// --- сочетания ---

#[test]
fn latched_ctrl_applies_to_one_key() {
    let mut r = Rig::en();
    r.tap("Ctrl");
    r.tap("c");
    r.tap("d");
    assert_eq!(r.keys, [(Code::Char('c'), mods(true, false, false, false))]);
    assert_eq!(r.text, "d");
}

#[test]
fn ctrl_shows_what_shortcuts_do() {
    let mut r = Rig::en();
    r.tap("Ctrl");
    let i = r.kb.find("c").unwrap();
    assert_eq!(r.kb.keys()[i].caption, "Копировать");
}

#[test]
fn ctrl_hides_small_symbols_and_variants() {
    let mut r = Rig::en();
    r.tap("Ctrl");
    r.hold("q", 400);
    assert!(r.kb.popup().is_none());
    assert!(r.kb.keys().iter().all(|k| k.flick.is_none()));
}

#[test]
fn shift_is_highlighted_only_when_pressed_by_hand() {
    let on = |r: &Rig| r.kb.keys()[r.kb.find("Shift").unwrap()].on;
    let mut r = Rig::en().focused();
    assert!(!on(&r), "заглавная в начале предложения включилась сама");
    r.tap("Shift");
    assert!(!on(&r));
    r.wait(500);
    r.tap("Shift");
    assert!(on(&r));
}

#[test]
fn modifiers_combine_with_navigation_keys() {
    let mut r = Rig::en();
    r.tap("Ctrl");
    r.tap("Shift");
    r.tap("Left");
    assert_eq!(r.keys, [(Code::Vk(vk::LEFT), mods(true, false, true, false))]);
}

#[test]
fn second_win_tap_opens_start() {
    let mut r = Rig::en();
    r.tap("Win");
    assert_eq!(r.keys, []);
    r.tap("Win");
    assert_eq!(r.keys, [(Code::Vk(vk::LWIN), Mods::default())]);
}

// --- умный ввод ---

#[test]
fn first_letter_of_each_sentence_is_capitalised() {
    let mut r = Rig::en().focused();
    r.tap("H");
    r.type_keys("i. ");
    r.tap("Y");
    r.type_keys("o");
    assert_eq!(r.text, "Hi. Yo");
}

#[test]
fn automatic_capital_does_not_shift_enter_or_punctuation() {
    let mut r = Rig::en().focused();
    r.tap(",");
    assert_eq!(r.text, ",");
    let mut r = Rig::en().focused();
    r.tap("Enter");
    assert_eq!(r.keys, [(Code::Vk(vk::RETURN), Mods::default())]);
}

#[test]
fn password_field_disables_smart_typing() {
    let mut r = Rig::en();
    r.kb.set_field(Field { before: Some(String::new()), password: true });
    r.type_keys("ab  ");
    assert_eq!(r.text, "ab  ");
    assert!(r.query.is_none());
}

#[test]
fn double_space_makes_a_period() {
    let mut r = Rig::en();
    r.type_keys("ok  ");
    assert_eq!(r.text, "ok. ");
}

#[test]
fn slow_second_space_stays_a_space() {
    let mut r = Rig::en();
    r.type_keys("ok ");
    r.wait(2_000);
    r.type_keys(" ");
    assert_eq!(r.text, "ok  ");
}

#[test]
fn choosing_a_suggestion_replaces_the_word_and_adds_a_space() {
    let mut r = Rig::en();
    r.type_keys("say hel");
    let (seq, word) = r.query.clone().unwrap();
    assert_eq!(word, "hel");
    r.kb.set_suggestions(seq, vec!["hello".into(), "help".into()], None);
    r.tap("hello");
    assert_eq!(r.text, "say hello ");
}

#[test]
fn punctuation_swallows_the_space_added_by_a_suggestion() {
    let mut r = Rig::en();
    r.type_keys("hel");
    let seq = r.query.clone().unwrap().0;
    r.kb.set_suggestions(seq, vec!["hello".into()], None);
    r.tap("hello");
    r.tap(",");
    assert_eq!(r.text, "hello,");
}

#[test]
fn late_suggestions_for_an_older_word_are_ignored() {
    let mut r = Rig::en();
    r.type_keys("he");
    let old = r.query.clone().unwrap().0;
    r.type_keys("l");
    r.kb.set_suggestions(old, vec!["hey".into()], None);
    assert!(r.kb.find("hey").is_none());
}

#[test]
fn known_typo_is_fixed_on_space() {
    let mut r = Rig::en();
    r.type_keys("teh");
    let seq = r.query.clone().unwrap().0;
    r.kb.set_suggestions(seq, vec![], Some("the".into()));
    r.type_keys(" ");
    assert_eq!(r.text, "the ");
}

#[test]
fn moving_the_caret_forgets_the_current_word() {
    let mut r = Rig::en();
    r.type_keys("hel");
    r.tap("Left");
    r.type_keys("p");
    assert_eq!(r.query.unwrap().1, "p");
}

// --- страницы, раскладки, язык ---

#[test]
fn symbol_pages_have_digits_and_lead_back_to_letters() {
    let mut r = Rig::en();
    r.tap("&123");
    r.type_keys("1@");
    r.tap("abc");
    r.tap("q");
    assert_eq!(r.text, "1@q");
}

#[test]
fn symbol_pages_match_the_builtin_ones() {
    let mut r = Rig::en();
    r.tap("&123");
    let digits = "Esc 1 2 3 4 5 6 7 8 9 0 Backspace";
    let last = "Ctrl abc Win Alt , Space . Left Down Right";
    assert_eq!(r.rows(), [digits, "Tab ! @ # $ ^ & _ - = + Enter", "PrevPage NextPage ; : ( ) / ' \" ? Home Up End", last]);
    r.tap("PrevPage"); // уже первая: ничего не меняет
    r.tap("NextPage");
    assert_eq!(r.rows(), [digits, "Tab % [ ] { } < > € £ ¥ Enter", "PrevPage NextPage * ` ° × ÷ ~ | \\ Home Up End", last]);
    r.tap("PrevPage");
    r.tap("@");
    assert_eq!(r.text, "@");
}

#[test]
fn russian_symbol_pages_match_the_builtin_ones() {
    let mut r = Rig::new("ru", Settings::default());
    r.tap("&123");
    assert_eq!(r.rows()[1], "Tab ! @ # $ ₽ & _ - = + Enter");
    assert!(r.rows()[3].starts_with("Ctrl абв "));
    r.hold("$", 400);
    assert_eq!(r.popup_items(), "¥€¢₡₩");
    r.kb.cancel(1);
    r.tap("NextPage");
    assert_eq!(r.rows()[1..3], ["Tab % [ ] { } < > ^ € ¥ Enter", "PrevPage NextPage * № ° × ÷ ~ | \\ Home Up End"]);
}

#[test]
fn russian_layout_matches_the_builtin_one() {
    let mut r = Rig::new("ru", Settings::default());
    let want = [
        "Esc й ц у к е н г ш щ з х ъ Backspace",
        "Tab ф ы в а п р о л д ж э ? Enter",
        "Shift я ч с м и т ь б ю ё , . Shift",
        "Ctrl &123 Win Alt Space Voice Left Right РУС",
    ];
    assert_eq!(r.rows(), want);
    r.type_keys("объём");
    r.tap("Shift");
    r.tap("-");
    assert_eq!(r.text, "объём-");
}

#[test]
fn russian_variants_match_the_builtin_ones() {
    let mut r = Rig::new("ru", Settings::default());
    let expected = [("й", "1"), ("у", "3үұў"), ("г", "7ҕғґ"), ("и", "ії"), ("ь", "ъ"), (",", "(–_)-"), (".", "_,-!?/#;\"…:"), ("?", "!¿")];
    for (key, want) in expected {
        r.hold(key, 400);
        assert_eq!(r.popup_items(), want);
        r.kb.cancel(1);
    }
}

#[test]
fn language_key_switches_between_two_languages_without_a_list() {
    for (lang, label, other) in [("en", "ENG", 1), ("ru", "РУС", 0)] {
        let mut r = Rig::new(lang, Settings::default());
        r.down(1, label);
        assert!(r.kb.popup().is_none());
        r.up(1);
        assert!(r.kb.popup().is_none());
        assert_eq!(r.commands, [Cmd::Language(other)]);
    }
}

#[test]
fn language_key_opens_a_list_of_three_and_picks_from_it() {
    let mut r = Rig::en();
    let mut languages = r.kb.languages().to_vec();
    languages.push(Language::new("de-DE", "DEU", "Deutsch"));
    r.kb.set_languages(languages);
    r.tap("ENG");
    let popup = r.kb.popup().expect("список языков").clone();
    assert_eq!(popup.items, ["English", "Русский", "Deutsch"]);
    let (x, y) = popup.item_rect(1).center();
    let e = r.kb.down(1, x, y, r.now);
    r.apply(e);
    r.up(1);
    assert_eq!(r.commands, [Cmd::Language(1)]);
    assert!(r.kb.popup().is_none());
}

#[test]
fn traditional_layout_has_number_row_and_function_keys() {
    let mut r = Rig::new("en", Settings { traditional: true, ..Settings::default() });
    r.type_keys("5");
    r.tap("Shift");
    r.tap("%");
    assert_eq!(r.text, "5%");
    r.tap("Fn");
    r.tap("F5");
    assert_eq!(r.keys, [(Code::Vk(vk::F1 + 4), Mods::default())]);
}

#[test]
fn traditional_layout_matches_the_builtin_one() {
    let r = Rig::new("en", Settings { traditional: true, ..Settings::default() });
    let want = [
        "Esc ` 1 2 3 4 5 6 7 8 9 0 - = Backspace",
        "Tab q w e r t y u i o p [ ] \\ Del",
        "Caps a s d f g h j k l ; ' Enter",
        "Shift z x c v b n m , . / Up Shift",
        "Ctrl Fn Win Alt Voice Space Alt Ctrl Left Down Right ENG",
    ];
    assert_eq!(r.rows(), want);
    let height = |label: &str| r.kb.keys()[r.kb.find(label).unwrap()].rect.h;
    assert!(height("1") < height("q") * 0.8, "ряд цифр ниже остальных");
}

#[test]
fn traditional_keys_repeat_while_held() {
    let mut r = Rig::new("en", Settings { traditional: true, ..Settings::default() });
    r.hold("e", 1_000);
    r.up(1);
    assert!(r.text.len() > 5 && r.text.chars().all(|c| c == 'e'), "{:?}", r.text);
}

#[test]
fn alt_gr_shows_and_types_the_third_symbol() {
    let mut r = Rig::new("ru", Settings { traditional: true, ..Settings::default() });
    r.kb.set_language(1, Legends(Legends::us().0, [(0x09, '₽')].into()));
    r.tap("Alt\nGr");
    r.tap("₽");
    r.tap("8");
    assert_eq!(r.text, "₽8");
}

#[test]
fn every_layout_fits_the_window_without_overlaps() {
    for lang in ["en", "ru"] {
        for traditional in [false, true] {
            for size in [(1368.0, 413.0), (912.0, 413.0), (800.0, 242.0)] {
                let mut r = Rig::new(lang, Settings { traditional, ..Settings::default() });
                r.kb.resize(size);
                assert!(r.kb.keys().len() > 40, "раскладка пуста");
                let keys: Vec<_> = r.kb.keys().iter().map(|k| (k.label.clone(), k.rect)).collect();
                for (i, (label, a)) in keys.iter().enumerate() {
                    assert!(a.x >= 0.0 && a.y >= 0.0 && a.x + a.w <= size.0 + 0.1 && a.y + a.h <= size.1 + 0.1, "{label} вне окна {size:?}: {a:?}");
                    for (other, b) in &keys[i + 1..] {
                        let apart = a.x + a.w <= b.x + 0.1 || b.x + b.w <= a.x + 0.1 || a.y + a.h <= b.y + 0.1 || b.y + b.h <= a.y + 0.1;
                        assert!(apart, "{label} и {other} пересекаются ({lang}, {size:?})");
                    }
                }
            }
        }
    }
}

// --- панели ---

#[test]
fn toolbar_buttons_issue_commands() {
    let mut r = Rig::en();
    for (label, cmd) in [("Emoji", Cmd::Emoji), ("Voice", Cmd::Voice), ("Float", Cmd::ToggleFloat), ("Close", Cmd::Close)] {
        r.commands.clear();
        r.tap(label);
        assert_eq!(r.commands, [cmd]);
    }
}

#[test]
fn settings_panel_changes_layout_and_size() {
    let mut r = Rig::en();
    r.tap("Settings");
    r.tap("Традиционная");
    r.tap("+");
    assert!(r.kb.settings.traditional);
    assert_eq!(r.kb.settings.size, 110);
    assert_eq!(r.commands, [Cmd::SettingsChanged, Cmd::SettingsChanged]);
    r.tap("Settings");
    assert!(r.kb.find("Tab").is_some(), "повторное нажатие возвращает к клавишам");
}

#[test]
fn transparency_is_chosen_in_the_settings() {
    let mut r = Rig::en();
    assert_eq!(r.kb.settings.transparency, 40);
    r.tap("Settings");
    for (label, want) in [("80 %", 80), ("0 %", 0), ("30 %", 30)] {
        r.tap(label);
        assert_eq!(r.kb.settings.transparency, want);
        let on: Vec<_> = r.kb.keys().iter().filter(|k| k.on && k.label.ends_with('%')).map(|k| k.label.as_str()).collect();
        assert_eq!(on, [label]);
    }
    assert_eq!(r.commands, [Cmd::SettingsChanged, Cmd::SettingsChanged, Cmd::SettingsChanged]);
}

#[test]
fn keyboard_may_cover_the_taskbar_when_asked_in_the_settings() {
    let mut r = Rig::en();
    assert!(r.kb.settings.above_taskbar);
    r.tap("Settings");
    r.tap("Над панелью задач");
    assert!(!r.kb.settings.above_taskbar);
    assert_eq!(r.commands, [Cmd::SettingsChanged]);
}

#[test]
fn updates_are_checked_from_the_settings() {
    let mut r = Rig::en();
    let version = concat!("Версия ", env!("CARGO_PKG_VERSION"));
    r.tap("Settings");
    assert!(r.kb.find(version).is_some());
    r.tap("Проверить обновления");
    assert_eq!(r.commands, [Cmd::CheckUpdates]);

    r.kb.set_updates(Updates::Checking);
    assert!(r.kb.find("Проверяю…").is_some());
    r.tap("Проверить обновления");
    assert_eq!(r.commands.len(), 1, "проверка уже идёт");

    for (result, label) in [(Updates::Failed, "GitHub не отвечает"), (Updates::Latest, "Это последняя версия")] {
        r.kb.set_updates(result);
        assert!(r.kb.find(label).is_some(), "{label}");
        r.tap("Проверить обновления");
        assert_eq!(r.commands.pop(), Some(Cmd::CheckUpdates), "можно проверить ещё раз");
    }
    r.tap("Settings");
    r.tap("Settings");
    assert!(r.kb.find(version).is_some(), "прошлый результат мог устареть");
}

#[test]
fn found_update_is_installed_from_the_settings() {
    let mut r = Rig::en();
    r.kb.set_updates(Updates::Available("9.8.7".into()));
    r.tap("Settings");
    assert!(r.kb.find("Вышла версия 9.8.7").is_some());
    r.tap("Обновить до 9.8.7");
    assert_eq!(r.commands, [Cmd::Update]);
    r.kb.set_updates(Updates::Installing("9.8.7".into()));
    assert!(r.kb.find("Скачиваю…").is_some());
    r.tap("Обновить до 9.8.7");
    assert_eq!(r.commands, [Cmd::Update], "вторая загрузка не нужна");
}

#[test]
fn ctrl_leaves_the_corner_when_asked_in_the_settings() {
    let mut r = Rig::en();
    r.tap("Settings");
    let on = |r: &Rig| r.kb.keys()[r.kb.find("Ctrl в углу").unwrap()].on;
    assert!(on(&r));
    r.tap("Ctrl в углу");
    assert!(!on(&r));
    assert_eq!(r.commands, [Cmd::SettingsChanged]);
    r.tap("Settings");
    assert!(r.rows()[3].starts_with("&123 Ctrl Win Alt "), "{}", r.rows()[3]);
    r.tap("&123");
    assert!(r.rows()[3].starts_with("abc Ctrl Win Alt "), "{}", r.rows()[3]);
}

#[test]
fn ctrl_leaves_the_corner_of_the_traditional_layout_too() {
    let r = Rig::new("en", Settings { traditional: true, ctrl_in_corner: false, ..Settings::default() });
    assert_eq!(r.rows()[4], "Fn Ctrl Win Alt Voice Space Alt Ctrl Left Down Right ENG");
}

#[test]
fn handwriting_is_inserted_after_a_pause_and_can_be_replaced() {
    let mut r = Rig::en();
    r.tap("Settings");
    r.tap("Рукописный ввод");
    let canvas = r.kb.canvas().expect("поле для письма");
    let (x, y) = canvas.center();
    let e = r.kb.down(1, x, y, r.now);
    r.apply(e);
    let e = r.kb.moved(1, x + 40.0, y + 10.0, r.now);
    r.apply(e);
    let effects = r.kb.up(1, r.now);
    let Some(Effect::Recognize { seq, strokes }) = effects.into_iter().find(|e| matches!(e, Effect::Recognize { .. })) else {
        panic!("штрих не ушёл на распознавание")
    };
    assert_eq!(strokes.len(), 1);
    r.kb.set_ink_candidates(seq, vec!["cat".into(), "cut".into()], r.now);
    r.wait(1_500);
    assert_eq!(r.text, "cat ");
    r.tap("cut");
    assert_eq!(r.text, "cut ");
}

#[test]
fn settings_survive_a_round_trip_and_ignore_garbage() {
    let s = Settings {
        traditional: true,
        size: 130,
        theme: 3,
        transparency: 70,
        ctrl_in_corner: false,
        above_taskbar: false,
        sounds: false,
        ..Settings::default()
    };
    assert_eq!(Settings::parse(&s.to_text()), s);
    assert_eq!(Settings::parse("size=999\nчушь\ntheme=abc\ntransparency=100"), Settings { size: 150, transparency: 80, ..Settings::default() });
}

/// У встроенной блок клавиш при смене языка меняет ширину: в русской раскладке колонок больше.
#[test]
fn switching_the_language_or_the_page_keeps_the_width_of_the_keyboard() {
    let edges = |r: &Rig| {
        let rows = r.kb.keys().iter().filter(|k| k.rect.y > 50.0);
        rows.fold((f32::MAX, 0.0f32), |(l, w), k| (l.min(k.rect.x), w.max(k.rect.x + k.rect.w)))
    };
    for size in [(1368.0, 413.0), (912.0, 340.0), (818.0, 297.0)] {
        let mut all = vec![];
        for (lang, label) in [("en", "&123"), ("ru", "&123")] {
            let mut r = Rig::new(lang, Settings::default());
            r.kb.resize(size);
            all.push(edges(&r));
            r.tap(label);
            all.push(edges(&r));
        }
        for (left, right) in &all {
            assert!((left - all[0].0).abs() < 0.1 && (right - all[0].1).abs() < 0.1, "{size:?}: {all:?}");
        }
    }
}
