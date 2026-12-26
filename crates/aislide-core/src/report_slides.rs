//! Which slide of a changed report each one is that the report had before. Sections have no IDs, so a slide is known by its title, where no other one has it, and
//! by what it says: by the words, numbers and pictures that only this slide of its report has. One that has little of its own is looked for between the slides
//! that stood beside it. Where nothing tells that two slides are about the same, neither is taken for the other.
use crate::{model::{element_list, Element, Slide}, report::{Layout, Metric, ReportChart, ReportImage, Section}, report_cards, report_pictures, report_sources::{content, in_common, paired, row_name, tables, texts, values, without, RowNames}};
use serde_json::{json, Value};
use std::{borrow::Cow, cell::LazyCell, cmp::Reverse, collections::{BTreeMap, BTreeSet}, iter::successors};

/// Names of periods, numbers in words, and what is counted. The next report about the same has others.
const PERIODS: &[&str] = &[
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december",
    "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
    "mon", "tue", "wed", "thu", "fri", "sat", "sun", "spring", "summer", "autumn", "winter", "year", "years", "month", "months", "week", "weeks", "quarter", "half",
    "next", "last", "previous", "current", "this", "ago", "today", "yesterday", "tomorrow", "day", "days", "hour", "hours", "minute", "minutes", "fy", "cy", "qtr", "ytd",
    "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "twenty", "hundred", "dozen", "thousand", "thousands", "million", "millions", "billion", "billions",
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth", "euro", "euros", "dollar", "dollars", "pound", "pounds", "percent", "people",
];

/// How many of these are names of months, weekdays and seasons.
const DAYS: usize = 42;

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

/// The lists of names along which a diagram shows something. Those of months, regions and roles are the same for many subjects.
const AXES: [&str; 9] = ["categories", "columns", "labels", "lanes", "periods", "quadrants", "roles", "x_axis", "y_axis"];

/// The names that anything can have which a chart or a table shows: a slide with the plan and the results of the sales is not the one with those of the costs.
const MEASURES: [&str; 78] = [
    "actual", "actuals", "amount", "amounts", "answer", "answers", "average", "budget", "change", "comment", "comments", "count", "date", "forecast", "goal", "goals", "item", "name", "note", "notes",
    "number", "owner", "percent", "plan", "planned", "rating", "remark", "remarks", "result", "results", "score", "series", "share", "state", "status", "target", "targets", "total", "totals", "trend",
    "type", "unit", "units", "value", "values", "計画", "実績", "目標", "予算", "見込", "見込み", "予測", "合計", "総計", "件数", "個数", "人数", "金額", "割合", "比率", "結果", "状況", "状態", "平均", "値", "数", "数値", "評価", "備考",
    "担当", "回答", "期限", "増減", "差異", "内容", "項目", "種類", "名称",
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

/// The words of a text that tell something.
fn told(text: &str) -> BTreeSet<String> { words(text).into_iter().filter_map(|word| if let Word::Telling(word) = word { Some(word) } else { None }).collect() }

/// What a text says beside numbers and periods.
fn named(text: &str) -> String {
    words(text).into_iter().filter_map(|word| match word { Word::Telling(text) | Word::Other(text) => Some(text), Word::Period(_) => None }).collect::<Vec<_>>().join(" ")
}

/// Whether two titles differ in more than a number or a date.
pub(crate) fn other_words(title: &str, other: &str) -> bool { title.trim() != other.trim() && named(title) != named(other) }

/// The names among some texts, sorted.
fn names<'a>(texts: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let mut found: Vec<String> = texts.into_iter().map(|text| named(text)).filter(|name| !name.is_empty()).collect();
    found.sort();
    found
}

/// A name without single letters, as "Option A" and "Q1" have them. A single character of Japanese is a word.
fn unlettered(name: &str) -> String { name.split(' ').filter(|word| word.chars().count() > 1 || word.chars().all(wide)).collect::<Vec<_>>().join(" ") }

/// Whether it is the name of a measure that charts and tables about anything have.
fn is_usual_measure(name: &str) -> bool { MEASURES.contains(&if name.chars().any(wide) { name.replace(' ', "") } else { name.to_owned() }.as_str()) }

/// The names of what a chart or a table shows, sorted, as far as they tell what that is.
fn measures(shows: &[String]) -> Vec<String> {
    let mut found: Vec<String> = shows.iter().map(|name| unlettered(name)).filter(|name| !name.is_empty() && !is_usual_measure(name)).collect();
    found.sort();
    found
}

/// A title without a unit or a note in brackets, unless there is nothing else.
fn without_brackets(title: &str) -> String {
    let behind = |part: &'_ str| part.split_once(')').map_or(String::new(), |(_, behind)| behind.to_owned());
    let left = title.split('(').enumerate().map(|(at, part)| if at == 0 { part.to_owned() } else { behind(part) }).collect::<Vec<_>>().join(" ");
    if left.trim().is_empty() { title.to_owned() } else { left }
}

/// The name in front of a title, as in "Coast: a good summer", 「駅前店 前年を上回る」 and 「駅前店は前年を上回る」.
fn lead(title: &str) -> String {
    let sign = |(at, character): &(usize, char)| matches!(*character, ':' | '|' | '—') || matches!(*character, '-' | '–' | '―') && title[..*at].ends_with(' ') && title[at + character.len_utf8()..].starts_with(' ');
    // Blanks beside numbers and Latin words, as in 「第 2 四半期」, end nothing.
    let japanese = |character: char| matches!(character, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}');
    let blank = |(at, character): &(usize, char)| *character == ' ' && title[..*at].ends_with(|before| japanese(before) || "々!?」』)".contains(before)) && title[at + 1..].starts_with(|behind| japanese(behind) || "「『(".contains(behind));
    let head = |at: Option<usize>| at.map(|at| title[..at].trim_end()).filter(|head| !head.is_empty());
    head(title.char_indices().find(sign).map(|(at, _)| at))
        .or_else(|| head(title.char_indices().find(blank).map(|(at, _)| at)).filter(|head| head.chars().any(wide)))
        .or_else(|| head(title.find('は')).filter(|head| head.chars().count() > 1 && !head.contains(['、', '。', 'が', 'を', 'に', 'で'])))
        .filter(|head| head.chars().count() < 41).map(named).unwrap_or_default()
}

/// The words in front of 「は」 or 「が」 in a title, or of the same in Korean: the title is about them, whatever it says of them.
fn topic(title: &str) -> BTreeSet<String> {
    let all: Vec<char> = title.chars().collect();
    let japanese = all.iter().position(|character| "、。はがをにで".contains(*character)).filter(|at| *at > 1 && "はが".contains(all[*at]));
    let korean = || {
        let clause = all.iter().take_while(|character| !",.".contains(**character)).count();
        (1..=clause).rev().find(|&at| matches!(all[at - 1], '가'..='힣') && matches!(all.get(at..at + 2), Some(['은' | '는' | '이' | '가', ' '])))
    };
    japanese.or_else(korean).map(|end| told(&all[..end].iter().collect::<String>())).unwrap_or_default()
}

/// Whose something is in a title, and what it is, as in 「小児科の病床は空いている」. A particle in front of the last 「の」 belongs to that: 「東京への便」 is not 「東京からの便」.
fn owner(title: &str) -> Option<(BTreeSet<String>, String)> {
    let (owner, owned) = title.split(['は', 'が', '、', '。']).next()?.rsplit_once('の').filter(|(owner, owned)| !owner.is_empty() && !owned.is_empty())?;
    let particle = ["まで", "へ", "で", "と", "ら"].into_iter().find(|particle| owner.ends_with(particle)).unwrap_or_default();
    Some((told(owner), format!("{particle} {}", named(owned))))
}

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

/// What tells a title from those with the same words: its numbers, periods and single letters, where a small number, a number in words and a letter stand as the number that
/// they count, and whether that is the name of a place. "Q1" is a period.
fn marks(title: &str) -> (Vec<String>, bool) {
    let (all, mut found, mut housed) = (words(title), Vec::<String>::new(), false);
    for (at, word) in all.iter().enumerate() {
        let is_house = |at: Option<usize>| at.and_then(|at| all.get(at)).is_some_and(|word| matches!(word, Word::Telling(word) if HOUSES.contains(&word.as_str())));
        let is_letter = |word: &Word| matches!(word, Word::Telling(text) | Word::Other(text) if text.len() == 1);
        match word {
            Word::Period(text) => {
                let (figure, unit) = figure(text);
                // "2 日目" and "第二章" count as well.
                let value = figure.parse().ok().filter(|_| figure.len() < 3).or_else(|| NUMERALS.chars().take(10).position(|numeral| figure.chars().eq([numeral])).map(|at| at + 1));
                let number = ordinal(text).or(value.filter(|_| matches!(unit, "" | "章") || unit.ends_with('目') && unit != "丁目")).map(|number| number.to_string());
                housed |= number.is_some() && (is_house(at.checked_sub(1)) || is_ordinal(text) && is_house(Some(at + 1)));
                match number {
                    Some(number) if at > 0 && is_letter(&all[at - 1]) => { found.pop(); found.push(format!("{:?}{number}", all[at - 1])); }
                    number => found.push(number.unwrap_or_else(|| text.clone())),
                }
            }
            Word::Telling(text) | Word::Other(text) if is_letter(word) => { housed |= is_house(at.checked_sub(1)); found.push((text.as_bytes()[0].wrapping_sub(b'a') as usize + 1).to_string()); }
            _ => {}
        }
    }
    (found, housed)
}

/// A title with "#" for each number that tells which one of several it is, and for each single letter: "Step 1" and "Step 2" are of one row, and may count
/// something else as soon as there is one more. The name of a year or of a month stays what it is.
fn row(title: &str) -> String {
    let counts = |text: &str| {
        let (figure, unit) = figure(text);
        ORDER.contains(&text) || matches!(figure.chars().count(), 1..=2) && !["年", "年度", "月", "月度", "日", "期"].contains(&unit)
    };
    words(title).into_iter().map(|word| match word {
        Word::Period(text) if counts(&text) => "#".to_owned(),
        Word::Telling(text) | Word::Other(text) if text.chars().count() == 1 && !text.contains(wide) => "#".to_owned(),
        Word::Period(text) | Word::Telling(text) | Word::Other(text) => text,
    }).collect::<Vec<_>>().join(" ")
}

/// What titles have in common that differ only in a number, a month, a day or a letter: their words, or else what they count, as "Week 24" and "Week 25" do.
fn family(title: &str, series: &str) -> String {
    if !series.is_empty() { return series.to_owned(); }
    words(title).into_iter().map(|word| match word {
        Word::Period(text) if ordinal(&text).is_some() || PERIODS[..DAYS].contains(&text.as_str()) => "#".to_owned(),
        Word::Period(text) if !figure(&text).0.is_empty() => format!("#{}", figure(&text).1),
        Word::Period(text) | Word::Telling(text) | Word::Other(text) => text,
    }).collect::<Vec<_>>().join(" ")
}

/// The numbers in a value by their digits, for "1,280", "1.280" and "1 280" are the same. Dates and times are none, and neither are those of one digit, which
/// count something on any slide.
fn numbers(value: &Value) -> Vec<String> {
    let joins = |character: char| matches!(character, '.' | ',' | '\'' | '’' | '/' | '-' | ':' | '年' | '月' | '\u{a0}' | '\u{202f}' | '\u{2009}');
    let year = |digits: &str| digits.len() == 4 && ("1900".."2100").contains(&digits);
    let mut found: Vec<String> = match value {
        Value::Number(number) => vec![number.to_string().trim_end_matches(".0").replace(['.', '-'], "")],
        Value::String(text) => text.chars().map(usual).collect::<String>().split(|character: char| !character.is_ascii_digit() && !joins(character)).filter_map(|number| {
            let parts: Vec<&str> = number.split(joins).filter(|part| !part.is_empty()).collect();
            let dated = number.contains(':') || parts.iter().any(|part| year(part)) && parts.iter().all(|part| part.len() < 3 || year(part));
            (!dated).then(|| parts.concat())
        }).collect(),
        _ => Vec::new(),
    };
    found.retain(|number| number.len() > 1);
    found
}

/// The single values that a value holds.
fn leaves(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(values) => values.iter().flat_map(leaves).collect(),
        Value::Object(fields) => fields.values().flat_map(leaves).collect(),
        value => vec![value],
    }
}

/// What the entries in a value say beside their names. One that has nothing beside it says its name.
fn beside<'a>(value: &'a Value, found: &mut Vec<&'a Value>) {
    match value {
        Value::Array(values) => values.iter().for_each(|value| beside(value, found)),
        Value::Object(fields) => {
            let name = ["label", "title", "name", "heading"].into_iter().find(|name| fields.get(*name).is_some_and(|name| name.as_str().is_some_and(|name| !name.is_empty())));
            let others: Vec<&Value> = fields.iter().filter(|(field, _)| Some(field.as_str()) != name && *field != "date").map(|(_, value)| value).collect();
            found.extend(name.filter(|_| others.iter().all(|value| texts(value).is_empty())).map(|name| &fields[name]));
            others.into_iter().for_each(|value| beside(value, found));
        }
        value => found.push(value),
    }
}

/// The blocks of the letters that only Japanese has, and of the characters that it has in common with Chinese.
const KANA: u32 = 0x30;
const HAN: u32 = 0x4e;

/// Characters that are frequent in Chinese texts, simplified and traditional ones, and that no Japanese one has.
const CHINESE: &str = "这说吗们时间问业产务动开关发现报级员进还经过图单变总实预让给为对计类标费资选项质设备额销购车长门风险应达运团队营认证请语该观户录电规较库货换們說嗎產從點圖變沒裝營錄稅您你每步查份值";

/// The letters that some texts are written in, as the number of a block of them, and 0 for Latin ones. The names of products are Latin in any language, so a
/// third of the texts is enough for others. Japanese is told from Chinese by its kana. Many of its short texts have none, so a report without any is Chinese
/// only if it has characters that Japanese does not write.
fn script<'a>(texts: impl Iterator<Item = &'a String>) -> u32 {
    let block = |character: char| match character as u32 {
        0x3041..=0x30ff | 0xff66..=0xff9d => KANA,
        0x3400..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x323af => HAN,
        0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af => 0xac,
        code @ 0x370..=0x10ff => code >> 8,
        _ => 0,
    };
    let (mut all, mut found, mut chinese) = (0, BTreeMap::new(), false);
    for text in texts {
        let blocks: BTreeSet<u32> = text.chars().filter(|character| character.is_alphabetic()).map(block).collect();
        let Some(last) = blocks.last() else { continue };
        let own = if blocks.contains(&KANA) { KANA } else { *last };
        chinese = chinese || own == HAN && text.contains(|character: char| CHINESE.contains(character));
        all += 1;
        *found.entry(own).or_insert(0) += 1;
    }
    let [kana, han] = [KANA, HAN].map(|block| found.get(&block).copied().unwrap_or(0));
    if !chinese || 4 * kana >= han { found.remove(&HAN); found.insert(KANA, kana + han); }
    found.into_iter().filter(|(block, count)| *block > 0 && *count > 0 && 3 * count >= all).max_by_key(|(_, count)| *count).map_or(0, |(block, _)| block)
}

/// Something that tells about a slide: a word, a number or the name of a period, or a picture by its name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Thing { Word(String), Number(String), Picture(String) }

impl Thing {
    /// How much it tells. A character of Japanese is half of a word, and a slide with other numbers can be about the same.
    fn weight(&self) -> u32 { match self { Self::Word(word) if word.chars().count() > 1 => 2, Self::Word(_) | Self::Number(_) => 1, Self::Picture(_) => 8 } }
    fn is_word(&self) -> bool { matches!(self, Self::Word(_)) }
    /// Whether it is a number in digits, which a translated report has as well.
    fn is_figure(&self) -> bool { matches!(self, Self::Number(number) if number.starts_with(|character: char| character.is_ascii_digit())) }
    /// Whether it is such a number and not a round one, such as 20 or 500.
    fn is_exact(&self) -> bool { self.is_figure() && matches!(self, Self::Number(number) if number.trim_end_matches('0').len() > 1) }
    fn is_in(&self, words: &BTreeSet<String>) -> bool { matches!(self, Self::Word(word) if words.contains(word)) }
}

fn weigh<'a>(things: impl IntoIterator<Item = &'a Thing>) -> u32 { things.into_iter().map(Thing::weight).sum() }

/// What tells about a slide in one of its texts.
fn telling(value: &Value) -> BTreeSet<Thing> {
    let text = value.as_str().unwrap_or_default();
    let (mut telling, mut periods) = (Vec::new(), Vec::new());
    for word in words(text) { match word { Word::Telling(word) => telling.push(word), Word::Period(name) => periods.push(name), Word::Other(_) => {} } }
    // A text without a word that tells something says it as a whole, as "Log in" does.
    if telling.is_empty() && periods.is_empty() { telling.extend(Some(named(text)).filter(|name| !name.is_empty())); }
    periods.retain(|name| !telling.is_empty() && !name.trim_start_matches('第').starts_with(|character: char| character.is_ascii_digit()));
    telling.into_iter().map(Thing::Word).chain(numbers(value).into_iter().chain(periods).map(Thing::Number)).collect()
}

