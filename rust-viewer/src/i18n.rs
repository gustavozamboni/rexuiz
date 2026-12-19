//! The menus' languages (Rexuiz's `dialog_language.qc` and its
//! `prvm_language` cvar). The menus are written in English; [`tr`] gives a
//! text in the language chosen, from the tables of `i18n/CODE.tsv` (one
//! `English<TAB>translation` line each; `\n` and `\t` escaped, `#` lines
//! are comments). A text a table lacks stays in English.
//!
//! The languages are those egui draws right: scripts without shaping.
//! Arabic, Urdu, Hindi and Bengali, among the most spoken, need their
//! letters joined or combined (and Arabic drawn right to left), which egui
//! does not do, so they are not offered. Chinese, Japanese and Korean need
//! a font with their characters: [`cjk_font`] finds the system's, and the
//! program carries none (it stays small).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// The languages offered: `prvm_language` code, name in the language,
/// and its table (empty for English).
pub const LANGUAGES: [(&str, &str, &str); 14] = [
    ("en", "English", ""),
    ("zh", "中文（简体）", include_str!("i18n/zh.tsv")),
    ("es", "Español", include_str!("i18n/es.tsv")),
    ("fr", "Français", include_str!("i18n/fr.tsv")),
    ("pt", "Português", include_str!("i18n/pt.tsv")),
    ("ru", "Русский", include_str!("i18n/ru.tsv")),
    ("de", "Deutsch", include_str!("i18n/de.tsv")),
    ("ja", "日本語", include_str!("i18n/ja.tsv")),
    ("id", "Bahasa Indonesia", include_str!("i18n/id.tsv")),
    ("tr", "Türkçe", include_str!("i18n/tr.tsv")),
    ("ko", "한국어", include_str!("i18n/ko.tsv")),
    ("vi", "Tiếng Việt", include_str!("i18n/vi.tsv")),
    ("it", "Italiano", include_str!("i18n/it.tsv")),
    ("nl", "Nederlands", include_str!("i18n/nl.tsv")),
];

/// The language in use: an index into [`LANGUAGES`]. One for the whole
/// program; in tests, one per thread, so a test changing it does not
/// change the texts other tests see.
#[cfg(not(test))]
static CURRENT: AtomicUsize = AtomicUsize::new(0);
#[cfg(test)]
thread_local! {
    static CURRENT_TEST: AtomicUsize = const { AtomicUsize::new(0) };
}

/// The index of the language in use.
fn index() -> usize {
    #[cfg(not(test))]
    return CURRENT.load(Ordering::Relaxed);
    #[cfg(test)]
    return CURRENT_TEST.with(|c| c.load(Ordering::Relaxed));
}

/// The tables, parsed once.
fn tables() -> &'static Vec<HashMap<String, &'static str>> {
    static TABLES: OnceLock<Vec<HashMap<String, &'static str>>> = OnceLock::new();
    TABLES.get_or_init(|| LANGUAGES.iter().map(|(_, _, text)| parse(text)).collect())
}

/// A table's entries: English (unescaped) to translation. The
/// translations are leaked once when escaped, else borrowed.
fn parse(text: &'static str) -> HashMap<String, &'static str> {
    let unescape = |s: &str| s.replace("\\n", "\n").replace("\\t", "\t");
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (en, tr) = l.split_once('\t')?;
            let tr: &'static str = if tr.contains('\\') { Box::leak(unescape(tr).into_boxed_str()) } else { tr };
            Some((unescape(en), tr))
        })
        .collect()
}

