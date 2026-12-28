//! What tells the title of a slide from another one: whether both name the same with another number or date, and which numbers in them are names.
use crate::{model::{element_list, Deck, Element, PlaceholderKind, Slide}, report::ReportInput};
use std::{borrow::Cow, collections::BTreeSet};

/// Names of periods, numbers in words, and what is counted. The next report about the same has others.
const PERIODS: &[&str] = &[
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december",
    "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
    "mon", "tue", "wed", "thu", "fri", "sat", "sun", "spring", "summer", "autumn", "winter", "year", "years", "month", "months", "week", "weeks", "quarter", "half",
    "next", "last", "previous", "current", "this", "ago", "today", "yesterday", "tomorrow", "day", "days", "hour", "hours", "minute", "minutes", "fy", "cy", "qtr", "ytd",
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "twenty", "hundred", "dozen", "thousand", "thousands", "million", "millions", "billion", "billions",
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "euro", "euros", "dollar", "dollars", "pound", "pounds", "percent", "people",
];

/// Japanese numbers in words, and what stands behind them where they count something. 「一覧」 is no number.
const NUMERALS: &str = "一二三四五六七八九十百千";
const COUNTERS: &str = "つ件個人社校店回本点段部月年日期章番号位割倍時分週台枚冊階";

/// What a number is the name of that stands in front of it.
const PLACES: [&str; 14] = ["号機", "号館", "号棟", "号室", "号", "番", "班", "課", "章", "組", "便", "線", "階", "丁目"];

/// What stands behind a number with 「第」 that belongs to the calendar or counts what comes again: 「第 2 回」 is the next one of the same.
const TURNS: &str = "期季学週回次位部年月日";

/// What has a number or a letter as its name, also in front of it, as in "Second floor".
const HOUSES: [&str; 26] = [
    "floor", "hall", "room", "building", "house", "office", "team", "group", "class", "shift", "line", "plant", "site", "store", "shop", "branch", "ward", "district", "division", "platform",
    "track", "lane", "factory", "warehouse", "school", "gate",
];

/// What has a long number as its name. Behind any other word such a number is an amount.
const FILES: [&str; 26] = [
    "incident", "ticket", "case", "issue", "order", "room", "contract", "project", "invoice", "request", "change", "problem", "number", "article", "product", "batch", "flight", "claim", "patient",
    "customer", "account", "machine", "vehicle", "案件", "障害", "部屋",
];

/// What has a letter in front of it as its name, as in 「A 社」.
const LETTERED: [&str; 13] = ["社", "案", "棟", "班", "組", "店", "型", "群", "区", "室", "チーム", "コース", "プラン"];

/// What a number in thousands or in millions has in front of its unit, as in 「410 百万円」.
const SCALES: &str = "十百千万億兆";

/// What stands behind such a sign is an amount, as in "Open tickets: 85" and "Revenue $85".
const SIGNS: &str = ":([$€£¥￥+=~≈<>";

/// Numbers in words that tell which one of several something is.
const ORDER: [&str; 23] = [
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "twenty",
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
];

/// Words of more than three letters that stand in texts about anything.
const GRAMMAR: [&str; 38] = [
    "about", "after", "also", "because", "been", "before", "does", "each", "from", "have", "into", "more", "most", "only", "some", "such", "than", "that", "their",
    "them", "then", "there", "these", "they", "those", "very", "were", "what", "when", "where", "which", "while", "will", "with", "your", "both", "just", "here",
];

/// Letters of Japanese, Chinese and Korean, which stand without blanks between the words.
fn wide(character: char) -> bool { character >= '\u{2e80}' }

/// Letters, digits and signs that are as wide as Japanese ones in their usual form: 「ＡＩ」 is "AI".
pub(crate) fn usual(character: char) -> char {
    match character { '\u{3000}' => ' ', '\u{ff01}'..='\u{ff5e}' => char::from_u32(character as u32 - 0xfee0).unwrap_or(character), _ => character }
}

