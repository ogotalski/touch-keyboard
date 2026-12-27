//! Фоновый поток: подсказки слов, исправление опечаток, распознавание рукописного текста.
//! Всё делает сама Windows, ничего не уходит в сеть.

use super::{Mailbox, Reply};
use crate::keyboard::Stroke;
use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use windows::Data::Text::TextPredictionGenerator;
use windows::Foundation::Collections::IIterable;
use windows::Foundation::Point;
use windows::UI::Input::Inking::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{HSTRING, PWSTR, Result};

pub enum Ask {
    Words { seq: u64, tag: String, word: String, before: Vec<String> },
    Ink { seq: u64, tag: String, strokes: Vec<Stroke> },
}

pub fn start(mailbox: Mailbox) -> Sender<Ask> {
    let (tx, rx) = channel::<Ask>();
    std::thread::spawn(move || {
        let mut brain = Brain::new();
        while let Ok(mut ask) = rx.recv() {
            // Пока думали, могли допечатать: отвечаем только на последний вопрос.
            while let Ok(newer) = rx.try_recv() {
                ask = newer;
            }
            mailbox.send(match ask {
                Ask::Words { seq, tag, word, before } => {
                    let list = brain.suggest(&tag, &word, before).unwrap_or_default();
                    let correction = brain.correct(&tag, &word).ok().flatten();
                    Reply::Words { seq, list, correction }
                }
                Ask::Ink { seq, tag, strokes } => Reply::Ink { seq, list: brain.recognize(&tag, &strokes).unwrap_or_default() },
            });
        }
    });
    tx
}

#[derive(Default)]
struct Brain {
    predictors: HashMap<String, TextPredictionGenerator>,
    checkers: HashMap<String, ISpellChecker>,
}

impl Brain {
    fn new() -> Self {
        // Уже инициализированный поток — не ошибка.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        Self::default()
    }

    fn suggest(&mut self, tag: &str, word: &str, before: Vec<String>) -> Result<Vec<String>> {
        if !self.predictors.contains_key(tag) {
            self.predictors.insert(tag.into(), TextPredictionGenerator::Create(&HSTRING::from(tag))?);
        }
        let predictor = &self.predictors[tag];
        let found = if word.is_empty() {
            let words: IIterable<HSTRING> = before.iter().map(HSTRING::from).collect::<Vec<_>>().try_into()?;
            predictor.GetNextWordCandidatesAsync(6, &words)?.get()?
        } else {
            predictor.GetCandidatesAsync(&HSTRING::from(word))?.get()?
        };
        let list = found.into_iter().map(|s| s.to_string()).collect();
        Ok(rank(list, word))
    }

    /// Замена опечатки, если слово отличается от лучшего варианта ровно одним промахом.
    fn correct(&mut self, tag: &str, word: &str) -> Result<Option<String>> {
        if word.chars().skip(1).any(char::is_uppercase) {
            return Ok(None); // аббревиатура или имя вида iPhone
        }
        if !self.checkers.contains_key(tag) {
            let checker = unsafe {
                let factory: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)?;
                factory.CreateSpellChecker(&HSTRING::from(tag))?
            };
            self.checkers.insert(tag.into(), checker);
        }
        unsafe {
            let checker = &self.checkers[tag];
            let mut error = None;
            checker.Check(&HSTRING::from(word))?.Next(&mut error).ok()?;
            if error.is_none() {
                return Ok(None);
            }
            let mut first = [PWSTR::null()];
            let mut count = 0;
            checker.Suggest(&HSTRING::from(word))?.Next(&mut first, Some(&mut count)).ok()?;
            if count == 0 {
                return Ok(None);
            }
            let best = first[0].to_string().unwrap_or_default();
            CoTaskMemFree(Some(first[0].0 as _));
            Ok(is_single_slip(word, &best).then_some(best))
        }
    }

    fn recognize(&self, tag: &str, strokes: &[Stroke]) -> Result<Vec<String>> {
        let container = InkStrokeContainer::new()?;
        let builder = InkStrokeBuilder::new()?;
        for s in strokes.iter().filter(|s| !s.is_empty()) {
            // Точка — тоже штрих, но построителю нужны хотя бы две.
            let mut points: Vec<Point> = s.iter().map(|&(x, y)| Point { X: x, Y: y }).collect();
            if points.len() == 1 {
                points.push(Point { X: points[0].X + 0.5, Y: points[0].Y + 0.5 });
            }
            let points: IIterable<Point> = points.try_into()?;
            container.AddStroke(&builder.CreateStroke(&points)?)?;
        }
        let recognizers = InkRecognizerContainer::new()?;
        let marks: &[&str] = match tag.split('-').next().unwrap_or_default() {
            "ru" => &["русск", "Russian"],
            "de" => &["Deutsch", "German"],
            _ => &["English (US)"],
        };
        for r in recognizers.GetRecognizers()? {
            let name = r.Name()?.to_string();
            if marks.iter().any(|m| name.contains(m)) {
                recognizers.SetDefaultRecognizer(&r)?;
                break;
            }
        }
        // Слова приходят по отдельности: первый вариант — лучшие версии всех слов подряд.
        let mut lines: Vec<String> = vec![];
        for (i, result) in recognizers.RecognizeAsync(&container, InkRecognitionTarget::All)?.get()?.into_iter().enumerate() {
            let words: Vec<String> = result.GetTextCandidates()?.into_iter().map(|w| w.to_string()).collect();
            let Some(best) = words.first().cloned() else { continue };
            if i == 0 {
                lines = words;
            } else {
                lines.iter_mut().for_each(|l| *l = format!("{l} {best}"));
            }
        }
        lines.truncate(6);
        Ok(lines)
    }
}