/// `text` in the language in use (itself when not translated).
pub fn tr(text: &'static str) -> &'static str {
    let i = index();
    if i == 0 {
        return text;
    }
    tables()[i].get(text).copied().unwrap_or(text)
}

/// [`tr`] of a text made at run time (a format's pieces stay English).
pub fn tr_owned(text: &str) -> String {
    let i = index();
    if i == 0 {
        return text.to_string();
    }
    tables()[i].get(text).map_or_else(|| text.to_string(), |t| (*t).to_string())
}

/// [`tr`] of `pattern` with each `{}` replaced by the next of `args`.
pub fn trf(pattern: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut rest = tr(pattern);
    for a in args {
        match rest.split_once("{}") {
            Some((before, after)) => {
                out.push_str(before);
                out.push_str(&a.to_string());
                rest = after;
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

/// The language code in use.
pub fn current() -> &'static str {
    LANGUAGES[index()].0
}

/// The language of `prvm_language` (`code`), else of the system's locale
/// (`LC_ALL`, `LC_MESSAGES`, `LANG`, as "pt_BR.UTF-8"), else English.
pub fn choose(code: Option<&str>) -> &'static str {
    let wanted = code.filter(|c| !c.is_empty()).map(str::to_string).or_else(|| {
        ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty() && s != "C" && s != "POSIX"))
    });
    let wanted = wanted.unwrap_or_default().to_ascii_lowercase();
    let short = wanted.split(['_', '-', '.', '@']).next().unwrap_or_default();
    LANGUAGES.iter().find(|(c, _, _)| *c == short).map_or("en", |(c, _, _)| c)
}

/// Use the language `code` (English when not offered). Returns whether it
/// changed.
pub fn set(code: &str) -> bool {
    let i = LANGUAGES.iter().position(|(c, _, _)| *c == code).unwrap_or(0);
    #[cfg(not(test))]
    return CURRENT.swap(i, Ordering::Relaxed) != i;
    #[cfg(test)]
    return CURRENT_TEST.with(|c| c.swap(i, Ordering::Relaxed)) != i;
}

/// Whether `code` writes with Chinese, Japanese or Korean characters.
pub fn needs_cjk(code: &str) -> bool {
    matches!(code, "zh" | "ja" | "ko")
}

/// A system font with the characters of `code` (Chinese, Japanese,
/// Korean): its bytes and the face's index in a collection, from the
/// usual places of Linux, Android, Windows and macOS.
pub fn cjk_font(code: &str) -> Option<(Vec<u8>, u32)> {
    // Noto CJK collections hold Japanese, Korean, Simplified and
    // Traditional Chinese faces, in that order (`.ttc` index).
    let noto = match code {
        "ja" => 0,
        "ko" => 1,
        _ => 2,
    };
    let candidates: [(&str, u32); 14] = [
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", noto),
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", noto),
        ("/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc", noto),
        ("/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc", noto),
        ("/system/fonts/NotoSansCJK-Regular.ttc", noto),
        ("/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf", 0),
        ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
        ("/system/fonts/DroidSansFallback.ttf", 0),
        ("C:\\Windows\\Fonts\\msyh.ttc", 0),
        ("C:\\Windows\\Fonts\\YuGothM.ttc", 0),
        ("C:\\Windows\\Fonts\\malgun.ttf", 0),
        ("/System/Library/Fonts/PingFang.ttc", 0),
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
        ("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0),
    ];
    candidates.iter().find_map(|(path, index)| Some((std::fs::read(path).ok()?, *index)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_follow_the_language_and_fall_back_to_english() {
        set("fr");
        assert_eq!(tr("Resume"), "Reprendre");
        assert_eq!(tr("not a menu text"), "not a menu text");
        assert_eq!(trf("Load game ({} saved)", &[&3]), "Charger une partie (3 sauvegardées)");
        set("en");
        assert_eq!(tr("Resume"), "Resume");
        assert_eq!(choose(Some("pt")), "pt");
        assert_eq!(choose(Some("xx")), "en");
    }

    /// Every text the viewer's code passes to `tr` or `trf` is in every
    /// language's table: a new or changed menu text must be translated in
    /// each one. Names kept as they are everywhere are listed here.
    #[test]
    fn every_text_is_translated_in_every_language() {
        const KEPT: [&str; 5] = ["Rexuiz", "HUD", "Akimbo", "Joy-Cons (Switch 2)", "not a menu text"];
        let mut texts = std::collections::BTreeSet::new();
        let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().map(Result::unwrap) {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let code = std::fs::read_to_string(&path).unwrap();
                    for call in ["tr(\"", "trf(\""] {
                        for (at, _) in code.match_indices(call) {
                            // A call, not the end of another name (`attr(`).
                            if code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                                continue;
                            }
                            let mut text = String::new();
                            let mut chars = code[at + call.len()..].chars();
                            while let Some(c) = chars.next() {
                                match c {
                                    '"' => break,
                                    '\\' => match chars.next() {
                                        Some('n') => text.push('\n'),
                                        Some('t') => text.push('\t'),
                                        Some(c) => text.push(c),
                                        None => break,
                                    },
                                    c => text.push(c),
                                }
                            }
                            texts.insert(text);
                        }
                    }
                }
            }
        }
        assert!(texts.len() > 100, "{} texts found", texts.len());
        for (code, _, table) in LANGUAGES.iter().skip(1) {
            let table = parse(table);
            let missing: Vec<_> = texts.iter().filter(|t| !KEPT.contains(&t.as_str()) && !table.contains_key(*t)).collect();
            assert!(missing.is_empty(), "{code}.tsv lacks {missing:?}");
        }
    }

    #[test]
    fn every_table_reads_and_keeps_its_placeholders() {
        for (code, _, text) in LANGUAGES.iter().skip(1) {
            let table = parse(text);
            assert!(table.len() > 100, "{code}: {} texts", table.len());
            for (en, t) in &table {
                assert_eq!(en.matches("{}").count(), t.matches("{}").count(), "{code}: {en:?} -> {t:?}");
            }
        }
    }
}