/// A text with a number and a full stop for each number in a circle: 「施策①」 is 「施策1.」.
fn uncircled(text: &str) -> Cow<'_, str> {
    let number = |character: char| match character { '①'..='⑳' => Some(character as u32 - 0x245f), '❶'..='❿' => Some(character as u32 - 0x2775), _ => None };
    if !text.contains(|character| number(character).is_some()) { return Cow::Borrowed(text); }
    Cow::Owned(text.chars().map(|character| number(character).map_or_else(|| character.to_string(), |number| format!("{number}."))).collect())
}

fn hiragana(character: char) -> bool { ('\u{3040}'..='\u{309f}').contains(&character) }

fn katakana(character: char) -> bool { matches!(character, '\u{30a1}'..='\u{30fa}' | '\u{30fc}'..='\u{30ff}' | '\u{ff66}'..='\u{ff9f}') }

/// A word in small letters: one that tells what a text is about, any other one, or a period or a number with what it counts.
#[derive(Debug, PartialEq)]
enum Word { Telling(String), Other(String), Period(String) }

/// The words of a text in their order. Those of more than three letters and abbreviations tell something. In Japanese a run of katakana is a word, and so is
/// each other character, of which hiragana tell nothing, for most of the grammar is written in them. The unit of a number belongs to it, as in 「40 件」, and so does
/// 「第」 in front of it. What stands behind the number of a chapter, as in 「1. 概要」, is no unit.
fn words(text: &str) -> Vec<Word> {
    let all: Vec<char> = uncircled(text).chars().map(usual).collect();
    let get = |at: usize| all.get(at).copied().unwrap_or(' ');
    let run = |from: usize, is: &dyn Fn(char) -> bool| all.iter().skip(from).take_while(|character| is(**character)).count();
    let (mut at, mut found) = (0, Vec::new());
    while let Some(&first) = all.get(at) {
        let (next, numerals) = (get(at + 1), run(at, &|character| NUMERALS.contains(character)));
        let half = |at: usize| get(at) == '半' && get(at + 1) == '期';
        let ordinal = at > 0 && (all[at - 1] == '第' || at > 1 && all[at - 1] == ' ' && all[at - 2] == '第');
        let counts = if first.is_ascii_digit() {
            let digits = run(at, &|character| character.is_ascii_digit() || matches!(character, '.' | ','));
            let unit = digits + usize::from(get(at + digits) == ' ');
            let scale = run(at + unit, &|character| SCALES.contains(character));
            let is_unit = |letters: usize| !ordinal || TURNS.contains(get(at + unit)) || PLACES.contains(&all[at + unit..at + unit + letters].iter().collect::<String>().as_str());
            match run(at + unit, &|character| wide(character) && character.is_alphabetic() && !hiragana(character) && !katakana(character)) {
                letters if letters > 0 && letters < scale + 3 && !matches!(all[at + digits - 1], '.' | ',') && is_unit(letters) => unit + letters,
                _ if get(at + unit) == '%' => unit + 1,
                _ => digits,
            }
        } else if numerals > 0 && COUNTERS.contains(get(at + numerals)) {
            numerals + 1
        } else if numerals > 0 && get(at + numerals - 1) == '四' && half(at + numerals) {
            numerals + 2
        } else if numerals > 0 && ordinal {
            numerals
        } else if "上下前後".contains(first) && half(at + 1) {
            3
        } else if "月火水木金土日".contains(first) && next == '曜' || "上下前後今来昨当翌本先次".contains(first) && "期月年週日".contains(next) || first == '午' && "前後".contains(next) {
            2
        } else {
            usize::from("春夏秋冬".contains(first))
        };
        let mut length = counts.max(1);
        if counts > 0 {
            found.push(Word::Period(ordinal.then_some('第').into_iter().chain(all[at..at + counts].iter().copied()).collect()));
        } else if first.is_alphabetic() && !(first == '第' && (next.is_numeric() || NUMERALS.contains(next) || next == ' ' && get(at + 2).is_ascii_digit())) {
            length = if katakana(first) { run(at, &|character| katakana(character)) } else if wide(first) { 1 } else { run(at, &|character| character.is_alphabetic() && !wide(character)) };
            let word = &all[at..at + length];
            let text = word.iter().collect::<String>().to_lowercase();
            let tells = if wide(first) { !hiragana(first) } else { length > 3 && !GRAMMAR.contains(&text.as_str()) || length > 1 && word.iter().all(|character| character.is_uppercase()) };
            found.push(if PERIODS.contains(&text.as_str()) {
                Word::Period(text)
            } else if !tells {
                Word::Other(text)
            } else {
                // "Visitor" and "visitors" are the same word.
                Word::Telling(text.strip_suffix('s').filter(|_| length > 3).map(str::to_owned).unwrap_or(text))
            });
        }
        at += length;
    }
    found
}