/// A section whose table has no words in front of the names of its rows, and the columns with these names there. The region of each city is there again and again,
/// and the regions are the same for many subjects.
fn ungrouped<'a>(section: &'a Section, names: &[usize]) -> (Cow<'a, Section>, Vec<usize>) {
    let has_words = |column: &usize| section.rows.iter().skip(1).filter_map(|row| row.get(*column)).any(|cell| cell.chars().any(char::is_alphabetic));
    let groups: Vec<usize> = (0..names.iter().copied().min().unwrap_or(0)).filter(has_words).collect();
    if groups.is_empty() { return (Cow::Borrowed(section), names.to_vec()); }
    let rest = |row: &Vec<String>| row.iter().enumerate().filter(|(column, _)| !groups.contains(column)).map(|(_, cell)| cell.clone()).collect();
    (Cow::Owned(Section { rows: section.rows.iter().map(rest).collect(), ..section.clone() }), names.iter().map(|column| column - groups.len()).collect())
}

/// What a slide is known by.
struct Known<'a> {
    section: &'a Section,
    title: String,
    /// The title without numbers and periods, and without single letters as well: "Option A" and "Step 1" are not the only ones of their name. The row has "#"
    /// for what counts them.
    name: String,
    series: String,
    row: String,
    lead: String,
    numbered: Vec<String>,
    /// The words that it has in common with titles of the same row, with `marks`.
    family: String,
    marks: Vec<String>,
    housed: bool,
    /// The words of the title without what stands in brackets, with "#" for each period, and whether each tells something.
    order: Vec<(String, bool)>,
    /// All words of the title that tell something, those of its topic, and whose something is in it, and what.
    about: BTreeSet<String>,
    topic: BTreeSet<String>,
    owner: Option<(BTreeSet<String>, String)>,
    /// The slide with all of its settings, what it says beside its title, and its texts without numbers and periods.
    whole: String,
    said: String,
    alike: Vec<String>,
    /// Its small words, by which a language is known, and how long each of its texts is.
    little: Vec<String>,
    sizes: Vec<usize>,
    /// The names along which a chart or a table shows something, the names of what it shows and of its metrics or items, those of them that tell what that is, and
    /// the words of the others.
    axis: Option<Vec<String>>,
    shows: Vec<String>,
    labels: Vec<String>,
    measures: Vec<String>,
    usual_words: BTreeSet<Thing>,
    /// Each value of a chart, a table or a metric with the names beside it, and the numbers among them.
    facts: Vec<String>,
    figures: Vec<String>,
    /// What tells about the slide, with how much, what each of its texts has of that, and what its entries have beside their names.
    things: BTreeMap<Thing, u32>,
    lines: Vec<BTreeSet<Thing>>,
    own: BTreeSet<Thing>,
}

impl<'a> Known<'a> {
    fn of(section: &'a Section, rows: &RowNames<'_>) -> Self {
        let sorted = |mut texts: Vec<String>| { texts.sort(); texts };
        let title = section.title.chars().map(usual).collect::<String>().trim().to_owned();
        let mut content = content(section);
        let said = content.to_string();
        let mut things = BTreeMap::new();
        without(&mut content, &mut |name, value| name == "base64" && { things.extend(texts(value).into_iter().map(Thing::Picture).map(|picture| (picture.clone(), picture.weight()))); true });
        let all = texts(&content);
        let alike = sorted(all.iter().map(|text| named(text)).collect());
        let little = all.iter().chain([&title]).flat_map(|text| words(text)).filter_map(|word| match word { Word::Other(word) if word.chars().count() > 1 => Some(word), _ => None }).collect();
        let (table, columns) = ungrouped(section, rows.columns(&section.rows));
        let (axis, shows) = match (&section.chart, table.rows.split_first()) {
            (Some(chart), _) => (Some(names(&chart.categories)), names(chart.series.iter().map(|series| &series.name))),
            (None, Some((header, rows))) if !rows.is_empty() => (Some(names(&rows.iter().map(|row| row_name(row, &columns)).collect::<Vec<_>>())), names(header.iter().enumerate().filter(|(at, _)| !columns.contains(at)).map(|(_, name)| name))),
            _ => (None, Vec::new()),
        };
        let labels = if section.metrics.is_empty() { names(section.items.iter().map(|item| &item.label)) } else { names(section.metrics.iter().map(|metric| &metric.label)) };
        let measures = measures(if axis.is_some() { &shows } else if !section.metrics.is_empty() || section.layout == Layout::Timeline { &labels } else { &[] });
        let (values, mut entries) = (values(&table, &columns), Vec::new());
        for field in ["body", "items", "part", "graph"] { beside(&content[field], &mut entries); }
        let own = values.iter().flat_map(|[.., value]| telling(&json!(value))).chain(entries.into_iter().flat_map(telling)).chain(things.keys().cloned()).collect();
        let left = |at: usize, row: &[String], column: usize| at == 0 || row.len() <= columns.len() || !columns.contains(&column);
        content["rows"] = json!(table.rows.iter().enumerate().map(|(at, row)| row.iter().enumerate().filter(|(column, _)| left(at, row, *column)).map(|(_, cell)| cell).collect::<Vec<_>>()).collect::<Vec<_>>());
        let listed = |value: &Value| value.as_array().is_none_or(|values| values.iter().all(Value::is_string));
        without(&mut content, &mut |name, value| matches!(name, "date" | "period") || AXES.contains(&name) && listed(value));
        let lines: Vec<BTreeSet<Thing>> = leaves(&content).into_iter().map(telling).collect();
        without(&mut content, &mut |name, _| name == "notes");
        let sizes = leaves(&content).into_iter().filter_map(Value::as_str).filter(|text| !text.is_empty()).chain([title.as_str()]).map(|text| text.chars().count()).collect();
        things.extend(lines.iter().flatten().cloned().chain(numbers(&json!(title)).into_iter().map(Thing::Number)).map(|thing| { let weight = thing.weight(); (thing, weight) }));
        let (about, bare) = (told(&title), without_brackets(&title));
        let order = words(&bare).into_iter().map(|word| match word { Word::Telling(word) => (word, true), Word::Other(word) => (word, false), Word::Period(_) => ("#".to_owned(), false) }).collect();
        // The value of a metric is one, and its explanation is none.
        let figures = values.iter().filter(|[_, name, _]| axis.is_some() || name == "value").flat_map(|[.., value]| numbers(&json!(value))).collect();
        let heads: Vec<&String> = section.chart.as_ref().map_or_else(|| table.rows.first().into_iter().flatten().collect(), |chart| chart.series.iter().map(|series| &series.name).collect());
        let usual_words = heads.into_iter().filter(|head| is_usual_measure(&unlettered(&named(head)))).flat_map(|head| telling(&json!(head))).collect();
        things.extend(about.iter().cloned().map(Thing::Word).map(|word| { let weight = 2 * word.weight(); (word, weight) }));
        let (name, (marks, housed)) = (named(&title), marks(&title));
        Self {
            section, family: family(&title, &unlettered(&name)), series: unlettered(&name), name, marks, housed, row: row(&title), lead: lead(&title), numbered: numbered(&title), topic: topic(bare.trim()), owner: owner(bare.trim()), title, order, about, whole: json!(section).to_string(), said, alike, little, sizes,
            axis, shows, labels, measures, usual_words, facts: sorted(values.iter().map(|value| value.join("\n")).collect()), figures: sorted(figures), things, lines, own,
        }
    }

    /// Whether the titles name the same of two others, as 「外科の病床」 and 「小児科の病床」 do.
    fn has_another_owner(&self, other: &Known<'_>) -> bool {
        self.owner.as_ref().zip(other.owner.as_ref()).is_some_and(|((own, thing), (others, next))| thing == next && !own.is_subset(&other.about) && !others.is_subset(&self.about))
    }

    /// Whether the titles are made alike, as those of the slides about two towns: at least half of the words are the same in the same order, and at one place between
    /// them each has another one. They do not say then that both are about the same, unless they have the same topic.
    fn is_made_like(&self, other: &Known<'_>) -> bool {
        if self.has_another_owner(other) { return true; }
        if self.about.is_subset(&other.about) || other.about.is_subset(&self.about) || !self.topic.is_empty() && self.topic == other.topic { return false; }
        let (own, others) = (&self.order, &other.order);
        let [left, right] = [own, others].map(|words| (0..words.len()).collect::<Vec<_>>());
        let kept = aligned(&left, &right, |i, j| own[i].0 == others[j].0);
        let is_new = |words: &[(String, bool)], about: &BTreeSet<String>| words.iter().any(|(word, tells)| *tells && !about.contains(word));
        let (count, mut i, mut j) = (kept.len(), 0, 0);
        2 * count >= own.len().max(others.len()) && kept.into_iter().chain([(own.len(), others.len())]).any(|(next, following)| {
            let exchanged = is_new(&own[i..next], &other.about) && is_new(&others[j..following], &self.about);
            (i, j) = (next + 1, following + 1);
            exchanged
        })
    }

    /// Whether the numbers that are names in the titles are others, as those of two halls. That of the page before a chapter is only its place.
    fn is_another(&self, other: &Known<'_>) -> bool {
        let chapters = [self, other].iter().all(|slide| slide.section.layout == Layout::Section);
        self.title != other.title && !chapters && !self.numbered.is_empty() && !other.numbered.is_empty() && self.numbered != other.numbered
    }

    /// Whether more than half of what each of them says of its own is on both: beside its title, beside the names of its entries, and behind the name with a number in its title. Whatever
    /// a slide says of one hall, its words for a hall and for what each of them has are on that of another one as well. Where all entries of a table are others, such as the people of
    /// another team, so are the tasks that every team has.
    fn says_the_same(&self, other: &Known<'_>) -> bool {
        if self.said == other.said && !self.alike.is_empty() { return true; }
        if self.axis.as_ref().zip(other.axis.as_ref()).is_some_and(|(own, others)| own.len().min(others.len()) > 1 && in_common(own, others).is_empty()) { return false; }
        let own = |slide: &Known<'_>| {
            let place: BTreeSet<String> = slide.title.split(|character| SIGNS.contains(character)).filter(|part| !numbered(part).is_empty()).flat_map(told).collect();
            slide.things.keys().filter(|thing| slide.own.contains(thing) || thing.is_in(&slide.about) && !thing.is_in(&place)).cloned().collect::<BTreeSet<_>>()
        };
        let (one, other) = (own(self), own(other));
        2 * weigh(one.intersection(&other)) > weigh(&one).max(weigh(&other))
    }

    /// Whether the slides have nothing in common but words of their titles, and other labels.
    fn has_other_labels(&self, other: &Known<'_>) -> bool {
        self.labels.len() > 1 && other.labels.len() > 1 && in_common(&measures(&self.labels), &measures(&other.labels)).is_empty()
            && self.things.keys().all(|thing| !other.things.contains_key(thing) || thing.is_in(&self.about) && thing.is_in(&other.about))
    }

    /// The different values among those of a chart, a table or the metrics.
    fn values<'f>(facts: impl IntoIterator<Item = &'f str>) -> BTreeSet<&'f str> { facts.into_iter().filter_map(|fact| fact.rsplit('\n').next()).collect() }

    /// Whether the numbers of its values are enough to know it by: four different ones that are not round.
    fn has_telling_figures(&self) -> bool { self.figures.iter().filter(|number| number.trim_end_matches('0').len() > 1).collect::<BTreeSet<_>>().len() > 3 }

    /// Whether the texts have about the same share of all that the slide says, as those of a translation have.
    fn is_shaped_like(&self, other: &Known<'_>) -> bool {
        let [own, others] = [self, other].map(|slide| slide.sizes.iter().sum::<usize>());
        self.sizes.len() == other.sizes.len() && 5 * self.sizes.iter().zip(&other.sizes).map(|(one, other)| (one * others).abs_diff(other * own)).sum::<usize>() < 2 * own * others
    }

    /// Whether both show something along the same names, if they show it along any.
    fn is_along(&self, other: &Known<'_>) -> bool {
        self.axis.as_ref().zip(other.axis.as_ref()).is_none_or(|(own, others)| {
            let common = in_common(own, others).len();
            own == others || 2 * common > own.len().max(others.len()) || common > 1 && 2 * common > own.len().min(others.len())
        })
    }

    /// How much of the values both have beside the same names, where that is more than half of them, and more than "yes" and "no". If one has more rows or columns
    /// than the other, half of the values of the shorter one are enough, and more than half of those whose names both have.
    fn repeats(&self, other: &Known<'_>) -> Option<Reverse<u32>> {
        let (common, count, others) = (in_common(&self.facts, &other.facts), self.facts.len(), other.facts.len());
        let names = |slide: &Known<'_>| slide.facts.iter().filter_map(|fact| fact.rsplit_once('\n')).map(|(names, _)| names.to_owned()).collect::<Vec<_>>();
        let enough = 2 * common.len() > count.max(others) || 2 * common.len() >= count.min(others) && 2 * common.len() > in_common(&names(self), &names(other)).len();
        (enough && Self::values(common.iter().map(|fact| fact.as_str())).len() > 2).then(|| Reverse((2000 * common.len() / count.max(others)) as u32))
    }

    /// How much of the values and sentences of two slides is alike whose titles are made alike. With other numbers, or where the words that the titles do not have
    /// in common were exchanged in the texts as well, these are about something else.
    fn is_written_like(&self, other: &Known<'_>) -> Option<Reverse<u32>> {
        let [numbers, others] = [self, other].map(|slide| slide.own.iter().filter(|thing| !thing.is_word()));
        let gone = |from: &Known<'_>, to: &Known<'_>| from.own.iter().any(|thing| thing.is_in(&from.about) && !thing.is_in(&to.about) && !to.own.contains(thing));
        if numbers.ne(others) || gone(self, other) && gone(other, self) { return None; }
        let [own, others] = [self, other].map(|slide| slide.own.iter().filter(|thing| thing.is_word() && slide.things.contains_key(thing)).collect::<BTreeSet<_>>());
        let (alike, either) = (weigh(own.intersection(&others).copied()), weigh(own.iter().copied()) + weigh(others.iter().copied()));
        (alike > 3 && 8 * alike >= 3 * either).then(|| Reverse(4000 * alike / either))
    }

    /// The kind of the slide, which is the same in another language: its layout, and how much there is of each content.
    fn form(&self) -> Value {
        let Section { layout, body, metrics, rows, chart, items, part, graph, image, .. } = self.section;
        json!([layout, body.len(), metrics.len(), rows.len(), rows.first().map(Vec::len), items.len(), chart.as_ref().map(|chart| [chart.categories.len(), chart.series.len()]), image.is_some(),
            part.as_ref().map(|part| &part.preset), graph.as_ref().map(|graph| graph.nodes.len())])
    }
}

/// How much two slides have in common of what tells about them.
#[derive(Default)]
struct Likeness {
    /// How much is on both, and how much each of them has, added up: twice as much as `common` for two slides that say the same.
    common: u32,
    all: u32,
    /// How many texts of each of them have a part in it, and whether the titles have one. A single sentence, such as "Ask your manager", can stand on slides about
    /// anything.
    lines: usize,
    titles: bool,
    /// Whether one of them says nearly all that the other says beside its title, as after somebody has shortened it.
    inside: bool,
}

impl Likeness {
    fn of(one: &Known<'_>, other: &Known<'_>, shared: Vec<&Thing>, translated: bool) -> Self {
        let (made_alike, titles) = (one.is_made_like(other), |thing: &Thing| thing.is_in(&one.about) && thing.is_in(&other.about));
        // In titles that are made alike the common words tell nothing, and neither do the names of the entries, which are the same for all of these slides.
        // Of the words of a translated report only the names count that stay as they are.
        let stays = |thing: &Thing| one.things.contains_key(thing) && other.things.contains_key(thing);
        let tells = |slide: &Known<'_>, thing: &Thing| !(translated && thing.is_word() && !stays(thing)) && !(made_alike && (titles(thing) || !slide.own.contains(thing) && !thing.is_in(&slide.about)));
        let shared: BTreeSet<&Thing> = shared.into_iter().filter(|thing| tells(one, thing) && tells(other, thing)).collect();
        let lines = |slide: &Known<'_>| slide.lines.iter().filter(|line| line.iter().any(|thing| shared.contains(thing))).count();
        let [own, others] = [one, other].map(|slide| slide.lines.iter().flatten().filter(|thing| thing.is_word() && slide.things.contains_key(thing) && !slide.usual_words.contains(thing)).collect::<BTreeSet<_>>());
        let within = weigh(own.intersection(&others).copied());
        Self {
            common: shared.iter().map(|thing| one.things[*thing].min(other.things[*thing])).sum(),
            all: [one, other].into_iter().flat_map(|slide| slide.things.iter().filter(move |(thing, _)| tells(slide, thing))).map(|(_, weight)| weight).sum(),
            lines: lines(one).min(lines(other)),
            titles: shared.iter().any(|thing| titles(thing)),
            inside: !made_alike && !translated && within > 3 && 5 * within >= 4 * weigh(own).min(weigh(others)),
        }
    }

    /// The pairs with the greatest share come first, which is 1000 at most.
    fn rate(&self) -> Reverse<u32> { Reverse((2000 * self.common).checked_div(self.all).unwrap_or(0)) }
}

/// How many slides of each deck have each of some keys. Those that are known by their place are left out.
fn counted<'a, K: Ord, I: IntoIterator<Item = K>>(decks: &'a [Vec<Known<'a>>; 2], roles: &[Vec<bool>; 2], keys: impl Fn(&'a Known<'a>) -> I) -> BTreeMap<K, [usize; 2]> {
    let mut found = BTreeMap::new();
    for side in [0, 1] {
        for key in decks[side].iter().zip(&roles[side]).filter(|(_, role)| !**role).flat_map(|(slide, _)| keys(slide)) { found.entry(key).or_insert([0, 0])[side] += 1; }
    }
    found
}