/// Ровно одна перестановка соседних букв, лишняя, пропущенная или (в длинном слове) перепутанная буква.
fn is_single_slip(typed: &str, meant: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (typed.chars().collect(), meant.chars().collect());
    let same_start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[same_start..], &b[same_start..]);
    let swapped = x.len() >= 2 && x.len() == y.len() && x[0] == y[1] && x[1] == y[0] && x[2..] == y[2..];
    let missed = !y.is_empty() && *x == y[1..];
    let extra = !x.is_empty() && x[1..] == *y;
    let replaced = !x.is_empty() && !y.is_empty() && x[1..] == y[1..] && x[0].is_uppercase() == y[0].is_uppercase();
    (a.len() >= 3 && swapped) || (a.len() >= 4 && (missed || extra)) || (a.len() >= 5 && replaced)
}

/// Сначала продолжения набранного, потом похожие слова; регистр — как у набранного.
fn rank(list: Vec<String>, word: &str) -> Vec<String> {
    let typed = word.to_lowercase();
    let capital = word.chars().next().is_some_and(char::is_uppercase);
    let all_caps = capital && word.chars().count() > 1 && !word.chars().any(char::is_lowercase);
    let (mut out, rest): (Vec<_>, Vec<_>) = list.into_iter().partition(|s| s.to_lowercase().starts_with(&typed));
    out.extend(rest);
    let mut seen = std::collections::HashSet::new();
    out.into_iter()
        .map(|s| match s.chars().next() {
            _ if all_caps => s.to_uppercase(),
            Some(first) if capital => first.to_uppercase().chain(s.chars().skip(1)).collect(),
            _ => s,
        })
        .filter(|s| s != word && seen.insert(s.clone()))
        .take(6)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuations_come_first_and_keep_the_typed_case() {
        let list = ["yep", "hello", "help"].map(String::from).to_vec();
        assert_eq!(rank(list.clone(), "hel"), ["hello", "help", "yep"]);
        assert_eq!(rank(list.clone(), "Hel"), ["Hello", "Help", "Yep"]);
        assert_eq!(rank(list, "HEL"), ["HELLO", "HELP", "YEP"]);
    }

    #[test]
    fn english_words_are_suggested() {
        let mut b = Brain::new();
        assert!(b.suggest("en-US", "hel", vec![]).unwrap().contains(&"hello".into()));
    }

    // Тестам russian_* нужны русские словари Windows; на раннере GitHub их нет, там они пропускаются.
    #[test]
    fn russian_words_are_suggested() {
        let mut b = Brain::new();
        assert!(b.suggest("ru", "прив", vec![]).unwrap().contains(&"привет".into()));
    }

    #[test]
    fn windows_suggests_the_next_word() {
        let mut b = Brain::new();
        let next = b.suggest("en-US", "", vec!["how".into(), "are".into()]).unwrap();
        assert!(!next.is_empty());
    }

    fn corrects(tag: &str, cases: &[(&str, Option<&str>)]) {
        let mut b = Brain::new();
        for (typed, want) in cases {
            assert_eq!(b.correct(tag, typed).unwrap().as_deref(), *want, "{typed}");
        }
    }

    #[test]
    fn single_slips_are_corrected() {
        corrects("en-US", &[("teh", Some("the")), ("Teh", Some("The")), ("recieve", Some("receive")), ("dont", Some("don't")), ("helo", Some("hello"))]);
    }

    #[test]
    fn jargon_names_and_slang_are_left_alone() {
        corrects("en-US", &[("the", None), ("kubectl", None), ("gradle", None), ("im", None), ("HTE", None)]);
    }

    #[test]
    fn russian_slips_are_corrected() {
        corrects("ru", &[("превет", Some("привет")), ("програма", Some("программа")), ("сдесь", Some("здесь"))]);
    }

    #[test]
    fn russian_slang_is_left_alone() {
        corrects("ru", &[("котлин", None), ("щас", None), ("ичо", None), ("корова", None)]);
    }

    #[test]
    fn handwriting_is_recognised() {
        // Печатная «H»: две вертикали и перекладина.
        let line = |a: (f32, f32), b: (f32, f32)| (0..=20).map(|i| i as f32 / 20.0).map(|t| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)).collect::<Stroke>();
        let h = vec![line((100.0, 100.0), (100.0, 220.0)), line((170.0, 100.0), (170.0, 220.0)), line((100.0, 160.0), (170.0, 160.0))];
        let got = Brain::new().recognize("en-US", &h).unwrap();
        assert!(got.iter().any(|s| s.eq_ignore_ascii_case("h")), "{got:?}");
    }
}