/// What a text says beside numbers and periods.
fn named(text: &str) -> String {
    words(text).into_iter().filter_map(|word| match word { Word::Telling(text) | Word::Other(text) => Some(text), Word::Period(_) => None }).collect::<Vec<_>>().join(" ")
}

/// Whether two titles differ in more than a number or a date.
pub(crate) fn other_words(title: &str, other: &str) -> bool { title.trim() != other.trim() && named(title) != named(other) }

/// The number that the name of a period or a count begins with, in digits or in Japanese, and what stands behind it.
fn figure(text: &str) -> (&str, &str) {
    let text = text.trim_start_matches('第');
    let end = |is: &dyn Fn(char) -> bool| text.find(|character: char| !is(character)).unwrap_or(text.len());
    let (figure, unit) = text.split_at(end(&|character| character.is_ascii_digit()).max(end(&|character| NUMERALS.contains(character))));
    (figure, unit.trim_matches([' ', '.', ',']))
}

/// Which one of several a number in words tells.
fn ordinal(text: &str) -> Option<usize> { ORDER.iter().position(|word| *word == text).map(|at| match at { 0..=11 => at + 1, 12 => 20, _ => at - 12 }) }

/// Whether it is one of the words from "first" on. "Three shops" are not the third one.
fn is_ordinal(text: &str) -> bool { ORDER[13..].contains(&text) }

/// The letter that is the name of something in a part of a title, as in "Plan A" and 「A 社の提案」.
fn letter(part: &str) -> Option<String> {
    let all: Vec<char> = part.chars().map(usual).collect();
    let (is_word, before) = (|character: &char| character.is_ascii_alphanumeric(), |at: usize| all[..at].iter().collect::<String>());
    all.iter().enumerate().filter(|(_, character)| character.is_ascii_uppercase()).find(|(at, _)| {
        let rest = all[at + 1..].iter().collect::<String>();
        let ends = rest.trim_start().chars().next().is_none_or(|next| !next.is_alphanumeric());
        let behind = || matches!(words(&before(*at)).last(), Some(Word::Telling(_)));
        !all[..*at].last().is_some_and(is_word) && !rest.starts_with(|next| is_word(&next)) && (LETTERED.iter().any(|name| rest.trim_start().starts_with(name)) || ends && behind())
    }).map(|(_, letter)| letter.to_string())
}