/// The words of titles whose numbers, periods or letters are names, and whether one of these titles is in both reports. They are none where they only count: from the first one on without a
/// gap in both reports, as "Step 1" and "Step 2" do. Then the second one can be another one by now.
fn series_of_names<'a>(decks: &'a [Vec<Known<'a>>; 2], roles: &[Vec<bool>; 2]) -> BTreeMap<&'a str, bool> {
    let mut series: BTreeMap<&str, [Vec<&Known<'_>>; 2]> = BTreeMap::new();
    for side in [0, 1] {
        for (slide, _) in decks[side].iter().zip(&roles[side]).filter(|(_, role)| !**role) { series.entry(&slide.family).or_default()[side].push(slide); }
    }
    series.into_iter().filter_map(|(name, slides)| {
        let most = slides.iter().flatten().map(|slide| slide.marks.len()).max()?;
        // The first one of several can be without a number.
        let values = |side: usize, at: usize| slides[side].iter().map(|slide| slide.marks.get(at).map_or("1", String::as_str)).collect::<BTreeSet<_>>();
        let counts = |values: BTreeSet<&str>| (1..=values.len()).all(|number| values.contains(number.to_string().as_str()));
        let several: Vec<usize> = (0..most).filter(|at| values(0, *at).union(&values(1, *at)).count() > 1).collect();
        let housed = slides.iter().flatten().any(|slide| slide.housed);
        if several.is_empty() || !housed && several.into_iter().all(|at| counts(values(0, at)) && counts(values(1, at))) { return None; }
        Some((name, slides[0].iter().any(|slide| !slide.marks.is_empty() && slides[1].iter().any(|other| slide.title == other.title))))
    }).collect()
}

/// Adds the best of some more pairs to those that are known.
fn settle(found: &mut [Option<usize>], mut pairs: Vec<((u8, Reverse<u32>), usize, usize)>) {
    let reached: BTreeSet<usize> = found.iter().flatten().copied().collect();
    pairs.retain(|(_, left, right)| found[*left].is_none() && !reached.contains(right));
    let more = paired(found.len(), pairs);
    for (slot, right) in found.iter_mut().zip(more) { *slot = slot.or(right); }
}

/// The longest row of slides that are still in their order.
fn in_order(found: &[Option<usize>]) -> Vec<[usize; 2]> {
    let pairs: Vec<[usize; 2]> = found.iter().enumerate().filter_map(|(left, right)| Some([left, (*right)?])).collect();
    // How long the row is that ends with a pair, and which pair stands before it there.
    let mut rows: Vec<(usize, Option<usize>)> = Vec::new();
    for (at, pair) in pairs.iter().enumerate() {
        let before = (0..at).filter(|before| pairs[*before][1] < pair[1]).max_by_key(|before| (rows[*before].0, Reverse(*before)));
        rows.push((before.map_or(0, |before| rows[before].0) + 1, before));
    }
    let last = (0..rows.len()).max_by_key(|at| (rows[*at].0, Reverse(*at)));
    let mut row: Vec<[usize; 2]> = successors(last, |at| rows[*at].1).map(|at| pairs[at]).collect();
    row.reverse();
    row
}

/// As many pairs as two lists have in the order of both.
fn aligned(left: &[usize], right: &[usize], fits: impl Fn(usize, usize) -> bool) -> BTreeSet<(usize, usize)> {
    let mut most = vec![vec![0; right.len() + 1]; left.len() + 1];
    for (i, one) in left.iter().enumerate().rev() {
        for (j, other) in right.iter().enumerate().rev() { most[i][j] = most[i + 1][j].max(most[i][j + 1]).max(if fits(*one, *other) { most[i + 1][j + 1] + 1 } else { 0 }); }
    }
    let (mut i, mut j, mut found) = (0, 0, BTreeSet::new());
    while i < left.len() && j < right.len() {
        if most[i][j] == most[i + 1][j + 1] + 1 && fits(left[i], right[j]) { found.insert((left[i], right[j])); i += 1; j += 1; } else if most[i + 1][j] >= most[i][j + 1] { i += 1; } else { j += 1; }
    }
    found
}

/// The pairs that every best order of two lists has, where `worth` tells how much speaks for two of them. Where several orders are as good, as after one of three
/// slides alike was removed, nothing tells which of their pairs are right.
fn certain(left: &[usize], right: &[usize], worth: impl Fn(usize, usize) -> u32) -> BTreeSet<(usize, usize)> {
    let worth: Vec<Vec<u32>> = left.iter().map(|one| right.iter().map(|other| worth(*one, *other)).collect()).collect();
    let with = |worth: u32, others: u32| if worth > 0 { others + worth } else { 0 };
    // How much the best orders of all that stands before a pair, and of all from it on, are worth.
    let mut before = vec![vec![0; right.len() + 1]; left.len() + 1];
    let mut from = before.clone();
    for i in 0..left.len() { for j in 0..right.len() { before[i + 1][j + 1] = before[i][j + 1].max(before[i + 1][j]).max(with(worth[i][j], before[i][j])); } }
    for i in (0..left.len()).rev() { for j in (0..right.len()).rev() { from[i][j] = from[i + 1][j].max(from[i][j + 1]).max(with(worth[i][j], from[i + 1][j + 1])); } }
    // Where each one of the left list stands in some best order. A pair is in all of them if none of the others is in its way.
    let is_best = |i: usize, j: usize| worth[i][j] > 0 && before[i][j] + worth[i][j] + from[i + 1][j + 1] == from[0][0];
    let places: Vec<Vec<usize>> = (0..left.len()).map(|i| (0..right.len()).filter(|j| is_best(i, *j)).collect()).collect();
    places.iter().enumerate().filter_map(|(i, own)| {
        let [place] = own[..] else { return None };
        let free = |(at, others): (usize, &Vec<usize>)| at == i || others.iter().all(|other| if at < i { *other < place } else { *other > place });
        places.iter().enumerate().all(free).then(|| (left[i], right[place]))
    }).collect()
}

/// The slides of both decks that no other one is taken for yet.
fn open(found: &[Option<usize>], roles: &[Vec<bool>; 2]) -> [Vec<usize>; 2] {
    let reached: BTreeSet<usize> = found.iter().flatten().copied().collect();
    [0, 1].map(|side| (0..roles[side].len()).filter(|at| !roles[side][*at] && if side == 0 { found[*at].is_none() } else { !reached.contains(at) }).collect())
}

/// The slides of a table that goes over several of them, before and after a change, that have a row in common. The number in the title of such a slide is only its
/// place: the table can have more slides by now, or fewer. The tables of two halls look like one of these, but no row of one is in the other. Another year can have
/// taken the place of one in the header. Of several tables with one title those belong together that have the most columns in common: one that has something else
/// beside the same names is another table. The answer has how many rows two slides have in common, and the table that each slide is from, by its first slide of the new
/// report, if only one table there can be the same.
fn pages(old: &[Section], new: &[Section], names: &RowNames<'_>) -> (BTreeMap<(usize, usize), usize>, [Vec<Option<usize>>; 2]) {
    let firsts = [old, new].map(|sections| tables(sections, names));
    // How many slides each table has, its title without the number, its header, and on which one of its slides each name of a row is. One on several of them, as
    // that of a sum, does not tell which one it is.
    let [was, now] = [(old, &firsts[0]), (new, &firsts[1])].map(|(sections, firsts)| {
        let header = |section: &Section| { let mut header = section.rows.first().cloned().unwrap_or_default(); header.sort(); header };
        let mut found: BTreeMap<usize, (usize, String, Vec<String>, BTreeMap<String, Option<usize>>)> = BTreeMap::new();
        for (at, first) in firsts.iter().copied().enumerate().filter(|(at, _)| sections[*at].layout == Layout::Table) {
            let (count, .., rows) = found.entry(first).or_insert_with(|| (0, named(&sections[first].title), header(&sections[first]), BTreeMap::new()));
            let columns = names.columns(&sections[at].rows);
            *count += 1;
            for row in sections[at].rows.iter().skip(1) { rows.entry(row_name(row, columns)).and_modify(|page| *page = page.filter(|page| *page == at)).or_insert(Some(at)); }
        }
        found.into_iter().collect::<Vec<_>>()
    });
    let shared: Vec<Vec<Option<usize>>> = was.iter().map(|(_, (_, title, header, _))| now.iter().map(|(_, (_, other, columns, _))| (title == other).then(|| in_common(header, columns).len())).collect()).collect();
    let (mut pages, mut mates) = (BTreeMap::new(), Vec::new());
    for (left, (first, (count, .., names))) in was.iter().enumerate() {
        for (right, (then, (others, .., known))) in now.iter().enumerate() {
            let most = || shared[left].iter().chain(shared.iter().map(|row| &row[right])).max();
            if count + others < 3 || shared[left][right].is_none() || Some(&shared[left][right]) != most() { continue; }
            let common: Vec<_> = names.iter().filter_map(|(name, page)| Some((*page, *known.get(name)?))).collect();
            if 2 * common.len() <= names.len().min(known.len()) { continue; }
            mates.push((*first, *then));
            for page in common.into_iter().filter_map(|(page, other)| page.zip(other)) { *pages.entry(page).or_default() += 1; }
        }
    }
    let is_table = |sections: &[Section], at: usize| sections[at].layout == Layout::Table;
    let whose = [
        firsts[0].iter().enumerate().map(|(at, first)| {
            let mut found = mates.iter().filter(|(own, _)| own == first && is_table(old, at)).map(|(_, then)| *then);
            found.next().filter(|then| found.next().is_none() && mates.iter().filter(|(_, other)| other == then).count() == 1)
        }).collect(),
        firsts[1].iter().enumerate().map(|(at, first)| Some(*first).filter(|_| is_table(new, at))).collect(),
    ];
    (pages, whose)
}

/// A title without its line ends and blanks, which a design sets as it has room.
fn bare(title: &str) -> String { title.chars().map(usual).filter(|character| !character.is_whitespace()).collect() }

/// The title that stands on a slide by now.
fn on_slide(slide: &Slide, index: usize) -> Option<String> {
    let designed = format!("s{}-title", index + 1);
    element_list(&slide.elements).into_iter().find_map(|element| match element { Element::Text { id, text, .. } if id == "title" || *id == designed => Some(bare(text)), _ => None })
}

/// Pictures below this width or height in pixels are icons.
const PHOTO: f64 = 100.0;

/// The share of what a section says that tells which slide shows it.
const HALF: f64 = 0.5;

/// What a slide says, as a section of a report.
fn shown(slide: &Slide, index: usize) -> Section {
    let (elements, title) = (element_list(&slide.elements), bare(&slide.title));
    let is_there = |name: &str| { let designed = format!("s{}-{name}", index + 1); elements.iter().any(|element| [name, &designed].contains(&element.bounds().0)) };
    let mut section = Section::new(slide.title.clone(), if index == 0 && ["subtitle", "meta", "label"].into_iter().any(is_there) { Layout::Cover } else { Layout::Statement });
    // A label belongs to a metric if its card has a value.
    let figure = |id| report_cards::figure(index, id);
    let valued: BTreeSet<report_cards::Place> = elements.iter().filter_map(|element| figure(element.bounds().0)).filter(|(_, what)| *what == "value").map(|(place, _)| place).collect();
    let mut metrics: BTreeMap<report_cards::Place, Metric> = BTreeMap::new();
    let mut photo: Option<(f64, &str, &str)> = None;
    for element in elements {
        match element {
            Element::Picture { width, height, base64, alt, .. } if width.min(*height) >= PHOTO && photo.is_none_or(|(area, ..)| area < width * height) => photo = Some((width * height, base64, alt)),
            Element::Text { id, text, .. } | Element::Shape { id, text, .. } if !report_cards::is_frame(index, id) && bare(text) != title => {
                let Some((place, what)) = figure(id).filter(|(place, _)| valued.contains(place)) else {
                    section.body.extend(text.lines().filter(|line| !line.trim().is_empty()).map(str::to_owned));
                    continue;
                };
                let metric = metrics.entry(place).or_insert_with(|| Metric { label: String::new(), value: String::new(), detail: String::new(), icon: None });
                match what { "label" => &mut metric.label, "value" => &mut metric.value, _ => &mut metric.detail }.clone_from(text);
            }
            Element::Table { rows, .. } if section.rows.is_empty() => { section.layout = Layout::Table; section.rows.clone_from(rows); }
            Element::Chart { kind, categories, series, .. } if section.chart.is_none() => {
                section.layout = Layout::Chart;
                section.chart = Some(ReportChart { kind: *kind, categories: categories.clone(), series: series.clone(), options: Default::default() });
            }
            _ => {}
        }
    }
    if !metrics.is_empty() && section.layout == Layout::Statement { section.layout = Layout::Metrics; }
    section.metrics = metrics.into_values().collect();
    section.image = photo.and_then(|(_, base64, alt)| Some(ReportImage { base64: report_pictures::name_of(base64)?, mime_type: String::new(), alt: alt.to_owned(), caption: String::new() }));
    if section.image.is_some() && section.layout == Layout::Statement { section.layout = Layout::Image; }
    // A chapter can have nothing but its title.
    if section.layout == Layout::Statement && slide.layout_id.as_deref() == Some("preset-section") { section.layout = Layout::Section; }
    section
}

/// What the elements beside the frame of a slide are called, without their numbers: this tells the layout that made them.
fn form(slide: &Slide, index: usize) -> (Option<&str>, BTreeSet<&str>) {
    let designed = format!("s{}-", index + 1);
    let ids = slide.elements.iter().map(|element| element.bounds().0).filter(|id| !report_cards::is_frame(index, id));
    (slide.layout_id.as_deref(), ids.map(|id| id.strip_prefix(&designed).unwrap_or(id).split(|character: char| character.is_ascii_digit()).next().unwrap_or_default()).collect())
}

/// What a section says: its values, each behind the name of its row, or else its texts, each with its runs of three characters, and the name of its picture.
struct Said { values: Vec<String>, texts: Vec<(String, Vec<[char; 3]>)>, whole: String, picture: Option<String> }

impl Said {
    fn of(section: &Section) -> Self {
        let mut content = content(section);
        without(&mut content, &mut |name, _| matches!(name, "alt" | "base64" | "notes"));
        let mut values: Vec<String> = values(section, &[0]).iter().map(|[row, _, value]| format!("{}\n{}", bare(row), bare(value))).collect();
        values.sort();
        let texts: Vec<String> = texts(&content).iter().map(|text| bare(text)).filter(|text| !text.is_empty()).collect();
        let runs = |text: &String| { let mut runs: Vec<[char; 3]> = text.chars().collect::<Vec<_>>().windows(3).map(|run| [run[0], run[1], run[2]]).collect(); runs.sort_unstable(); runs };
        Self { values, whole: texts.join("\n"), texts: texts.into_iter().map(|text| { let runs = runs(&text); (text, runs) }).collect(), picture: section.image.as_ref().map(|image| image.base64.clone()) }
    }

    fn is_empty(&self) -> bool { self.texts.is_empty() && self.picture.is_none() }

    /// How much of this another one says as well, whatever a design and some edits have made of it: of the values, or else of the texts by their length, and nothing without the
    /// picture. Charts about other things have the same names along their axis. A text in which somebody has corrected a word is still the same one.
    fn share(&self, other: &Said) -> f64 {
        if self.is_empty() { return f64::from(u8::from(other.is_empty())); }
        if self.picture.is_some() && self.picture != other.picture { return 0.0; }
        if !self.values.is_empty() { return in_common(&self.values, &other.values).len() as f64 / self.values.len() as f64; }
        let is_there = |text: &str, runs: &[[char; 3]]| other.whole.contains(text) || !runs.is_empty() && other.texts.iter().any(|(_, others)| 2 * in_common(runs, others).len() >= runs.len());
        let (mut found, mut all) = (0, 0);
        for (text, runs) in &self.texts {
            let length = text.chars().count();
            all += length;
            if is_there(text, runs) { found += length; }
        }
        if all > 0 { found as f64 / all as f64 } else { 1.0 }
    }
}

/// The slides that do not show their sections, each with the one that it was made from, as far as this can be told: with another section of the report, or else with what it
/// says. A transaction can change the report alone, also below a title that stays, and what people have set on a slide is about what it shows. `made` gives the slides as the
/// report makes them now, and is only asked where a section does not tell by itself that its slide shows it. `next` are the sections of the changed report.
pub(crate) fn astray<'m>(slides: &[Slide], sections: &[Section], next: &[Section], made: impl FnOnce() -> Option<&'m [Slide]>) -> BTreeMap<usize, Section> {
    let titles: Vec<String> = sections.iter().map(|section| bare(&section.title)).collect();
    let names: Vec<[Option<String>; 2]> = slides.iter().enumerate().map(|(index, slide)| [Some(bare(&slide.title)), on_slide(slide, index)]).collect();
    let is_named = |slide: usize, section: usize| names[slide].iter().flatten().any(|name| *name == titles[section]);
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for title in &titles { *count.entry(title).or_default() += 1; }
    let shows: Vec<(Section, Said)> = slides.iter().enumerate().map(|(index, slide)| {
        let section = shown(slide, index);
        let mut said = Said::of(&section);
        // Somebody can have written a text of the slide where its title was.
        if let Some(title) = names[index][1].as_ref().filter(|title| names[index][0].as_ref() != Some(title)) { said.whole.extend(["\n", title]); }
        (section, said)
    }).collect();
    let says: Vec<Said> = sections.iter().map(Said::of).collect();
    let is_alone = |at: usize| count[titles[at].as_str()] < 2;
    // Of several slides with one title another one can show more of what a section says, unless this one shows it all.
    let enough = |at: usize| if is_alone(at) { HALF } else { 1.0 };
    // A cover also says what stands above the sections, and an agenda what they are called. A slide from which somebody has taken everything tells about nothing else.
    let stays = |at: usize| match sections[at].layout {
        Layout::Cover => shows[at].0.layout == Layout::Cover,
        Layout::Agenda if says[at].is_empty() => (0..sections.len()).any(|other| other != at && !titles[other].is_empty() && shows[at].1.whole.contains(&titles[other])),
        _ => shows[at].1.is_empty() && shows[at].0.layout == Layout::Statement || says[at].share(&shows[at].1) >= enough(at),
    };
    // Nearly always each slide has the title of its section and shows what that says.
    let mut open: Vec<usize> = (0..slides.len().min(sections.len())).filter(|at| !is_named(*at, *at) || !stays(*at)).collect();
    if open.is_empty() { return BTreeMap::new(); }
    // A diagram writes some of its numbers in another form, and a design leaves some things out.
    let made = made();
    let drawn: Option<Vec<Said>> = made.map(|slides| slides.iter().enumerate().map(|(index, slide)| Said::of(&shown(slide, index))).collect());
    let share = |slide: usize, section: usize| [Some(&says[section]), drawn.as_ref().and_then(|drawn| drawn.get(section))].into_iter().flatten().filter(|said| !said.is_empty() || is_named(slide, section)).map(|said| said.share(&shows[slide].1)).fold(0.0, f64::max);
    // Somebody can have written over much of a slide that still has the only title of its section. A fourth of what that says tells that it is the same one, unless the changed
    // report has a section that says more of what the slide shows than of what its section says.
    let mut later: Option<Vec<Said>> = None;
    open.retain(|at| {
        let own = if is_named(*at, *at) { share(*at, *at) } else { 0.0 };
        if own >= enough(*at) { return false; }
        !is_alone(*at) || own < HALF / 2.0 || later.get_or_insert_with(|| next.iter().map(Said::of).collect()).iter().any(|now| { let shown = shows[*at].1.share(now); shown >= HALF && shown > says[*at].share(now) })
    });
    let pairs = open.iter().flat_map(|slide| open.iter().map(move |section| (*slide, *section))).filter_map(|(slide, section)| {
        let share = share(slide, section);
        (share >= HALF).then(|| ((!is_named(slide, section), Reverse((1000.0 * share) as u32), slide != section), slide, section))
    }).collect();
    let found = paired(slides.len(), pairs);
    // The words of cards, steps and quotes are nothing but texts on a slide. Where it has the same elements as the one that its section makes now, it has the same layout.
    let as_shown = |at: usize| {
        let mut section = shows[at].0.clone();
        let is_open = matches!(section.layout, Layout::Statement | Layout::Image) && !matches!(sections[at].layout, Layout::Cover | Layout::Section | Layout::Table | Layout::Chart | Layout::Metrics | Layout::Image);
        if is_open && made.and_then(|slides| slides.get(at)).is_some_and(|other| form(other, at) == form(&slides[at], at)) { section.layout = sections[at].layout; }
        section
    };
    open.into_iter().filter(|at| found[*at] != Some(*at)).map(|at| (at, found[at].map_or_else(|| as_shown(at), |section| sections[section].clone()))).collect()
}

/// The titles that somebody has given to slides by hand: another one than that of the section.
pub(crate) fn retitled(slides: &[Slide], sections: &[Section]) -> Vec<Option<String>> {
    slides.iter().zip(sections).enumerate().map(|(index, (slide, section))| on_slide(slide, index).filter(|title| *title != bare(&section.title))).collect()
}

/// Whether a slide has this title by now.
pub(crate) fn has_title(slide: &Slide, index: usize, title: &str) -> bool { on_slide(slide, index).is_some_and(|own| own == bare(title)) }

/// Which slide each old one is now, if any. If somebody has given a slide another title by hand (`shown`), and only one slide of the changed report has this one, it is that slide.
pub(crate) fn slides(old: &[Section], new: &[Section], shown: &[Option<String>]) -> Vec<Option<usize>> {
    let names = RowNames::of([old, new]);
    let mut decks = [old, new].map(|sections| sections.iter().map(|section| Known::of(section, &names)).collect::<Vec<_>>());
    // A cover is known by its place if both reports begin with one, and an agenda, if there is one, by its layout: it says what the other slides say. If all that
    // it says is on a slide with another layout in the other report, it is that one.
    let covers = [old, new].iter().all(|sections| sections.first().is_some_and(|section| section.layout == Layout::Cover));
    let is_agenda = |slide: &Known<'_>| slide.section.layout == Layout::Agenda;
    let stays = |one: &Known<'_>, others: &[Known<'_>]| others.iter().all(|other| is_agenda(other) || (&other.title, &other.said) != (&one.title, &one.said));
    let agendas = [0, 1].iter().all(|side| {
        let mut found = decks[*side].iter().filter(|slide| is_agenda(slide));
        found.next().is_some_and(|slide| stays(slide, &decks[1 - side])) && found.next().is_none()
    });
    let roles = [old, new].map(|sections| sections.iter().enumerate().map(|(at, section)| covers && at == 0 || agendas && section.layout == Layout::Agenda).collect::<Vec<_>>());
    let counts = counted(&decks, &roles, |slide| slide.things.keys().cloned().collect::<Vec<_>>());
    // A report in another language has the same numbers and other words, and hardly any of its titles. Round numbers alone are in reports about anything.
    let [before, after] = [0, 1].map(|side| script(decks[side].iter().flat_map(|slide| slide.alike.iter().chain([&slide.name]))));
    let stay = |is: fn(&Thing) -> bool| {
        let found: Vec<[usize; 2]> = counts.iter().filter(|(thing, _)| is(thing)).map(|(_, count)| *count).collect();
        let of = |sides: &[usize]| found.iter().filter(|count| sides.iter().all(|side| count[*side] > 0)).count();
        (of(&[0, 1]), of(&[0]), of(&[1]))
    };
    let ((spoken, said, says), (figures, had, has), (exact, ..)) = (stay(Thing::is_word), stay(Thing::is_figure), stay(Thing::is_exact));
    let titles = [0, 1].map(|side| decks[side].iter().zip(&roles[side]).filter(|(slide, role)| !**role && !slide.name.is_empty()).map(|(slide, _)| slide.title.as_str()).collect::<Vec<_>>());
    let kept = titles[0].iter().filter(|title| titles[1].contains(title)).count();
    // Two languages with the same letters have other small words: less than a fourth is in both, and of a few of them one or none. Two reports about other
    // subjects can have as few in common as a third. A slide whose title both have says nothing about the language of the others.
    let entitled = [0, 1].map(|side| decks[side].iter().map(|slide| slide.title.as_str()).collect::<BTreeSet<_>>());
    let mut little: BTreeMap<&str, [usize; 2]> = BTreeMap::new();
    for side in [0, 1] {
        for word in decks[side].iter().filter(|slide| !entitled[1 - side].contains(slide.title.as_str())).flat_map(|slide| &slide.little) { little.entry(word).or_default()[side] += 1; }
    }
    let [own, others] = [0, 1].map(|side| little.values().map(|count| count[side]).sum::<usize>());
    let common = little.values().map(|count| (count[0] * others).min(count[1] * own)).sum::<usize>();
    let foreign = own.min(others) > 9 && 4 * common <= (own.min(others) - 10) * own.max(others);
    // Other letters alone say little: the names of products or of months can be a third of a short report by now. Less than half of the words of a translation are
    // in both reports, but Japanese and Chinese write many of them alike.
    let other_letters = before != after && ([before, after].iter().all(|letters| [KANA, HAN].contains(letters)) || 2 * spoken < said.min(says));
    let translated = 3 * kept < titles[0].len().max(1) && (other_letters || foreign || 10 * spoken < said.min(says) && figures > 2 && exact > 0 && 5 * figures >= 4 * had.max(has));
    // What more than one slide has tells nothing about any of them.
    for slide in decks.iter_mut().flatten() { slide.things.retain(|thing, _| counts.get(thing).is_none_or(|count| count.iter().all(|count| *count < 2))); }
    let decks = decks;
    let [was, now] = &decks;
    let owners: BTreeMap<&Thing, usize> = now.iter().enumerate().filter(|(at, _)| !roles[1][*at]).flat_map(|(at, slide)| slide.things.keys().map(move |thing| (thing, at))).collect();
    let mut shared: BTreeMap<(usize, usize), Vec<&Thing>> = BTreeMap::new();
    for (left, slide) in was.iter().enumerate().filter(|(at, _)| !roles[0][*at]) {
        for thing in slide.things.keys() { if let Some(right) = owners.get(thing) { shared.entry((left, *right)).or_default().push(thing); } }
    }
    let known: BTreeMap<(usize, usize), Likeness> = shared.into_iter().map(|((left, right), things)| ((left, right), Likeness::of(&was[left], &now[right], things, translated))).collect();
    let nothing = Likeness::default();
    let like = |left: usize, right: usize| known.get(&(left, right)).unwrap_or(&nothing);
    // What one slide of each deck has alone, and what no two of the same deck have.
    let (once, single) = (|count: Option<&[usize; 2]>| count == Some(&[1, 1]), |count: Option<&[usize; 2]>| count.is_none_or(|count| count.iter().all(|count| *count < 2)));
    let (series, contents) = (counted(&decks, &roles, |slide| [&slide.series]), counted(&decks, &roles, |slide| [&slide.said]));
    let (named_once, twins, wholes) = (counted(&decks, &roles, |slide| [&slide.title]), counted(&decks, &roles, |slide| [(&slide.title, &slide.said)]), counted(&decks, &roles, |slide| [&slide.whole]));
    let alone = [0, 1].map(|side| decks[side].iter().map(|slide| !slide.name.is_empty() && single(series.get(&slide.series))).collect::<Vec<_>>());
    // A name in front of a title tells what the slide is about, if others have other names there: three of them, or half of the slides. "Example" and "Risk" on two
    // of six only say what kind of a slide it is.
    let leads = counted(&decks, &roles, |slide| Some(unlettered(&slide.lead)).filter(|lead| !lead.is_empty()));
    let several = [0, 1].iter().all(|side| {
        let (names, slides) = (leads.values().filter(|count| count[*side] > 0).count(), leads.values().map(|count| count[*side]).sum::<usize>());
        names > 2 || names > 1 && 2 * slides >= roles[*side].iter().filter(|role| !**role).count()
    });
    // The names along an axis are in another language in a translated report.
    let along = |one: &Known<'_>, other: &Known<'_>| translated || one.is_along(other);
    let (facts, values) = (counted(&decks, &roles, |slide| [&slide.facts]), counted(&decks, &roles, |slide| [&slide.figures]));
    let leading: Vec<bool> = was.iter().map(|slide| several && once(leads.get(&unlettered(&slide.lead))) && words(&slide.lead).iter().any(|word| matches!(word, Word::Telling(_)))).collect();
    let every = || (0..was.len()).flat_map(|left| (0..now.len()).map(move |right| (left, right)));
    let (pages, tables) = pages(old, new, &names);
    // Where numbers and periods are names, one of them does not become another one as long as there is one of these slides still, unless it says the same. In another language only what stays as it
    // is can tell that.
    let of_names = series_of_names(&decks, &roles);
    let is_another = |left: usize, right: usize| {
        let (one, other) = (&was[left], &now[right]);
        let chapters = [one, other].iter().all(|slide| slide.section.layout == Layout::Section);
        let renamed = || !chapters && one.family == other.family && one.marks != other.marks && !one.marks.is_empty() && !other.marks.is_empty() && of_names.get(one.family.as_str()) == Some(&true);
        let says_the_same = || if translated { like(left, right).lines > 0 } else { one.says_the_same(other) };
        !pages.contains_key(&(left, right)) && (one.is_another(other) || renamed()) && !says_the_same()
    };
    // The slides of a table that is known go by their rows alone, first those that have their title still and half of the rows that they had. None goes to a slide that
    // has less than half as many of its rows as another one.
    let paged = |left: usize, right: usize| tables[0][left].is_some_and(|table| tables[1][right] == Some(table)).then(|| {
        let common = *pages.get(&(left, right))?;
        if pages.range((left, 0)..=(left, usize::MAX)).any(|(_, others)| *others > 2 * common) { return None; }
        let [one, other] = [&was[left], &now[right]].map(|slide| slide.section.rows.len() - 1);
        Some(if was[left].title == now[right].title && 2 * common >= one { (0, Reverse(0)) } else { (1, Reverse((2000 * common / one.max(other)) as u32)) })
    });
    let mut found: Vec<Option<usize>> = (0..was.len()).map(|left| {
        let title = shown.get(left)?.as_ref().filter(|title| !roles[0][left] && !title.is_empty())?;
        let is_shown = |other: &usize| shown[*other].as_ref().map_or_else(|| bare(&was[*other].title) == *title, |other| other == title);
        let mut here = (0..now.len()).filter(|right| !roles[1][*right] && bare(&now[*right].title) == *title);
        here.next().filter(|_| here.next().is_none() && (0..was.len()).filter(is_shown).count() == 1)
    }).collect();
    settle(&mut found, every().filter_map(|(left, right)| {
        let (one, other, like) = (&was[left], &now[right], like(left, right));
        let key = if roles[0][left] || roles[1][right] { (roles[0][left] && roles[1][right] && one.section.layout == other.section.layout).then_some((0, Reverse(0)))? }
        else if is_another(left, right) { return None; }
        else if let Some(paged) = paged(left, right) { paged? }
        // Of slides that stand there more than once, none is known by what it says, but one of them can be the only one that looks as before.
        else if one.title == other.title && one.said == other.said { (once(twins.get(&(&one.title, &one.said))) || one.whole == other.whole && once(wholes.get(&one.whole))).then_some((0, Reverse(0)))? }
        else {
            // More than half of all that tells about the two is on both.
            let titled = one.name == other.name && alone[0][left];
            let says = like.common > 3 && 4 * like.common > like.all && (titled || like.titles || like.lines > 1) && (like.lines > 2 || along(one, other));
            // The same content under another title is the same slide, if only one has that, and so are the same values, also in another form.
            let only = one.alike.len() > 3 && one.said == other.said && once(contents.get(&one.said))
                || one.facts == other.facts && once(facts.get(&one.facts)) && Known::values(one.facts.iter().map(String::as_str)).len() > 2
                || !titled && one.figures == other.figures && once(values.get(&one.figures)) && one.has_telling_figures();
            let led = leading[left] && one.lead == other.lead && !one.has_other_labels(other);
            // A title with a number or a period that is a name is as good as one that no other slide has. The people in the plans of several weeks are the same, so none of them tells
            // which week it is, and most of the plan does.
            let named = one.title == other.title && !one.marks.is_empty() && of_names.contains_key(one.family.as_str()) && once(named_once.get(&one.title));
            let titled = titled || named;
            let rank = if titled && (only || says) || named && one.repeats(other).is_some() { 1 } else if only || says || led { 2 } else if titled { 3 } else { return None };
            (rank, if only { Reverse(2000) } else { like.rate() })
        };
        Some((key, left, right))
    }).collect());
    // A title that several slides have belongs to the subject before it: to the page in front of its chapter, or else to the last slide with a title of its own, as "Results" behind the second
    // experiment.
    let behind = |starts: &dyn Fn(usize, usize) -> bool| [0, 1].map(|side| {
        let mut last = None;
        (0..decks[side].len()).map(|at| { let before = last; if starts(side, at) { last = Some(at); } before }).collect::<Vec<_>>()
    });
    let parts = behind(&|side, at| !roles[side][at] && decks[side][at].section.layout == Layout::Section);
    let subjects = behind(&|side, at| roles[side][at] || alone[side][at]);
    let (mut lists, mut rows): (BTreeMap<&str, [Vec<&str>; 2]>, BTreeMap<&str, [Vec<&str>; 2]>) = Default::default();
    for (side, slides) in decks.iter().enumerate() {
        for (at, slide) in slides.iter().enumerate() {
            if !roles[side][at] { for (lists, name) in [(&mut lists, &slide.series), (&mut rows, &slide.row)] { lists.entry(name).or_default()[side].push(&slide.title); } }
        }
    }
    for titles in rows.values_mut().flatten() { titles.sort_unstable(); }
    let plain = |slide: &Known<'_>| lists[slide.series.as_str()].iter().flatten().all(|title| *title == slide.title);
    // Another slide with this title can say much more of what one of the two says.
    let is_nearer = |common: u32, left: usize, right: usize| common > 3 && common > like(left, right).common;
    let rivals = |left: usize, right: usize| (0..was.len()).any(|other| other != left && was[other].title == was[left].title && is_nearer(like(other, right).common, left, right))
        || (0..now.len()).any(|other| other != right && now[other].title == now[right].title && is_nearer(like(left, other).common, left, right));
    for chapters in [&parts, &subjects] {
        let mut members: [BTreeMap<(Option<usize>, &str), usize>; 2] = Default::default();
        for side in [0, 1] { for (at, slide) in decks[side].iter().enumerate() { *members[side].entry((chapters[side][at], slide.series.as_str())).or_default() += 1; } }
        let is_same = |before: Option<usize>, after: Option<usize>| before.zip(after).is_some_and(|(before, after)| found[before] == Some(after));
        let more = every().filter(|(left, right)| {
            let (one, other) = (&was[*left], &now[*right]);
            let within = is_same(chapters[0][*left], chapters[1][*right]) && (parts[0][*left].or(parts[1][*right]).is_none() || is_same(parts[0][*left], parts[1][*right]));
            let once = |side: usize, at: usize| members[side][&(chapters[side][at], decks[side][at].series.as_str())] == 1;
            within && one.title == other.title && !roles[0][*left] && plain(one) && once(0, *left) && once(1, *right) && !rivals(*left, *right)
        }).map(|(left, right)| ((0, Reverse(0)), left, right)).collect();
        settle(&mut found, more);
    }
    // What is left is told by the slides beside it, as far as these are still in their order.
    let (row, rest) = (in_order(&found), open(&found, &roles));
    let gaps = [0, 1].map(|side| (0..decks[side].len()).map(|at| row.iter().filter(|pair| pair[side] < at).count()).collect::<Vec<_>>());
    let shown = counted(&decks, &roles, |slide| [&slide.measures]);
    let measured = |one: &Known<'_>, other: &Known<'_>| !one.measures.is_empty() && one.measures == other.measures && one.axis.is_some() == other.axis.is_some() && single(shown.get(&one.measures))
        && !one.has_another_owner(other) && (one.axis.is_some() || one.section.layout == other.section.layout && !one.is_made_like(other));
    // The words that only one title of each deck has. Two characters of Japanese that stand together in one title and apart in the other are no word.
    let heads = counted(&decks, &roles, |slide| &slide.about);
    let headed = |one: &Known<'_>, other: &Known<'_>| {
        let couples = |slide: &Known<'_>| { let all: Vec<char> = slide.title.chars().collect(); all.windows(2).map(|two| [two[0], two[1]]).collect::<BTreeSet<_>>() };
        let both: BTreeSet<char> = couples(one).intersection(&couples(other)).filter(|two| two.iter().all(|character| wide(*character)) && !two.iter().all(|character| hiragana(*character))).flatten().copied().collect();
        let is_word = |word: &str| word.chars().count() > 1 || word.chars().all(|character| both.contains(&character));
        let words = one.about.intersection(&other.about).filter(|word| once(heads.get(word)) && is_word(word)).map(|word| Thing::Word(word.clone())).collect::<Vec<_>>();
        weigh(&words) > 1 && along(one, other) && (one.shows.is_empty() || other.shows.is_empty() || !in_common(&one.shows, &other.shows).is_empty())
    };
    // Slides that differ by nothing but numbers stay in their order, as long as there are as many of them.
    let turns = [0, 1].map(|side| {
        let mut kin: BTreeMap<_, Vec<usize>> = BTreeMap::new();
        for at in &rest[side] { kin.entry((gaps[side][*at], &decks[side][*at].title, &decks[side][*at].alike)).or_default().push(*at); }
        kin.into_values().flat_map(|slides| { let count = slides.len(); slides.into_iter().enumerate().map(move |(turn, at)| (at, (count, turn))) }).collect::<BTreeMap<_, _>>()
    });
    let mut translations = BTreeSet::new();
    if translated {
        // A number that is not round and that one slide of each report has alone tells which two belong together.
        let places = [0, 1].map(|side| decks[side].iter().enumerate().filter(|(at, _)| !roles[side][*at]).flat_map(|(at, slide)| slide.things.keys().filter(|thing| thing.is_exact()).map(move |thing| (thing, at))).collect::<BTreeMap<_, _>>());
        let elsewhere = |side: usize, at: usize, next: usize| {
            let partners: Vec<usize> = decks[side][at].things.keys().filter_map(|thing| places[1 - side].get(thing).copied()).collect();
            !partners.is_empty() && !partners.contains(&next)
        };
        // Slides of the same kind in the same order, if those with numbers have one in common. One in common tells more than the kind alone.
        let [own, others] = [0, 1].map(|side| decks[side].iter().map(|slide| (slide.form(), slide.things.keys().filter(|thing| thing.is_figure()).collect::<BTreeSet<_>>())).collect::<Vec<_>>());
        translations = certain(&rest[0], &rest[1], |left, right| {
            let ((form, numbers), (next, figures)) = (&own[left], &others[right]);
            if form != next || !was[left].is_shaped_like(&now[right]) || elsewhere(0, left, right) || elsewhere(1, right, left) { 0 } else if !numbers.is_disjoint(figures) { 2 } else { u32::from(numbers.len() < 2 || figures.len() < 2) }
        });
    }
    let divider = |left: usize, right: usize| [&was[left], &now[right]].iter().all(|slide| slide.section.layout == Layout::Section) && found.get(left + 1) == Some(&Some(right + 1));
    // Where all rows of such a slide are gone and all of the other one are new, the rows do not tell anything, and the title and the place do.
    let has_rows = |left: usize, right: usize| pages.keys().any(|(own, other)| *own == left || *other == right);
    let more = rest[0].iter().flat_map(|left| rest[1].iter().map(move |right| (*left, *right))).filter_map(|(left, right)| {
        if let Some(paged) = paged(left, right).filter(|_| has_rows(left, right) && !is_another(left, right)) { return Some((paged?, left, right)); }
        let (one, other, like) = (&was[left], &now[right], like(left, right));
        // To compare the words of two long titles takes a while, so this is only asked where all depends on it.
        let (between, made_alike) = (gaps[0][left] == gaps[1][right], LazyCell::new(|| one.is_made_like(other)));
        let [layout, next] = [one, other].map(|slide| slide.section.layout);
        if (layout == Layout::Agenda) != (next == Layout::Agenda) || is_another(left, right) { return None; }
        let again = || one.said == other.said && one.alike.len() > usize::from(!(one.own.iter().any(Thing::is_word) && *made_alike));
        // Several texts and half of all tell more than a title that is made alike, or than other names along an axis.
        let much = |lines: usize| like.lines > lines && like.common > 3 && 4 * like.common >= like.all;
        let near = || (much(2) || along(one, other)) && (like.common > 1 && 5 * like.common >= like.all && !*made_alike || like.inside || much(1) && *made_alike || measured(one, other));
        let kin = || one.title == other.title && one.alike == other.alike && turns[0][&left] == turns[1][&right];
        // "Option B" is still the same where the report has the same options as before, in whatever order. So is "Rows 2" of a long table with some of its rows.
        let listed = || pages.contains_key(&(left, right)) || { let [own, others] = &rows[one.row.as_str()]; own == others };
        let key = if !one.title.is_empty() && one.title == other.title && once(named_once.get(&one.title)) && listed() { (3, Reverse(0)) }
        else if !between { translations.contains(&(left, right)).then_some((7, Reverse(0)))? }
        else if again() { (1, Reverse(2001)) }
        else if near() { (1, like.rate()) }
        else if layout == next && headed(one, other) && !*made_alike && !(leading[left] && one.lead == other.lead && one.has_other_labels(other)) { (2, like.rate()) }
        else if divider(left, right) || kin() { (4, Reverse(0)) }
        else if let Some(rate) = (layout == next).then(|| one.repeats(other)).flatten() { (5, rate) }
        else if let Some(rate) = (layout == next && along(one, other)).then(|| one.is_written_like(other)).flatten().filter(|_| *made_alike) { (6, rate) }
        else { translations.contains(&(left, right)).then_some((7, Reverse(0)))? };
        Some((key, left, right))
    }).collect();
    settle(&mut found, more);
    // What is left of slides that stand there more than once stays in its order.
    let rest = open(&found, &roles);
    let twins = aligned(&rest[0], &rest[1], |left, right| was[left].title == now[right].title && was[left].said == now[right].said);
    settle(&mut found, twins.into_iter().map(|(left, right)| ((0, Reverse(0)), left, right)).collect());
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether a slide is taken for the only one of the changed report, asked in both directions.
    fn same(one: &Value, other: &Value) -> bool {
        let [one, other]: [Section; 2] = [one, other].map(|section| serde_json::from_value(section.clone()).unwrap_or_else(|error| panic!("{error}: {section}")));
        let found = slides(std::slice::from_ref(&one), std::slice::from_ref(&other), &[]) == [Some(0)];
        assert_eq!(found, slides(std::slice::from_ref(&other), std::slice::from_ref(&one), &[]) == [Some(0)]);
        found
    }

    #[test]
    fn other_words_for_the_same_are_told_from_another_subject() {
        let say = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
        for (one, other, expected) in [
            (say("Decision", "We start in November."), say("What we decided", "The start is in November."), true),
            (say("Data protection", "All data stays in the data center in Frankfurt."), say("Privacy", "Data never leaves the Frankfurt data center."), true),
            (say("Entra ID", "Users are synchronized from March on."), say("Moving to Entra ID", "From March on we synchronize users."), true),
            (say("現状", "申請は紙で回している。"), say("今の課題", "紙の申請書を回覧している。"), true),
            (say("ユーザーの声", "マニュアルを探す手間が減ったという意見が多く寄せられました。"), say("アンケートの結果", "マニュアルを探す手間が減った、という回答が最も多かった。"), true),
            (say("決定", "11 月に始めます。"), say("Decision", "We start in November."), true),
            (say("Decision", "We start in November."), say("결정", "11월에 시작합니다."), true),
            (say("Decision", "We start in November."), say("Our offices", "Two of them are new."), false),
            (say("Costs", "The setup is done by our own team."), say("Benefits", "The help desk gets a third fewer calls."), false),
            // The grammar of two sentences says nothing about their subject.
            (say("体制", "担当者を増やしています。"), say("予算", "費用を減らしています。"), false),
            (say("データの保護", "操作の記録は 30 日で削除します。"), say("可用性", "障害時は 1 分以内に予備へ切り替わります。"), false),
            (say("2026", "12 + 3"), say("2027", "12 - 3"), false),
        ] { assert_eq!(same(&one, &other), expected, "{one} {other}"); }
    }

    #[test]
    fn the_names_along_an_axis_say_little_about_the_subject() {
        let (regions, months) = (json!(["North region", "South region", "East region", "West region"]), json!(["January", "February", "March", "April"]));
        let chart = |title: &str, name: &str, along: &Value, values: [f64; 4]| json!({"title": title, "layout": "chart", "chart": {"kind": "column", "categories": along, "series": [{"name": name, "values": values}]}});
        let table = |title: &str, name: &str, along: &Value, values: [f64; 4]| {
            let mut rows = vec![json!(["Region", name])];
            rows.extend(values.iter().enumerate().map(|(row, value)| json!([along[row], value.to_string()])));
            json!({"title": title, "layout": "table", "rows": rows})
        };
        let (first, second) = ([120.0, 80.0, 64.0, 27.0], [3.0, 9.0, 4.0, 2.0]);
        for made in [&chart as &dyn Fn(&str, &str, &Value, [f64; 4]) -> Value, &table] {
            for (title, name, along, values, expected) in [
                ("Sales in November", "Sales", &regions, second, true),
                // Another measure of the same regions, the same one for something else, and only another name for it.
                ("Sick days in each region", "Sick days", &regions, second, false), ("Sales in each month", "Sales", &months, second, false), ("Turnover of the regions", "Turnover", &regions, first, true),
            ] {
                let (one, other) = (made("Sales in October", "Sales", &regions, first), made(title, name, along, values));
                assert_eq!(same(&one, &other), expected, "{other}");
            }
        }
    }

    /// Columns for the quarters, for the plan and for the results stand in tables about anything.
    #[test]
    fn a_table_is_not_known_by_columns_that_many_tables_have() {
        let regions = ["North", "South", "East"];
        let chart = |title: &str, names: [&str; 2], values: [[u32; 2]; 3]| {
            let series = [0, 1].map(|at| json!({"name": names[at], "values": values.map(|row| row[at])}));
            json!({"title": title, "layout": "chart", "chart": {"kind": "column", "categories": regions, "series": series}})
        };
        let table = |title: &str, names: [&str; 2], values: [[u32; 2]; 3]| {
            let mut rows = vec![json!(["Region", names[0], names[1]])];
            rows.extend(regions.iter().zip(values).map(|(region, [one, other])| json!([region, one.to_string(), other.to_string()])));
            json!({"title": title, "layout": "table", "rows": rows})
        };
        let (people, money) = ([[12, 14], [30, 31], [25, 22]], [[410, 433], [390, 401], [88, 97]]);
        for made in [&chart as &dyn Fn(&str, [&str; 2], [[u32; 2]; 3]) -> Value, &table] {
            for (names, values, expected) in [
                (["Q1", "Q2"], money, false), (["FY25", "FY26"], money, false), (["第1四半期", "第二四半期"], money, false), (["Plan", "Actual"], money, false), (["計画", "実績"], money, false),
                // Measures with names of their own have other values in the next report, and most of the values can still be the same.
                (["Staff", "Guests"], money, true), (["Q1", "Q2"], [[12, 14], [30, 32], [25, 22]], true), (["Q1", "Q2"], [[12, 14], [30, 32], [26, 23]], false),
            ] {
                let (one, other) = (made("Headcount by region", names, people), made("What each office tells us", names, values));
                assert_eq!(same(&one, &other), expected, "{other}");
            }
        }
    }

    /// The names of the rows tell them apart. What stands in front of them again and again, such as a region or a phase, does not, and tables about anything can have it.
    #[test]
    fn the_names_of_the_rows_can_stand_behind_a_region() {
        let read = |rows: &[&str]| rows.iter().map(|row| row.split('|').map(str::to_owned).collect::<Vec<_>>()).collect::<Vec<_>>();
        let table = |title: &str, rows: &[&str]| json!({"title": title, "layout": "table", "rows": read(rows)});
        for (rows, expected) in [
            (&["City|Sales", "Tokyo|1200", "Osaka|800"][..], &[0][..]), (&["No.|City|Sales", "1|Tokyo|1200", "2|Osaka|800"], &[1]), (&["Region|City|Sales", "East|Tokyo|1200", "West|Osaka|800", "West|Kobe|270", "West|Nara|150"], &[1]),
            (&["Region|State|City", "East|Chiba|Ichikawa", "East|Chiba|Funabashi", "West|Osaka|Sakai", "West|Osaka|Suita"], &[2]),
            // A city has two shops, and a day two shifts: the names are in both columns.
            (&["City|Shop", "Tokyo|North", "Tokyo|South", "Osaka|North", "Kobe|North"], &[0, 1]), (&["Day|Shift", "Monday|early", "Monday|late", "Monday|early", "Tuesday|late"], &[0, 1]), (&["2025|2026", "12|14"], &[0]), (&[], &[0]),
            // Weeks are names, and the numbers of tasks are not: they are others when one task is gone.
            (&["Week|State|Owner", "36|open|Abe", "37|done|Ito", "38|open|Ito", "39|done|Abe"], &[0]), (&["No.|Phase|Owner", "1|Plan|Abe", "2|Plan|Ito", "3|Build|Ito", "4|Build|Abe"], &[1, 2]),
        ] {
            let sections = [serde_json::from_value::<Section>(table("Shops", rows)).unwrap()];
            assert_eq!(RowNames::of([&sections, &[]]).columns(&sections[0].rows), expected, "{rows:?}");
        }
        let sales = table("Sales and costs", &["City|Sales|Costs", "Tokyo|1200|310", "Chiba|640|190", "Osaka|800|220", "Kobe|270|80"]);
        assert!(same(&sales, &table("Where we earn most", &["Region|City|Sales|Costs", "East|Tokyo|1213|323", "East|Chiba|666|216", "West|Osaka|839|259", "West|Kobe|322|132"])));
        let plan = table("Sales by city", &["Region|City|Plan|Actual", "East|Tokyo|1200|1310", "East|Chiba|640|590", "West|Osaka|800|820", "West|Kobe|270|280"]);
        assert!(!same(&plan, &table("People in each office", &["Region|City|Plan|Actual", "East|Mito|12|14", "East|Ota|9|9", "West|Himeji|14|13", "West|Nara|8|7"])));
        let shop = ["Phase|Task|Owner", "Prepare|Choose the hall|Sales", "Prepare|Print the plans|Office", "Build|Put up the shelves|Workshop", "Build|Lay the cables|Workshop", "Build|Hang the lamps|Workshop"];
        assert!(same(&table("How the new shop opens", &shop[..5]), &table("From the hall to the lamps", &shop)));
        // Three phases with two tasks each, and then one task less. The tasks are the names before and after.
        let mut days = vec!["Phase|Task|Owner|Days", "Prepare|Choose the hall|Abe|4", "Prepare|Print the plans|Ito|2", "Build|Put up the shelves|Abe|6", "Build|Lay the cables|Ueda|3", "Open|Invite the neighbours|Ito|1", "Open|Bake the bread|Kato|1"];
        let all = table("How the new shop opens", &days);
        days.remove(4);
        assert!(same(&all, &table("From the hall to the first customer", &days)));
        let tills = ["Phase|Task|Owner", "Prepare|Count the old tills|Office", "Prepare|Ask three makers|Purchasing", "Build|Move the prices|Purchasing", "Build|Teach the clerks|Sales"];
        assert!(!same(&table("How the new shop opens", &shop[..5]), &table("How the new tills arrive", &tills)));
    }

    /// A slide keeps its content and gets another title. It can say little, but more than one sentence, which can stand on slides about anything.
    #[test]
    fn a_slide_with_the_same_content_is_the_same() {
        let table = |title: &str, values: [&str; 3]| json!({"title": title, "layout": "table", "rows": [["Team", "Q1"], ["Red", values[0]], ["Blue", values[1]], ["Green", values[2]]]});
        let steps = |title: &str, labels: [&str; 3]| json!({"title": title, "layout": "process", "items": labels.map(|label| json!({"label": label}))});
        let say = |title: &str| json!({"title": title, "layout": "statement", "body": ["Room 4, from 10:30 to 11:15"]});
        for (one, other, expected) in [
            (table("Open tickets", ["3", "2", "4"]), table("How much each team has to do", ["3", "2", "4"]), true), (table("Open tickets", ["3", "2", "4"]), table("New people", ["4", "3", "2"]), false),
            (steps("How long it takes", ["January", "March", "May"]), steps("Three dates for the board", ["January", "March", "May"]), true), (steps("How long it takes", ["January", "March", "May"]), steps("Three dates for the board", ["May", "January", "March"]), false),
            (say("The first meeting"), say("Questions and answers"), false),
        ] { assert_eq!(same(&one, &other), expected, "{one} {other}"); }
        // The three charts that a file with data gets have the same numbers. What a slide without words of its own shows is known between the slides beside it, and the
        // table with all of them anywhere.
        let chart = |title: &str, kind: &str, values: [u32; 4]| json!({"title": title, "layout": "chart", "chart": {"kind": kind, "categories": ["Tokyo", "Osaka", "Nagoya", "Kobe"], "series": [{"name": "Sales", "values": values}]}});
        let cells = |title: &str| json!({"title": title, "layout": "table", "rows": [["City", "Sales", "Rooms"], ["Tokyo", "1200", "31"], ["Osaka", "800", "22"], ["Kobe", "270", "8"]]});
        let read = |sections: Vec<Value>| sections.into_iter().map(|section| serde_json::from_value(section).unwrap()).collect::<Vec<Section>>();
        let sales = [1200, 800, 640, 270];
        let old = read(vec![chart("Values by city", "column", sales), chart("Ordered values", "line", sales), chart("Comparison", "bar", sales), cells("Source rows")]);
        for (new, expected) in [
            (vec![chart("Tokyo sells most", "column", sales), chart("Ordered values", "line", sales), chart("Side by side", "bar", sales), cells("Source rows")], [Some(0), Some(1), Some(2), Some(3)]),
            (vec![chart("Tokyo sells most", "column", [1200, 850, 640, 270]), chart("Ordered values", "line", sales), chart("Staff", "bar", [40, 800, 21, 9]), cells("Source rows")], [Some(0), Some(1), None, Some(3)]),
            (vec![cells("All numbers"), chart("Ordered values", "line", sales), chart("Values by city", "column", sales)], [Some(2), Some(1), None, Some(0)]),
        ] { assert_eq!(slides(&old, &read(new.clone()), &[]), expected, "{new:?}"); }
    }

    #[test]
    fn a_slide_is_known_by_its_picture_and_by_all_its_figures() {
        let picture = |title: &str, alt: &str, base64: &str| json!({"title": title, "layout": "image", "image": {"base64": base64, "mime_type": "image/png", "alt": alt}});
        let first = picture("Where to click", "The button at the top", "aislide-media:sha256:1a2b3c4d5e6f");
        assert!(same(&first, &picture("Opening a file", "A window with three buttons", "aislide-media:sha256:1a2b3c4d5e6f")));
        assert!(!same(&first, &picture("Opening a file", "A window with three switches", "aislide-media:sha256:6f5e4d3c2b1a")));
        let metrics = |title: &str, entries: [[&str; 2]; 3]| json!({"title": title, "layout": "metrics", "metrics": entries.map(|[label, value]| json!({"label": label, "value": value}))});
        let effect = metrics("Effect", [["Found at all", "87%"], ["Users", "1,280"], ["Hours saved", "3.5"]]);
        assert!(same(&effect, &metrics("Wirkung", [["Gefunden", "87 %"], ["Nutzer", "1.280"], ["Stunden gespart", "3,5"]])));
        assert!(!same(&effect, &metrics("Budget", [["Licenses", "87%"], ["Servers", "20"], ["Training", "4"]])));
    }

    /// Dates, quarters, numbers of steps and the form of a diagram are the same for many subjects.
    #[test]
    fn what_many_slides_have_does_not_tell_what_one_is_about() {
        let say = |title: &str, text: &str| json!({"title": title, "layout": "statement", "body": [text]});
        let pairs = |title: &str, layout: &str, field: [&str; 2], entries: &[[&str; 2]]| json!({"title": title, "layout": layout, "items": entries.iter().map(|[one, other]| json!({field[0]: one, field[1]: other})).collect::<Vec<_>>()});
        let table = |title: &str, name: &str, entries: &[[&str; 2]]| { let mut rows = vec![json!(["When", name])]; rows.extend(entries.iter().map(|entry| json!(entry))); json!({"title": title, "layout": "table", "rows": rows}) };
        let diagram = |title: &str, preset: &str, data: Value| json!({"title": title, "layout": "diagram", "part": {"preset": preset, "data": data}});
        let (dated, steps) = (["date", "label"], ["label", "detail"]);
        let list = |title: &str, items: [&str; 5]| diagram(title, "list/checklist", json!({"kind": "checklist", "items": items.iter().enumerate().map(|(index, label)| json!({"label": label, "status": if index < 3 { "done" } else { "blocked" }})).collect::<Vec<_>>(), "words": {"done": "完了", "open": "未着手", "blocked": "保留", "na": "対象外", "owner": "担当", "due": "期限"}}));
        let lanes = |title: &str, lanes: [&str; 3], labels: [&str; 5]| {
            let ids = labels.map(|label| label.to_lowercase());
            let forms = [(0, "event"), (1, "task"), (1, "decision"), (2, "task"), (0, "event")];
            let steps: Vec<_> = labels.iter().zip(&ids).zip(forms).map(|((label, id), (lane, shape))| json!({"id": id, "label": label, "lane": lane, "shape": shape})).collect();
            diagram(title, "flow/swimlane", json!({"kind": "swimlane", "lanes": lanes, "steps": steps, "flows": ids.windows(2).map(|pair| json!({"from": pair[0], "to": pair[1], "label": if pair[0] == ids[2] { "Yes" } else { "" }})).collect::<Vec<_>>()}))
        };
        for (one, other) in [
            (say("Data protection", "All data stays in Frankfurt (as of 2026-12-01)."), say("Budget", "Licenses are paid monthly (as of 2026-12-01).")),
            (say("データの保護", "2026年12月1日時点で、記録は国内に保管しています。"), say("予算", "2026年12月1日時点で、費用は計画どおりです。")),
            (say("Data protection", "1,280,000 files are encrypted."), say("Budget", "We pay 1,280,000 euros each year.")),
            (say("Opening hours", "From 8:00 to 12:30 and from 13:30 to 18:00."), say("Phone support", "Agents answer 8:00-12:30, then 13:30-18:00.")),
            (table("Roadmap", "Work", &[["Q1", "Design"], ["Q2", "Build"], ["Q3", "Test"], ["Q4", "Launch"]]), table("Hiring", "People", &[["Q1", "Designers"], ["Q2", "Testers"], ["Q3", "Drivers"], ["Q4", "Managers"]])),
            (table("Roadmap", "Work", &[["2026", "Design"], ["2027", "Build"], ["2028", "Test"]]), table("Hiring", "People", &[["2026", "Designers"], ["2027", "Testers"], ["2028", "Drivers"]])),
            (pairs("Roadmap", "timeline", dated, &[["Q1", "Design"], ["Q2", "Build"], ["Q3", "Test"], ["Q4", "Launch"]]), pairs("Hiring", "timeline", dated, &[["Q1", "Designers"], ["Q2", "Testers"], ["Q3", "Drivers"], ["Q4", "Managers"]])),
            (pairs("Roadmap", "timeline", dated, &[["January", "Design"], ["February", "Build"], ["September", "Launch"]]), pairs("Hiring", "timeline", dated, &[["January", "Sales"], ["February", "Legal"], ["September", "Finance"]])),
            (pairs("開発の予定", "timeline", dated, &[["4月", "設計"], ["5月", "構築"], ["6月", "試験"]]), pairs("採用の計画", "timeline", dated, &[["4月", "営業"], ["5月", "経理"], ["6月", "人事"]])),
            (pairs("Installing the app", "process", steps, &[["Step 1", "Download"], ["Step 2", "Unpack"], ["Step 3", "Start"]]), pairs("Asking for leave", "process", steps, &[["Step 1", "Form"], ["Step 2", "Approval"], ["Step 3", "Calendar"]])),
            (pairs("導入の手順", "process", steps, &[["手順4", "申請書を出す"], ["手順5", "承認を得る"], ["手順6", "端末を受け取る"]]), pairs("障害時の対応", "process", steps, &[["手順4", "影響を調べる"], ["手順5", "予備に切り替える"], ["手順6", "原因を直す"]])),
            (list("Release", ["Tests", "Docs", "Notes", "Video", "Blog"]), list("Onboarding", ["Laptop", "Badge", "Desk", "Phone", "Keys"])),
            (lanes("How a customer orders", ["Customer", "Sales", "Operations"], ["Order", "Check", "Approved", "Ship", "Receive"]), lanes("What happens in an outage", ["Monitoring", "Help desk", "Engineers"], ["Alarm", "Ticket", "Severe", "Repair", "Silence"])),
        ] { assert!(!same(&one, &other), "{one} {other}"); }
    }

    /// Somebody gives a slide a better title and corrects a number, or adds a month or a step. It is the same slide.
    #[test]
    fn a_slide_with_most_of_what_it_said_is_the_same_under_another_title() {
        let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        let chart = |title: &str, count: usize, last: u32| {
            let values = |first: u32| (0..count as u32).map(|month| if month == 10 { last } else { first + month * 3 }).collect::<Vec<_>>();
            json!({"title": title, "layout": "chart", "chart": {"kind": "column", "categories": &months[..count], "series": [{"name": "Revenue", "values": values(110)}, {"name": "Costs", "values": values(70)}]}})
        };
        let small = |title: &str, name: &str, values: [u32; 4]| json!({"title": title, "layout": "chart", "chart": {"kind": "column", "categories": ["Q1", "Q2", "Q3", "Q4"], "series": [{"name": name, "values": values}]}});
        let prices = |title: &str, last: &str| json!({"title": title, "layout": "table", "rows": [["Plan", "Price"], ["Basic", "10"], ["Team", "20"], ["Enterprise", last]]});
        let steps = |title: &str, labels: &[&str]| json!({"title": title, "layout": "process", "items": labels.iter().map(|label| json!({"label": label})).collect::<Vec<_>>()});
        let metrics = |title: &str, sales: &str| json!({"title": title, "layout": "metrics", "metrics": [{"label": "Won", "value": sales}, {"label": "Lost", "value": "188"}]});
        for (one, other, expected) in [
            (chart("Revenue and costs by month", 12, 140), chart("Both are growing", 12, 141), true), (chart("Revenue and costs by month", 11, 140), chart("Both are growing", 12, 140), true),
            (small("Revenue by quarter", "Revenue", [11, 12, 13, 14]), small("What we earned", "Revenue", [11, 12, 13, 15]), true), (small("四半期ごとの実績", "ARR", [11, 12, 13, 14]), small("伸びが続いている", "ARR", [11, 12, 13, 15]), true),
            (prices("Prices of the three plans", "30"), prices("Bigger teams pay less for each user", "28"), true), (steps("Setup", &["Get it", "Run it", "Log in"]), steps("First steps", &["Get it", "Run it", "Log in", "Use it"]), true),
            (metrics("Survey", "812"), metrics("Results", "813"), true),
            // The same numbers under another name, and other ones of another measure.
            (small("Revenue by quarter", "Revenue", [110, 240, 130, 370]), small("What we earned", "Turnover", [110, 240, 130, 370]), true), (small("Revenue by quarter", "Revenue", [11, 12, 13, 14]), small("What we spent", "Costs", [11, 12, 13, 15]), false),
        ] { assert_eq!(same(&one, &other), expected, "{one} {other}"); }
    }

    #[test]
    fn dates_and_numbers_of_one_digit_tell_nothing() {
        let found = |text: &str| numbers(&json!(text)).join(" ");
        for (text, expected) in [
            ("87 % of 1,280 users", "87 1280"), ("1.280.000 and 1\u{a0}280\u{202f}000", "1280000 1280000"), ("99.9% 99,9 %", "999 999"), ("No 7, no 19.", "19"), ("up to 2,000", "2000"),
            ("2026-12-01, 01.12.2026, 12/2026, 2026年12月1日, FY2026, 2026年度", ""), ("From 9:30 to 12:00", ""), ("Q1 Q2 Q3 Q4", ""), ("4月 5月 6月 40人", "40"), ("Step 1 of 2", ""), ("Three", ""),
        ] { assert_eq!(found(text), expected, "{text}"); }
        // The numbers of a chart are no years.
        let values: Vec<String> = [json!(1950.0), json!(2010.5), json!(-640.0), json!(7), json!(null)].iter().flat_map(numbers).collect();
        assert_eq!(values, ["1950", "20105", "640"]);
    }

    #[test]
    fn a_report_is_in_the_letters_of_a_third_of_its_texts() {
        let found = |texts: &[&str]| script(texts.iter().map(|text| (*text).to_owned()).collect::<Vec<_>>().iter());
        let (latin, japanese, chinese) = (0, found(&["ひらがな"]), found(&["企业搜索"]));
        assert!(japanese != latin && chinese != latin && japanese != chinese);
        for (texts, expected) in [
            (&["Costs", "Licenses are paid for each user.", "The Tokyo office (東京) opened in May.", "Offices"][..], latin), (&["SLA", "Azure AI Search", "社内文書の検索に使う", "Cosmos DB", "体制", "Microsoft Entra の一般提供"], japanese),
            (&["体制", "予算", "会議は月に 1 回"], japanese), (&["决定", "十一月开始", "SLA"], chinese),
            // Without any kana it is Chinese if it has characters that Japanese does not write. Those of old names are none of them.
            (&["体制", "予算", "来月予定"], japanese), (&["齋藤", "渡邊", "國立大學"], japanese), (&["計畫", "我們十一月開始", "SLA"], chinese), (&["预算", "三月"], chinese), (&["12 + 3", ""], latin), (&["Δ of 5 %", "Costs", "Sales", "Users"], latin),
        ] { assert_eq!(found(texts), expected, "{texts:?}"); }
        let others: BTreeSet<u32> = ["Решение", "Απόφαση", "القرار", "החלטה", "결정", "การตัดสินใจ", "निर्णय"].iter().map(|text| found(&[text])).collect();
        assert!(others.len() == 7 && !others.contains(&latin) && !others.contains(&japanese) && !others.contains(&chinese), "{others:?}");
    }

    /// What the slides of a report are in the changed one. Both have the same cover, and the same slide at their end.
    fn within(old: &[Value], new: &[Value]) -> Vec<Option<usize>> {
        let deck = |slides: &[Value]| {
            let mut all = vec![json!({"title": "The year in our shops", "layout": "cover"})];
            all.extend_from_slice(slides);
            all.push(json!({"title": "Contact", "layout": "closing", "body": ["Write to the front desk."]}));
            all.into_iter().map(|section| serde_json::from_value(section).unwrap()).collect::<Vec<Section>>()
        };
        let mut found = slides(&deck(old), &deck(new), &[]);
        assert_eq!(found.pop(), Some(Some(new.len() + 1)), "{new:?}");
        assert_eq!(found.remove(0), Some(0), "{new:?}");
        found.into_iter().map(|slide| slide.map(|slide| slide - 1)).collect()
    }
    fn say(title: &str, text: &str) -> Value { json!({"title": title, "layout": "statement", "body": [text]}) }
    fn cards(title: &str, entries: &[[&str; 2]]) -> Value { json!({"title": title, "layout": "columns", "items": entries.iter().map(|[label, detail]| json!({"label": label, "detail": detail})).collect::<Vec<_>>()}) }
    fn figures(title: &str, entries: [[&str; 2]; 3]) -> Value { let metrics = entries.map(|[label, value]| json!({"label": label, "value": value})); json!({"title": title, "layout": "metrics", "metrics": metrics}) }
    fn columns(title: &str, name: &str, values: [u32; 4]) -> Value { json!({"title": title, "layout": "chart", "chart": {"kind": "column", "categories": ["North", "South", "East", "West"], "series": [{"name": name, "values": values}]}}) }

    /// The slides about two towns have the same titles but for one word, and the same labels. One of them that takes the place of another is not the same, and one
    /// of which a word was corrected is.
    #[test]
    fn titles_that_are_made_alike_do_not_say_what_a_slide_is_about() {
        let berlin = [["Visitors", "1,200"], ["Shops", "14"], ["Staff", "96"]];
        let hours = |opening: &'static str, delivery: &'static str| [["Opening", opening], ["Delivery", delivery]];
        let clerks = hours("They open the doors at nine and count the money.", "Parcels leave the house before noon.");
        for (one, other, expected) in [
            (figures("Berlin in numbers", berlin), figures("Hamburg in numbers", [["Visitors", "1,900"], ["Shops", "22"], ["Staff", "130"]]), None),
            (figures("大阪支店の数字", [["来店", "1,200 人"], ["店舗", "14 店"], ["社員", "96 人"]]), figures("福岡支店の数字", [["来店", "1,900 人"], ["店舗", "22 店"], ["社員", "130 人"]]), None),
            (figures("Berlin in numbers", berlin), figures("Potsdam in numbers", berlin), Some(0)),
            // A unit behind the title makes no other title of it.
            (columns("Revenue by region (million euros)", "2026", [410, 390, 88, 97]), columns("Headcount by region", "2026", [12, 31, 25, 8]), None),
            (cards("How Berlin works", &hours("From nine to six, on Sundays from noon.", "By bike within two hours.")), cards("How Hamburg works", &hours("All day and all night.", "With the ferry in the morning.")), None),
            (cards("How the clerks work", &clerks), cards("How the staff work", &hours("They open the doors at nine and count the cash.", "Parcels leave the house before noon.")), Some(0)),
            // Another word at another place says that something has changed, not that it is about something else.
            (say("We are two weeks late and within budget", "The ground was frozen."), say("We have made up one week and stay within budget", "The ground is dry again."), Some(0)),
            (say("9月の来館者は計画を上回りました", "夏の展示が続いています。"), say("10月の来館者は去年に届きませんでした", "雨の日が多くありました。"), Some(0)),
            // Nearly the same sentence, in which the word that the titles do not have in common was not exchanged.
            (say("お客様の声", "電話がつながりやすくなったという声が多く届いています。"), say("利用者の声", "電話がつながりやすくなった、という声を多くいただきました。"), Some(0)),
            // The same thing of two others.
            (columns("外科の病床は満床に近い", "床数", [31, 28, 30, 29]), columns("小児科の病床は空いている", "床数", [12, 9, 14, 8]), None),
        ] { assert_eq!(within(std::slice::from_ref(&one), std::slice::from_ref(&other)), [expected], "{one} {other}"); }
    }

    /// Metrics and dates have labels as a chart has names, and the same values can stand in another form or beside other ones.
    #[test]
    fn a_slide_is_known_by_its_labels_and_values() {
        let table = |title: &str, rows: &[[&str; 3]]| json!({"title": title, "layout": "table", "rows": rows});
        let dates = |title: &str, labels: [&str; 3], year: &str| json!({"title": title, "layout": "timeline", "items": labels.iter().enumerate().map(|(at, label)| json!({"label": label, "date": format!("{year}-0{}", at + 1)})).collect::<Vec<_>>()});
        let floors = [["Floor", "Seats", "Lamps"], ["Ground", "40", "12"], ["First", "31", "8"], ["Second", "27", "9"], ["Attic", "15", "4"]];
        for (one, other, expected) in [
            (figures("How we did", [["Loans", "4,210"], ["Readers", "880"], ["Hours", "61"]]), figures("A strong spring", [["Loans", "5,020"], ["Readers", "910"], ["Hours", "58"]]), Some(0)),
            (figures("How we did", [["Loans", "4,210"], ["Readers", "880"], ["Hours", "61"]]), figures("What it costs", [["Heating", "5,020"], ["Light", "910"], ["Water", "58"]]), None),
            (dates("Until the opening", ["Permit", "Works", "Opening"], "2026"), dates("When it happens now", ["Permit", "Works", "Opening"], "2027"), Some(0)),
            (columns("Visitors by region", "Visitors", [124, 318, 257, 86]), table("All at one glance", &[["Wing", "Guests", "Rooms"], ["Old", "124", ""], ["New", "318", ""], ["Mill", "257", ""], ["Barn", "86", ""]]), Some(0)),
            // Half of the rows are left, and one of their values is new.
            (table("Where people sit", &floors), table("Two floors are left", &[floors[0], floors[1], ["First", "35", "8"]]), Some(0)), (table("Where people sit", &floors), table("Two floors are left", &[floors[0], ["Ground", "44", "19"], ["First", "35", "8"]]), None),
        ] { assert_eq!(within(std::slice::from_ref(&one), std::slice::from_ref(&other)), [expected], "{one} {other}"); }
    }

    /// Slides with little on them are known by a word that only one title has, and by the name that stands in front of each title.
    #[test]
    fn a_slide_is_known_by_the_telling_word_of_its_title() {
        let (visitors, hall) = (|values: [u32; 4]| columns("Visitors by region", "Visitors", values), say("The new hall", "It opens on time."));
        let old = [visitors([12, 31, 25, 8]), say("Three shops look for a manager", "We talk to nine people in May."), hall.clone()];
        assert_eq!(within(&old, &[visitors([14, 30, 26, 9]), say("One shop still looks for a manager", "The others have found somebody."), hall]), [Some(0), Some(1), Some(2)]);
        // The same word stands in front of another measure.
        assert_eq!(within(&[visitors([12, 31, 25, 8])], &[columns("Costs of the visitors", "Costs", [410, 390, 88, 97])]), [None]);
        let old = [say("Coast: a good summer", "Every room was taken."), say("Hills: fewer guests", "It rained for weeks."), say("City: the fair is back", "Two halls are booked.")];
        let new = [say("Hills: the hut is open", "Hikers sleep there from June on."), say("City: more trams", "They run until midnight."), say("Coast: the season is over", "We paint the pier now.")];
        assert_eq!(within(&old, &new), [Some(2), Some(0), Some(1)]);
        let old = [say("駅前店 前年を上回る", "朝の来店が増えました。"), say("港店 工事で減少", "入口が半分ふさがっています。")];
        assert_eq!(within(&old, &[say("港店は再開した", "看板を新しくしました。"), say("駅前店は人手が足りない", "二人を募集しています。")]), [Some(1), Some(0)]);
        // Two of five say what kind of a slide it is, so the next example is another one.
        let (shelf, till, risk) = (say("The shelf by the door", "It is empty at noon."), say("Our new till", "Everybody has learned it."), say("Risk: the old printer", "It stops twice a day."));
        let old = [shelf.clone(), say("Example: the bakery at the station", "It opens at five and sells rolls to commuters."), till.clone(), risk.clone()];
        assert_eq!(within(&old, &[shelf, say("Example: the library at night", "Students want to read until midnight."), till, risk]), [Some(0), None, Some(2), Some(3)]);
        // The name in front is that of a field here, and what the slide says of it is something else.
        let old = [cards("Care: a place in nursery for each child", &[["Rooms", "Two more in the west."], ["Staff", "Nine teachers."]]), cards("Trade: help for empty shops", &[["Rent", "Half of it for a year."], ["Advice", "Each Monday."]])];
        assert_eq!(within(&old, &[cards("Care: more help at home", &[["Nurses", "They come by car."], ["Meals", "Hot at noon."]]), cards("Trade: help for empty shops and stalls", &[["Rent", "A third of it for a year."], ["Advice", "Each Monday."]])]), [None, Some(1)]);
    }

    #[test]
    fn a_number_can_be_a_name() {
        for (one, other, expected) in [
            (say("Hall 2", "Seats for forty, with a projector."), say("Hall 3", "A quiet office for two."), None), (say("Hall 2", "Seats for forty, with a projector."), say("Hall 2", "A quiet office for two."), Some(0)),
            (say("3 階の案内", "会議室と休憩室があります。"), say("5 階の案内", "図書と資料を置いています。"), None), (say("第3章 準備", "道具をそろえます。"), say("第4章 準備", "机を並べます。"), None),
            // The page in front of a chapter is still that of this chapter when another one has come before it.
            (json!({"title": "第3章 準備", "layout": "section"}), json!({"title": "第4章 準備", "layout": "section"}), Some(0)),
            // A year, a share and an amount are none.
            (say("Goals 2026", "Fewer calls at night."), say("Goals 2027", "A shop in each town."), Some(0)), (say("Sales rose by 12%", "The new shop helped."), say("Sales rose by 15%", "Two products sold well."), Some(0)),
            (say("申請は 40 件", "窓口で受けました。"), say("申請は 55 件", "半分は郵送です。"), Some(0)),
            (say("Open tickets: 85", "The office has sent its list."), say("Open tickets: 64", "A bus stops at the door."), Some(0)), (say("売上 410 百万円", "窓口で受けました。"), say("売上 433 百万円", "半分は郵送です。"), Some(0)),
        ] { assert_eq!(within(std::slice::from_ref(&one), std::slice::from_ref(&other)), [expected], "{one} {other}"); }
        for (title, expected) in [
            ("Hall 2", &["2"][..]), ("Room 12: the plan", &["12"]), ("3 号室の使い方", &["3"]), ("三号館", &["三"]), ("Goals 2026", &[]), ("Sales rose by 12%", &[]), ("Top 5 shops", &[]), ("12 people in 3 teams", &[]), ("4 月の予定", &[]), ("第2四半期", &[]), ("June 3", &[]),
            ("Phase 2: what comes next", &["2"]), ("Hall #2", &["2"]), ("Open tickets (85)", &[]), ("Cost per visit $85", &[]), ("Response time 12 ms", &[]), ("Uptime 98 %", &[]), ("営業利益 120百万円", &[]), ("稼働率 85 パーセント", &[]), ("会議室 3", &["3"]),
            ("第2会議室の設備", &["2"]), ("2号店の売上", &["2"]), ("第1工場の稼働率", &["1"]), ("第 2 回の会議", &[]), ("第四季度重点", &[]), ("施策①", &["1"]), ("①概要", &[]), ("1. 概要", &[]), ("First floor", &["1"]), ("First results", &[]), ("Phase two", &["2"]),
            ("Three shops look for a manager", &[]), ("Incident 4711", &["4711"]), ("Room 1204: heating", &["1204"]), ("Visitors 4711", &[]), ("Incident 2026", &[]), ("Plan A: rent a floor", &["A"]), ("A社の提案", &["A"]), ("Building A Better Office", &[]), ("IT 部門の案", &[]),
        ] { assert_eq!(numbered(title), expected, "{title}"); }
        // What the number of a chapter stands in front of is a word, and no unit.
        assert_eq!((named("1. 概要"), named("①概要"), named("3 拠点の売上")), ("概 要".to_owned(), "概 要".to_owned(), "の 売 上".to_owned()));
    }

    /// One word in common, or the names of what every hall has, do not make one hall of two.
    #[test]
    fn a_slide_with_another_number_has_to_say_the_same() {
        let metrics = |title: &str, values: [&str; 3]| json!({"title": title, "layout": "metrics", "metrics": [{"label": "Seats", "value": values[0]}, {"label": "Rent", "value": values[1]}, {"label": "Bookings", "value": values[2]}]});
        let team = |title: &str, people: [&str; 6]| json!({"title": title, "layout": "table", "rows": [["Name", "Task", "Phone"], [people[0], "Doors", people[3]], [people[1], "Lights", people[4]], [people[2], "Sound", people[5]]]});
        for (one, other, expected) in [
            (say("Hall 2", "Seats for forty, with a projector."), say("Hall 3", "A quiet office with a projector."), None),
            (say("Hall 2", "Seats for forty, with a projector."), say("Hall 3", "Seats for forty, and a projector."), Some(0)),
            (metrics("Hall 2", ["40", "1,250", "36"]), metrics("Hall 3", ["65", "1,900", "22"]), None),
            (team("Team 1", ["Marc", "Elena", "Jonas", "4417", "4420", "4438"]), team("Team 2", ["Aiko", "Pavel", "Rosa", "5102", "5115", "5120"]), None),
            (say("第1工場の稼働率", "三交代で動いています。"), say("第2工場の稼働率", "新しい炉を入れました。"), None),
            (say("Step 2: Choose a supplier", "We ask three companies for their prices."), say("Step 3: Choose a supplier", "We ask four companies for an offer."), Some(0)),
        ] { assert_eq!(within(std::slice::from_ref(&one), std::slice::from_ref(&other)), [expected], "{one} {other}"); }
    }

    /// The weeks of a plan are names: one of them does not become another one that has more of its people, as long as it is there itself. Steps only count.
    #[test]
    fn a_number_that_is_still_there_stays_with_its_slide() {
        let week = |number: u32, people: [&str; 4]| json!({"title": format!("Week {number}"), "layout": "table", "rows": [["Day", "Early", "Late"], ["Monday", people[0], people[1]], ["Thursday", people[2], people[3]]]});
        let (first, second, third) = (["Anna", "Ben", "Carl", "Dora"], ["Ben", "Carl", "Dora", "Anna"], ["Carl", "Dora", "Anna", "Ben"]);
        let old = [week(24, first), week(25, second), week(26, third)];
        assert_eq!(within(&old, &[week(25, ["Ben", "Carl", "Dora", "Emil"]), week(26, third), week(27, second)])[1..], [Some(0), Some(1)]);
        let months = |names: [&str; 2], texts: [&str; 2]| [0, 1].map(|at| say(&format!("Costs in {}", names[at]), texts[at]));
        assert_eq!(within(&months(["May", "June"], ["The roof was repaired.", "New lamps for all floors."]), &months(["June", "July"], ["Lamps for the floors, and paint.", "The roof is leaking again."])), [None, Some(0)]);
        // The content of a hall under the number of another one, as after a hall is gone from the row, tells more than the number.
        let quiet = |title: &str| json!({"title": title, "layout": "statement", "body": ["A quiet office for two people at a time.", "Its window looks at the harbor."]});
        let halls = [say("Hall 1", "The door is always open."), say("Hall 2", "Seats for forty, with a projector."), quiet("Hall 3")];
        assert_eq!(within(&halls, &[halls[0].clone(), quiet("Hall 2")]), [Some(0), None, Some(1)]);
        assert_eq!(within(&halls[1..2], &[say("Hall 2", "It is closed until May."), say("Hall 3", "It has forty seats.")]), [Some(0)]);
    }

    #[test]
    fn slides_that_stand_there_more_than_once_stay_in_their_order() {
        let (turn, asking, checking) = (say("Your turn", "Try it with the person next to you."), say("Asking", "Say what you need."), say("Checking", "Read the answer twice."));
        assert_eq!(within(&[asking.clone(), turn.clone(), checking.clone(), turn.clone()], &[turn.clone(), asking.clone(), checking.clone(), turn.clone()]), [Some(1), Some(0), Some(2), Some(3)]);
        assert_eq!(within(&[asking.clone(), turn.clone(), checking.clone(), turn.clone()], &[asking, turn, checking]), [Some(0), Some(1), Some(2), None]);
        // The copy of a slide in which somebody has changed something stands in front of it.
        let shown = |values: [u32; 4]| columns("Values by region", "Visitors", values);
        assert_eq!(within(&[shown([12, 31, 25, 8])], &[shown([31, 12, 25, 8]), shown([12, 31, 25, 8])]), [Some(1)]);
        let mut bars = shown([12, 31, 25, 8]);
        bars["chart"]["kind"] = json!("bar");
        assert_eq!(within(&[shown([12, 31, 25, 8])], &[bars, shown([12, 31, 25, 8])]), [Some(1)]);
    }

    /// "Option B" is still the same where the report has the same options as before, and goes with its content where it has others.
    #[test]
    fn titles_of_a_row_count_together() {
        let (rent, build) = ("Rent a floor.", "Build a house in the park.");
        assert_eq!(within(&[say("Option A", rent), say("Option B", build)], &[say("Option A", "Share the hall."), say("Option B", "Wait for a year.")]), [Some(0), Some(1)]);
        assert_eq!(within(&[say("Option A", rent), say("Option B", build)], &[say("Option B", "Wait for a year."), say("Option A", "Share the hall.")]), [Some(1), Some(0)]);
        assert_eq!(within(&[say("Option A", rent), say("Option B", build)], &[say("Option A", build)]), [None, Some(0)]);
        assert_eq!(within(&[say("Option A", rent), say("Option B", build)], &[say("Option A", "Share the hall."), say("Option B", "Wait for a year."), say("Option C", "Ask the town.")]), [None, None]);
        // The name of a period says which one it is, and no other title counts "Costs".
        for (old, new) in [(["Costs", "Costs 2027"], "Costs 2028"), (["This week", "Next week"], "Last week"), (["9月の予定", "10月の予定"], "11月の予定"), (["People", "Next year"], "Two years ago")] {
            assert_eq!(within(&[say(old[0], rent), say(old[1], build)], &[say(new, "Ask the town."), say(old[0], "Share the hall."), say(old[1], "Wait for a year.")]), [Some(1), Some(2)], "{old:?}");
        }
    }

    /// The number in the title of such a slide is only its place. The table can have more slides than before, or fewer, and its rows can be on others of them.
    #[test]
    fn a_slide_of_a_long_table_is_known_by_its_rows() {
        let rows = [["Tokyo", "1,200"], ["Osaka", "870"], ["Kobe", "615"], ["Nara", "231"], ["Otaru", "164"], ["Akita", "358"], ["Gifu", "427"], ["Mito", "593"], ["Suita", "746"], ["Sakai", "982"], ["Uji", "138"], ["Tsu", "319"]];
        let pages = |title: &str, rows: &[[&str; 2]]| rows.chunks(4).enumerate().map(|(page, rows)| {
            let mut cells = vec![json!(["City", "Sales"])];
            cells.extend(rows.iter().map(|row| json!(row)));
            json!({"title": format!("{title} {}", page + 1), "layout": "table", "rows": cells})
        }).collect::<Vec<_>>();
        // A chart in front of the table has the same values, so none of them tells which slide it is on.
        let report = |rows: &[[&str; 2]]| {
            let (names, values): (Vec<_>, Vec<_>) = rows.iter().map(|[name, value]| (*name, value.replace(',', "").parse::<u32>().unwrap())).unzip();
            let mut all = vec![json!({"title": "Values by city", "layout": "chart", "chart": {"kind": "column", "categories": names, "series": [{"name": "Sales", "values": values}]}})];
            all.extend(pages("Rows", rows));
            all
        };
        let [mut half, mut whole, mut sorted] = [rows[8..10].to_vec(), rows[8..].to_vec(), rows.to_vec()];
        half.extend(&rows[..8]);
        whole.extend(&rows[..8]);
        sorted.sort();
        let [mut front, mut last, mut middle] = [rows[5..8].to_vec(), rows[..5].to_vec(), rows.to_vec()];
        front.extend(&rows[..5]);
        last[4] = ["Otaru Port", "164"];
        for (row, name) in middle[4..8].iter_mut().zip(["Kyoto", "Ise", "Gero", "Hakone"]) { row[0] = name; }
        for (old, new, expected) in [
            (&rows[..8], &half[..], vec![Some(0), Some(1), Some(2)]), (&rows[..8], &whole, vec![Some(0), Some(2), Some(3)]), (&rows[..8], &sorted, vec![Some(0), Some(2), Some(1)]),
            (&half, &rows[..8], vec![Some(0), Some(1), Some(2), None]), (&rows, &rows[4..8], vec![Some(0), None, Some(1), None]),
            // The last slide has one row. Most rows of the second one are on the first one now, or those of the first one are on the second one.
            (&rows[..8], &rows[3..8], vec![Some(0), None, Some(1)]), (&rows[..5], &front, vec![Some(0), None, Some(2)]),
            // The only row of the last slide has another name, and so have all of a slide in the middle.
            (&rows[..5], &last, vec![Some(0), Some(1), Some(2)]), (&rows, &middle, vec![Some(0), Some(1), Some(2), Some(3)]),
        ] { assert_eq!(within(&report(old), &report(new)), expected, "{new:?}"); }
        // The tables of two halls look like a long one. A new hall in front of them has none of their rooms, so each of them has another number, whatever is counted there.
        let counted = rows[..8].iter().map(|[name, _]| [*name, "5"]).collect::<Vec<_>>();
        let mut halls = rows[8..].to_vec();
        halls.extend(&counted);
        assert_eq!(within(&pages("Hall", &rows[..8]), &pages("Hall", &halls)), [Some(1), Some(2)]);
        // A year later the first of two columns has gone, another one has come, and so have three towns. The best ones stand in front again.
        let towns = |first: usize, header: &str, slides: &[&str]| slides.iter().enumerate().map(|(page, rows)| {
            let cells = std::iter::once(header).chain(rows.split(' ')).map(|row| row.split('|').collect::<Vec<_>>()).collect::<Vec<_>>();
            json!({"title": format!("Sales by town {}", first + page), "layout": "table", "rows": cells})
        }).collect::<Vec<_>>();
        let years = towns(1, "Town|2025|2026", &["Suita|412|983 Kobe|388|871 Nara|455|764", "Otaru|267|652 Gifu|351|543 Mito|198|437"]);
        let later = towns(1, "Town|2026|2027", &["Akita|905|991 Kobe|871|954 Suita|983|921", "Nara|764|848 Otaru|652|731 Gifu|543|619", "Uji|312|508 Mito|437|466 Tsu|205|281"]);
        assert_eq!(within(&years, &later), [Some(0), Some(1)]);
        // Two tables with one title count something else for the same towns. The first one gets a slide, so the number of the second one is on a slide of the first one now, and
        // each slide goes with its towns.
        let both = |boxes: &[&str], tons: &[&str]| [towns(1, "Town|Boxes", boxes), towns(boxes.len() + 1, "Town|Tons", tons), vec![say("Next steps", "The team meets each week.")]].concat();
        let old = both(&["Suita|983 Kobe|871 Nara|764", "Otaru|652 Gifu|543 Mito|437"], &["Suita|52 Kobe|47 Nara|39", "Otaru|33 Gifu|25 Mito|14"]);
        let new = both(&["Akita|912 Otaru|905 Uji|890", "Gifu|771 Mito|704 Tsu|586", "Nara|455 Kobe|431 Suita|402"], &["Suita|49 Kobe|46 Nara|45", "Otaru|41 Gifu|37 Mito|28"]);
        assert_eq!(within(&old, &new), [Some(2), Some(1), Some(3), Some(4), Some(5)]);
    }

    /// A cover stays the cover. Where only one of the reports begins with one, it is a slide like the others.
    #[test]
    fn a_cover_is_known_by_its_place_if_both_reports_have_one() {
        let (cover, costs) = (|title: &str| json!({"title": title, "layout": "cover"}), say("Costs", "The rent has gone up."));
        let found = |old: &[Value], new: &[Value]| { let [old, new] = [old, new].map(|slides| slides.iter().map(|section| serde_json::from_value(section.clone()).unwrap()).collect::<Vec<Section>>()); slides(&old, &new, &[]) };
        let year = cover("The year in our shops");
        assert_eq!(found(&[year.clone(), costs.clone()], &[cover("Our plans for the spring"), costs.clone()]), [Some(0), Some(1)]);
        let (welcome, divider) = (say("Welcome", "Please take a seat."), json!({"title": "The year in our shops", "layout": "section"}));
        assert_eq!(found(&[year.clone(), costs.clone()], &[welcome.clone(), year.clone(), costs.clone()]), [Some(1), Some(2)]);
        assert_eq!(found(&[welcome, year.clone(), costs.clone()], &[year.clone(), costs.clone()]), [None, Some(0), Some(1)]);
        assert_eq!(found(&[year.clone(), costs.clone()], &[divider.clone(), costs.clone()]), [Some(0), Some(1)]);
        assert_eq!(found(&[divider, costs.clone()], &[year, costs]), [Some(0), Some(1)]);
    }

    /// "Problems" belongs to the chapter before it, wherever that stands by now, and the page in front of a chapter to the slide behind it.
    #[test]
    fn a_chapter_keeps_its_slides() {
        let divider = |title: &str| json!({"title": title, "layout": "section"});
        let old = [divider("Kawasaki"), say("Problems", "Eighty parts a month are badly painted."), divider("Hamamatsu"), say("Problems", "Suppliers are late.")];
        let new = [divider("Hamamatsu"), say("Problems", "Nobody answers the phone at night."), divider("Kawasaki"), say("Problems", "The new oven stays cold.")];
        assert_eq!(within(&old, &new), [Some(2), Some(3), Some(0), Some(1)]);
        // A slide with a title of its own does not end a chapter, wherever it stands.
        let oven = say("A new oven", "It is twice as fast.");
        let old = [divider("Kawasaki"), say("Problems", "Eighty parts a month are badly painted."), divider("Hamamatsu"), oven.clone(), say("Problems", "Suppliers are late with the frames.")];
        let new = [divider("Kawasaki"), oven, say("Problems", "Ninety parts a month are badly painted."), divider("Hamamatsu"), say("Problems", "Suppliers are still late with the frames.")];
        assert_eq!(within(&old, &new), [Some(0), Some(2), Some(3), Some(1), Some(4)]);
        // The first exercise stands behind the second lesson now, and the second one is gone.
        let (asking, checking) = (say("Asking", "Say what you need."), say("Checking", "Read the answer twice."));
        let old = [asking.clone(), say("Your turn", "Write a question to the travel desk."), checking.clone(), say("Your turn", "Find the mistake in the list.")];
        assert_eq!(within(&old, &[asking, checking, say("Your turn", "Write a short question to the travel desk.")])[3], None);
        let sites = say("All sites within a year", "The first one starts in April.");
        assert_eq!(within(&[divider("How we go on"), sites.clone()], &[divider("Our next steps"), sites]), [Some(0), Some(1)]);
    }

    /// None of the words of a translated report is known. Its slides are told by their order as long as there is one way only to put them in order, so if one of
    /// several that look alike is gone or new, only a number says which one it is.
    #[test]
    fn a_translated_report_is_told_by_its_order_if_there_is_only_one() {
        let english = [("bees", "A beekeeper explains the hive."), ("salt", "How salt comes out of the sea, 1,280 tons a year."), ("bridges", "An engineer shows how a bridge stands."), ("clocks", "A clockmaker opens an old clock.")];
        let japanese = [("ミツバチの回", "養蜂家が巣箱の中を説明します。"), ("塩の回", "海から塩ができるまで。年に 1,280 トン。"), ("橋の回", "技術者が橋の立ち方を見せます。"), ("時計の回", "職人が古い時計を開けます。")];
        for (old, new, expected) in [
            (&[0, 1, 2, 3][..], &[0, 1, 2, 3][..], vec![Some(0), Some(1), Some(2), Some(3)]),
            (&[0, 1, 2, 3], &[0, 1, 3], vec![Some(0), Some(1), None, None]),
            (&[0, 1, 2, 3], &[1, 2, 3], vec![None, Some(0), Some(1), Some(2)]),
            (&[0, 2, 3], &[0, 3], vec![None, None, None]),
            (&[0, 2], &[0, 2, 3], vec![None, None]),
        ] {
            let old: Vec<_> = old.iter().map(|at| say(&format!("Episode about {}", english[*at].0), english[*at].1)).collect();
            let new: Vec<_> = new.iter().map(|at| say(japanese[*at].0, japanese[*at].1)).collect();
            assert_eq!(within(&old, &new), expected, "{new:?}");
        }
    }

    /// A language with the same letters is known by its small words.
    #[test]
    fn a_translation_into_a_language_with_the_same_letters_is_known() {
        let english = [
            say("Rooms", "The rooms of the old house are open to all who come by."), say("Garden", "There is a pond in the garden, and it is as old as the house."), say("Kitchen", "We cook for 1,284 guests a year, at noon and in the evening."),
        ];
        let [rooms, garden, kitchen] = [
            say("Les chambres", "Les chambres de la vieille maison sont ouvertes à tous."), say("Le jardin", "Il y a un étang dans le jardin, et il est aussi vieux que la maison."), say("La cuisine", "On fait la cuisine pour 1.284 hôtes par an, à midi et le soir."),
        ];
        // The texts of this one are not as long as those of the other slides, so it is none of them.
        let prices = say("Le prix des places pour les groupes et pour les écoles de la ville et des villages", "On paie à la porte.");
        for (new, expected) in [
            (vec![rooms.clone(), garden, kitchen.clone()], [Some(0), Some(1), Some(2)]), (vec![rooms.clone(), prices, kitchen.clone()], [None, None, Some(2)]),
            // The number says which one the kitchen is, so no other slide can be that one.
            (vec![kitchen, rooms], [None, None, Some(0)]),
        ] { assert_eq!(within(&english, &new), expected, "{new:?}"); }
    }

    /// The texts of a short report can be of kanji alone, and the names of products can be most of them by now. Nobody has translated it for that, so the order of the
    /// slides says nothing.
    #[test]
    fn a_report_with_other_letters_need_not_be_a_translation() {
        let month = [
            figures("生産実績", [["生産量", "4,120"], ["稼働率", "87%"], ["不良率", "0.8%"]]), cards("設備故障", &[["冷却装置", "三日間停止"], ["搬送機", "部品交換済"], ["計量器", "校正実施"]]),
            figures("安全成績", [["無災害日数", "212"], ["救急処置", "2"], ["通報", "0"]]),
        ];
        let next = [
            figures("生産は増えた", [["生産量", "4,300"], ["稼働率", "89%"], ["不良率", "0.7%"]]), figures("事故のない日が続いた", [["無災害日数", "243"], ["救急処置", "1"], ["通報", "0"]]),
            cards("新しい食堂", &[["座席", "百二十席に増設"], ["献立", "三種類から選ぶ"], ["支払", "社員証をかざす"]]),
        ];
        assert_eq!(within(&month, &next), [Some(0), None, Some(1)]);
        assert_eq!(within(&next, &month), [Some(0), Some(2), None]);
        let products = [["Copilot Studio", "Agents", "200"], ["Power Automate", "Workflows", "15"], ["Microsoft Fabric", "Reports", "262"], ["Azure AI Search", "Index", "75"]];
        let used = |title: &str, count: usize| cards(title, &products[..count].iter().map(|[name, use_, _]| [*name, *use_]).collect::<Vec<_>>());
        let prices = |title: &str, count: usize| { let mut rows = vec![json!(["製品", "月額"])]; rows.extend(products[..count].iter().map(|[name, _, price]| json!([name, price]))); json!({"title": title, "layout": "table", "rows": rows}) };
        let few = [used("使う製品", 2), prices("費用", 2), say("総務の質問に答える", "備品の貸し出しを案内します。")];
        let more = [used("製品", 4), prices("月ごとの費用", 4), say("研修を月に二回開く", "初心者から参加できます。")];
        assert_eq!(within(&few, &more), [Some(0), Some(1), None]);
        assert_eq!(within(&more, &few), [Some(0), Some(1), None]);
    }

    /// Short texts have few small words, and one in eight can be all that two of them have in common in one language. The order of the slides says nothing then.
    #[test]
    fn a_report_about_something_else_is_no_translation() {
        let house = [
            say("Rooms", "The rooms of the old house are open to all who come by."), say("Garden", "There is a pond in the garden, and it is as old as the house."), say("Kitchen", "We cook for 1,284 guests a year, at noon and in the evening."),
        ];
        let buses = [
            say("Tickets", "Tickets cost less from May on, so that more people take the bus."), say("Drivers", "Every driver has two free days after each week with night tours."), say("Stops", "New roofs keep passengers dry while they wait, and lamps make stops safer."),
        ];
        for (old, new) in [(&house, &buses), (&buses, &house)] { assert_eq!(within(old, new), [None, None, None]); }
    }

    /// An agenda says what the other slides say.
    #[test]
    fn an_agenda_is_only_taken_for_an_agenda() {
        let agenda = json!({"title": "What we talk about", "layout": "agenda", "items": [{"label": "Sales"}, {"label": "Staff"}]});
        assert_eq!(within(std::slice::from_ref(&agenda), &[cards("What we talked about", &[["Sales", "They grew."], ["Staff", "Two are new."]])]), [None]);
        assert_eq!(within(std::slice::from_ref(&agenda), &[say("Welcome", "Good morning."), json!({"title": "Today", "layout": "agenda", "items": [{"label": "Rooms"}, {"label": "Lunch"}]})]), [Some(1)]);
        // A list with the title and the names of the agenda is what the agenda was, whatever else is an agenda by now, and the other way round.
        let list = |title: &str, layout: &str, names: [&str; 3]| json!({"title": title, "layout": layout, "items": names.map(|name| json!({"label": name}))});
        let (rules, today, cost) = (["Lock the door", "Close the windows", "Take the key"], ["Rules", "Prices", "Questions"], say("What it costs", "The new locks cost 1,280 euros."));
        let [one, both, turned] = [vec![list("Three rules", "agenda", rules), cost.clone()], vec![list("Today", "agenda", today), list("Three rules", "columns", rules), cost.clone()], vec![list("Today", "columns", today), list("Three rules", "agenda", rules), cost]];
        for (old, new, expected) in [(&one, &both, &[Some(1), Some(2)][..]), (&both, &one, &[None, Some(0), Some(1)]), (&both, &turned, &[Some(0), Some(1), Some(2)])] { assert_eq!(within(old, new), expected, "{new:?}"); }
    }

    #[test]
    fn words_are_told_from_periods_and_numbers() {
        let found = |text: &str| words(text).into_iter().map(|word| match word { Word::Telling(word) => word, Word::Other(word) => format!("({word})"), Word::Period(name) => format!("[{name}]") }).collect::<Vec<_>>().join(" ");
        for (text, expected) in [
            ("The visitors of 2026", "(the) visitor (of) [2026]"), ("Visitor and VISITORS, AI", "visitor (and) visitor ai"), ("Three shops in May", "[three] shop (in) [may]"), ("ＡＩ の使い方", "ai (の) 使 (い) 方"),
            ("40 件の申請", "[40 件] (の) 申 請"), ("売上 410 百万円", "売 上 [410 百万円]"), ("Up 98 %", "(up) [98 %]"), ("店舗は 12% 増", "店 舗 (は) [12%] 増"), ("二人で三回", "[二人] (で) [三回]"), ("一覧", "一 覧"), ("上半期と第2四半期", "[上半期] (と) [第2] [四半期]"), ("第二四半期", "[第二四半期]"), ("第 2 四半期", "[第2] [四半期]"), ("第四季度", "[第四] 季 度"), ("午前と午後", "[午前] (と) [午後]"), ("月曜の会議", "[月曜] (の) 会 議"), ("春の新人", "[春] (の) 新 人"),
        ] { assert_eq!(found(text), expected, "{text}"); }
        for (title, expected) in [
            ("Coast: a good summer", "coast"), ("Coast – a good summer", "coast"), ("Twenty-one shops", ""), ("駅前店 前年を上回る", "駅 前 店"), ("駅前店は前年を上回る", "駅 前 店"), ("私が見た店は遠い", ""), ("A good summer", ""), ("第 2 四半期の売上", ""), ("AI の使い方", ""), ("응용화학과 안내", ""),
        ] { assert_eq!(lead(title), expected, "{title}"); }
        for (title, expected) in [("売上は計画を上回りました", "上 売"), ("雨が続く", ""), ("計画を売上が上回る", ""), ("9월 매출은 목표의 103%", "매 출"), ("A good summer", "")] { assert_eq!(topic(title).into_iter().collect::<Vec<_>>().join(" "), expected, "{title}"); }
        for (title, expected) in [("小児科の病床は空いている", Some(("児 小 科", " 病 床"))), ("東京への便", Some(("京 東", "へ 便"))), ("東京からの便", Some(("京 東", "ら 便"))), ("病床は小児科の隣", None), ("The beds", None)] {
            assert_eq!(owner(title).map(|(owner, owned)| (owner.into_iter().collect::<Vec<_>>().join(" "), owned)), expected.map(|(owner, owned): (&str, &str)| (owner.to_owned(), owned.to_owned())), "{title}");
        }
    }
}