/// The numbers and letters in a title that are names: those behind a word, as in "Hall 2", and those of rooms, chapters and the like, as in 「3 号室」 and 「第 2 工場」. An amount
/// is none, as in "Response time 12 ms" and 「稼働率 85 パーセント」: no word is without a vowel, and one in katakana behind a number says what is counted.
fn numbered(title: &str) -> Vec<String> {
    let is_unit = |word: &str| word.starts_with(katakana) || word.is_ascii() && !word.contains(['a', 'e', 'i', 'o', 'u', 'y']);
    title.split(|character| SIGNS.contains(character)).flat_map(|part| {
        let all = words(part);
        let text = |at: usize| match all.get(at) { Some(Word::Telling(text) | Word::Other(text)) => text.as_str(), _ => "" };
        let is_file = |at: usize| FILES.contains(&text(at - 1)) || at > 1 && FILES.contains(&[text(at - 2), text(at - 1)].concat().as_str());
        all.iter().enumerate().filter_map(|(at, word)| {
            let Word::Period(name) = word else { return None };
            let (figure, unit) = figure(name);
            let alone = match all.get(at + 1) { Some(Word::Period(_)) => false, Some(Word::Telling(next) | Word::Other(next)) => !is_unit(next), None => true };
            let behind = at > 0 && matches!(all[at - 1], Word::Telling(_)) && alone;
            if let Some(number) = ordinal(name) { return (is_ordinal(name) && HOUSES.contains(&text(at + 1)) || behind && at + 1 == all.len()).then(|| number.to_string()); }
            let is_name = match figure.chars().count() {
                0 => false,
                _ if PLACES.contains(&unit) || unit.starts_with('号') => true,
                _ if name.starts_with('第') => unit.is_empty() && alone && !text(at + 1).starts_with(|next| TURNS.contains(next)),
                1..=3 => unit.is_empty() && behind,
                4 if ("1900".."2100").contains(&figure) => false,
                _ => unit.is_empty() && behind && is_file(at),
            };
            is_name.then(|| figure.to_owned())
        }).chain(letter(part)).collect::<Vec<_>>()
    }).collect()
}

/// Whether a comment on a slide with one of these titles is on something else on one with the other: another name, or another number that is a name.
pub(crate) fn other_name(title: &str, other: &str) -> bool { other_words(title, other) || title.trim() != other.trim() && numbered(title) != numbered(other) }

/// A title without its line ends and blanks, which a design sets as it has room.
pub(crate) fn bare(title: &str) -> String { title.chars().map(usual).filter(|character| !character.is_whitespace()).collect() }

/// The title that stands on a slide by now.
fn on_slide(slide: &Slide) -> Option<String> {
    let designed = format!("{}-title", slide.id);
    element_list(&slide.elements).into_iter().find_map(|element| match element { Element::Text { id, text, .. } if id == "title" || *id == designed => Some(bare(text)), _ => None })
}

/// Takes the titles of the report and of its sections from where only a program shows them, once the slides do not say them any more: from the names of the slides, which get
/// the title that stands on them or their number, and from the properties of the file. Answers with the IDs of these slides and with the other title of the file, if it needs one.
pub(crate) fn forget(deck: &mut Deck, report: &ReportInput) -> (Vec<String>, Option<String>) {
    let says = |slide: &Slide, title: &str| element_list(&slide.elements).into_iter().any(|element| match element {
        Element::Text { text, .. } | Element::Shape { text, .. } => bare(text).contains(&bare(title)),
        Element::Table { rows, .. } => rows.iter().flatten().any(|cell| bare(cell).contains(&bare(title))),
        _ => false,
    });
    let own = |slide: &Slide| slide.elements.iter().find_map(|element| match element {
        Element::Text { id, text, format, .. } if id == "title" || id.ends_with("-title") || format.placeholder.as_ref().is_some_and(|placeholder| placeholder.kind == PlaceholderKind::Title) =>
            Some(text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect::<String>()).filter(|text| !text.is_empty()),
        _ => None,
    });
    let titles: BTreeSet<&str> = std::iter::once(&report.title).chain(report.sections.iter().map(|section| &section.title)).map(String::as_str).collect();
    let mut renamed = Vec::new();
    for (index, slide) in deck.slides.iter_mut().enumerate() {
        let now: &Slide = slide;
        if !titles.contains(now.title.as_str()) || says(now, &now.title) { continue; }
        let title = own(now).unwrap_or_else(|| format!("Slide {}", index + 1));
        slide.title = title;
        renamed.push(slide.id.clone());
    }
    let hidden = titles.contains(deck.title.as_str()) && !deck.slides.iter().any(|slide| says(slide, &deck.title));
    (renamed, deck.slides.first().filter(|_| hidden).map(|slide| slide.title.clone()))
}

/// Whether a slide has this title by now.
pub(crate) fn has_title(slide: &Slide, title: &str) -> bool { on_slide(slide).is_some_and(|own| own == bare(title)) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_can_be_a_name() {
        for (title, expected) in [
            ("Hall 2", &["2"][..]), ("Room 12: the plan", &["12"]), ("3 号室の使い方", &["3"]), ("三号館", &["三"]), ("Goals 2026", &[]), ("Sales rose by 12%", &[]), ("Top 5 shops", &[]), ("12 people in 3 teams", &[]), ("4 月の予定", &[]), ("第2四半期", &[]), ("June 3", &[]),
            ("Phase 2: what comes next", &["2"]), ("Hall #2", &["2"]), ("Open tickets (85)", &[]), ("Cost per visit $85", &[]), ("Response time 12 ms", &[]), ("Uptime 98 %", &[]), ("営業利益 120百万円", &[]), ("稼働率 85 パーセント", &[]), ("会議室 3", &["3"]),
            ("第2会議室の設備", &["2"]), ("2号店の売上", &["2"]), ("第1工場の稼働率", &["1"]), ("第 2 回の会議", &[]), ("第四季度重点", &[]), ("施策①", &["1"]), ("①概要", &[]), ("1. 概要", &[]), ("First floor", &["1"]), ("First results", &[]), ("Phase two", &["2"]),
            ("Three shops look for a manager", &[]), ("Incident 4711", &["4711"]), ("Room 1204: heating", &["1204"]), ("Visitors 4711", &[]), ("Incident 2026", &[]), ("Plan A: rent a floor", &["A"]), ("A社の提案", &["A"]), ("Building A Better Office", &[]), ("IT 部門の案", &[]),
        ] { assert_eq!(numbered(title), expected, "{title}"); }
        // What the number of a chapter stands in front of is a word, and no unit.
        assert_eq!((named("1. 概要"), named("①概要"), named("3 拠点の売上")), ("概 要".to_owned(), "概 要".to_owned(), "の 売 上".to_owned()));
    }

    #[test]
    fn words_are_told_from_periods_and_numbers() {
        let found = |text: &str| words(text).into_iter().map(|word| match word { Word::Telling(word) => word, Word::Other(word) => format!("({word})"), Word::Period(name) => format!("[{name}]") }).collect::<Vec<_>>().join(" ");
        for (text, expected) in [
            ("The visitors of 2026", "(the) visitor (of) [2026]"), ("Visitor and VISITORS, AI", "visitor (and) visitor ai"), ("Three shops in May", "[three] shop (in) [may]"), ("ＡＩ の使い方", "ai (の) 使 (い) 方"),
            ("40 件の申請", "[40 件] (の) 申 請"), ("売上 410 百万円", "売 上 [410 百万円]"), ("Up 98 %", "(up) [98 %]"), ("店舗は 12% 増", "店 舗 (は) [12%] 増"), ("二人で三回", "[二人] (で) [三回]"), ("一覧", "一 覧"), ("上半期と第2四半期", "[上半期] (と) [第2] [四半期]"), ("第二四半期", "[第二四半期]"), ("第 2 四半期", "[第2] [四半期]"), ("第四季度", "[第四] 季 度"), ("午前と午後", "[午前] (と) [午後]"), ("月曜の会議", "[月曜] (の) 会 議"), ("春の新人", "[春] (の) 新 人"),
        ] { assert_eq!(found(text), expected, "{text}"); }
    }

    #[test]
    fn a_date_or_an_amount_makes_no_other_title() {
        for (title, other, words, name) in [
            ("Costs", " Costs ", false, false), ("Sales of May", "Sales of June", false, false), ("Goals 2026", "Goals 2027", false, false), ("売上 410 百万円", "売上 433 百万円", false, false),
            ("Hall 2", "Hall 3", false, true), ("第1工場", "第2工場", false, true), ("Costs", "Risks", true, true), ("費用", "売上", true, true),
        ] { assert_eq!((other_words(title, other), other_name(title, other)), (words, name), "{title} {other}"); }
    }
}
