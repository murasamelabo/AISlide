//! Line breaks for display text: titles, the subtitles of cover and section slides, statements and closing messages.
//!
//! A text engine fills one line and goes on with the next. At display size that leaves "…刷新計 / 画", or one short word alone on the last
//! line. `arrange` chooses the breaks instead: where a reader would pause, with lines of about the same length, never inside a katakana
//! word and never between a digit and its unit.
//!
//! There is no dictionary behind it. It goes by the script of the characters on both sides, by particles and by the usual prefixes and
//! suffixes, so an unusual kanji compound can be divided at a place its author would not choose. An author's own line breaks always win.
use crate::Result;

/// Part of the frame that a line may fill. PowerPoint measures a little differently, and a line that it breaks again looks worse than none.
pub(crate) const SLACK: f64 = 0.94;
/// The same for full-width characters. In nearly every font each of them is as wide as the text is high, so nothing measures them differently, and in
/// a narrow column the difference is one character of seven.
const EXACT: f64 = 0.995;
/// How much uneven lines cost, against the cost of a break at a poor place.
const EVENNESS: f64 = 24.0;
/// What a line more than necessary costs: only a break inside a word is worse.
const EXTRA_LINE: f64 = 6.0;
/// A place that is broken only when nothing else fits.
const POOR: f64 = 30.0;
/// The middle of a word that is longer than a line. A line more, or one with only half a word on it, reads better: "題名 / だけでなく、".
const TORN: f64 = 60.0;
/// From this cost on a break disturbs the reader more than smaller type does. A compound ("二酸化 / 炭素") costs more than that.
pub(crate) const UNSOUND: f64 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class { Kanji, Hiragana, Katakana, Digit, Word, Space, Open, Close }
use Class::{Close, Digit, Hiragana, Kanji, Katakana, Open, Space, Word};

pub(crate) fn class(character: char) -> Class {
    match character {
        ' ' | '\t' | '\u{3000}' => Space,
        '0'..='9' | '\u{ff10}'..='\u{ff19}' => Digit,
        '(' | '[' | '{' | '「' | '『' | '（' | '【' | '〔' | '［' | '｛' | '〈' | '《' | '“' | '‘' => Open,
        ')' | ']' | '}' | '」' | '』' | '）' | '】' | '〕' | '］' | '｝' | '〉' | '》' | '”' | '’' | '、' | '。' | '，' | '．' | '！' | '？' | '：' | '；' | '・' | '…' | '‥' | '％' | '℃' | '〜' | '～' => Close,
        // The small ke and ka of "三ヶ月" stand between kanji and count as one.
        'ヶ' | 'ヵ' | '々' | '〆' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}' => Kanji,
        '\u{3041}'..='\u{309f}' => Hiragana,
        '\u{30a0}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9f}' => Katakana,
        _ => Word,
    }
}

fn east_asian(class: Class) -> bool { matches!(class, Kanji | Hiragana | Katakana) }

/// Whether a character fills a square in nearly every font: kanji, kana and the signs that go with them.
fn square(character: char) -> bool {
    matches!(character, '\u{2e80}'..='\u{a4cf}' | '\u{f900}'..='\u{faff}' | '\u{ff01}'..='\u{ff60}' | '\u{ffe0}'..='\u{ffe6}' | '\u{20000}'..='\u{323af}')
}

/// Whether a character is a mark on the one before it: an accent, a voicing mark, or what chooses the shape of a kanji or the color of an emoji.
pub(crate) fn mark(character: char) -> bool {
    matches!(character, '\u{300}'..='\u{36f}' | '\u{200d}' | '\u{20d0}'..='\u{20ff}' | '\u{3099}' | '\u{309a}' | '\u{fe00}'..='\u{fe0f}' | '\u{ff9e}' | '\u{ff9f}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0100}'..='\u{e01ef}')
}

/// Signs that belong to what stands before them, besides those that no text engine begins a line with.
const BEHIND: &str = "/／|｜~‐‑‒–″′²³®™";
/// What goes on with a sentence behind the "！" of somebody who is quoted.
const QUOTING: [&str; 10] = ["という", "といっ", "といい", "との", "と言", "と思", "と感", "と聞", "と答", "と考"];

/// What a piece of text, `width` wide, may take of a line that is filled up to `EXACT`: a little more than that for each character that is no square.
fn taken(text: &str, width: f64, measure: &dyn Fn(&str) -> Result<f64>) -> Result<f64> {
    if text.chars().all(square) { return Ok(width); }
    let open: String = text.chars().filter(|character| !square(*character)).collect();
    Ok(width + if open.len() == text.len() { width } else { measure(&open)? } * (EXACT / SLACK - 1.0))
}

/// Units that stay with the digits before them, longer ones first.
const UNITS: [&str; 62] = ["四半期", "か年度", "年度", "年間", "か月", "ヶ月", "カ月", "ヵ月", "箇月", "か年", "か所", "ヶ所", "カ所", "箇所", "か国", "ヶ国", "カ国", "時間", "週間", "日間", "分間", "段階", "拠点", "項目", "種類", "世代", "万円", "億円", "兆円", "千円", "万人", "千人", "万件", "千件", "年", "月", "日", "時", "分", "秒", "週", "件", "社", "名", "人", "倍", "円", "万", "億", "兆", "割", "本", "章", "部", "回", "位", "台", "点", "個", "期", "号", "つ"];
/// Kanji that count, as in "四か月" and "数か所".
const NUMERALS: &str = "一二三四五六七八九十百千数何";
/// Kanji that open a word of three characters ("新製品") and belong to a katakana word or a number behind them ("第2").
const PREFIXES: &str = "新旧再各非未超最全総副準大小高低多無不諸両他本当同次現初第約計対脱反元";
/// Kanji that close a word of three characters ("事業部"), or follow a katakana word or an abbreviation.
const SUFFIXES: &str = "化的性者部課室系型式用後前時中内外上下間別法力率量費額値数書品店社局省庁県市区町村国人名期版案点面等毎群層網機器車員家館場所";
/// Kanji that close such a word even in the middle of a long compound.
const STRONG_SUFFIXES: &str = "化的性者率式型系";
/// Hiragana behind a noun that are no ending of a verb: particles, "だ", "する" and what begins another word.
const BEHIND_NOUNS: &str = "はがをにでともへやのなだあそどひふ";
const WORDS_BEHIND_NOUNS: [&str; 34] = ["から", "かど", "かも", "まで", "より", "しか", "して", "した", "しま", "しな", "しや", "しつ", "しよ", "する", "すれ", "すべ", "され", "させ", "さん", "さま", "せず", "せよ", "ほど", "ばかり", "くらい", "ぐらい", "ごと", "ずつ", "こそ", "さえ", "すら", "たち", "らしい", "らしく"];
/// Hiragana words that open a phrase, so that a line may begin with them.
const OPENERS: [&str; 24] = ["および", "または", "ならびに", "あるいは", "もしくは", "まとめ", "ふりかえり", "これから", "これまで", "この", "その", "すべて", "つくる", "つなぐ", "つながる", "はじめ", "なぜ", "どう", "いつ", "わたし", "みんな", "もっと", "ともに", "ありがとう"];
/// Polite verbs in kana, and what is asked with them. Each is a phrase of its own: "ご不明な点が / ありましたら", "必要 / ありません".
const POLITE: [&str; 5] = ["ありま", "できま", "いたしま", "ございま", "いかが"];
/// Verbs that follow another one in "て": "保存して / おくと", "届いて / いない".
const HELPERS: [&str; 24] = ["いる", "いな", "いた", "いま", "いて", "いれ", "いく", "いき", "ある", "あり", "おく", "おき", "おけ", "おり", "みる", "みて", "みた", "みま", "くる", "きた", "きま", "くれ", "しま", "ほし"];
/// Kanji whose adjective ends in a single い ("高い品質"). Behind other kanji that kana holds a compound together ("問い合わせ").
const ADJECTIVES: &str = "高低良悪強弱長短深浅広狭早速遅近遠多少重軽若古安太細薄厚熱寒暑白黒赤青丸甘辛硬堅濃淡暗無";
/// Kanji that make one expression with the particle に before them ("に向けた", "に関する").
const AFTER_NI: &str = "向関対伴基応沿際従比限代先";
/// Words of more than one kana that end a phrase.
const ENDINGS: [&str; 14] = ["だけ", "など", "ほど", "ため", "とき", "のみ", "こそ", "ながら", "のうち", "るたび", "ずつ", "から", "より", "ばかり"];
/// Words that point to the noun behind them, as "the" does.
const POINTERS: [&str; 8] = ["この", "その", "あの", "どの", "こんな", "そんな", "あんな", "どんな"];
/// Kanji of the second verb in a word of two verbs whose first one is written in kana ("たどり着く", "やり直す").
const SECOND_VERBS: &str = "着合込出上下返戻入続直切取付替組換分立抜落回掛持始過越消残加重寄張絞詰違継扱除";
/// English words that belong to the noun behind them.
const DETERMINERS: [&str; 13] = ["a", "an", "the", "its", "our", "your", "their", "my", "his", "her", "this", "these", "no"];
/// Other English words that lean on the next one.
const LEANING: [&str; 34] = ["of", "to", "in", "for", "and", "or", "with", "by", "on", "at", "from", "as", "is", "are", "was", "be", "that", "than", "into", "per", "vs", "not", "i", "we", "you", "they", "it", "who", "which", "what", "how", "can", "will", "but"];
/// English words that open a phrase, so that a line may well begin with them.
const PHRASES: [&str; 29] = ["of", "to", "in", "for", "and", "or", "with", "without", "by", "on", "at", "from", "as", "than", "into", "but", "that", "who", "which", "where", "when", "while", "because", "between", "through", "across", "after", "before", "during"];

/// A stretch of text that stays together, and what it costs to go to the next line after it.
#[derive(Clone, Copy, Debug)]
struct Piece { start: usize, end: usize, cost: f64 }

/// A text by its characters, each with the marks on it. `offsets` says where they begin in `source`, and at last where it ends.
struct Text { source: Vec<char>, offsets: Vec<usize>, characters: Vec<char>, classes: Vec<Class>, east_asian: bool }

impl Text {
    fn new(text: &str) -> Self {
        let source: Vec<char> = text.chars().collect();
        let mut offsets: Vec<usize> = (0..source.len()).filter(|at| *at == 0 || !mark(source[*at])).collect();
        let characters: Vec<char> = offsets.iter().map(|at| source[*at]).collect();
        offsets.push(source.len());
        let mut classes: Vec<Class> = characters.iter().map(|character| class(*character)).collect();
        // A long vowel belongs to the kana before it: "らーめん".
        for at in 1..classes.len() { if characters[at] == 'ー' && classes[at - 1] == Hiragana { classes[at] = Hiragana; } }
        let east_asian = classes.iter().any(|class| east_asian(*class));
        Self { source, offsets, characters, classes, east_asian }
    }

    fn slice(&self, start: usize, end: usize) -> String { self.source[self.offsets[start]..self.offsets[end]].iter().collect() }
    fn starts(&self, at: usize, word: &str) -> bool { word.chars().enumerate().all(|(offset, character)| self.characters.get(at + offset) == Some(&character)) }

    /// The run of one class around a character.
    fn run(&self, at: usize) -> (usize, usize) {
        let class = self.classes[at];
        let start = (0..at).rev().take_while(|index| self.classes[*index] == class).last().unwrap_or(at);
        let end = (at..self.classes.len()).take_while(|index| self.classes[*index] == class).last().map_or(at, |index| index + 1);
        (start, end)
    }

    /// Whether the last kanji of a run begins a verb of its own, as in "部門立ち上げ" and "利用者向け". One of two kanji ("業務見直し") leaves none
    /// alone, and neither does a word of three with a particle or "する" behind it: "担当者から", "具体的な", "自動化する".
    fn stem(&self, start: usize, end: usize) -> bool {
        if end - start < 3 || self.classes.get(end) != Some(&Hiragana) || STRONG_SUFFIXES.contains(self.characters[end - 1]) { return false; }
        let next = self.characters[end];
        let asked = next == 'か' && self.classes.get(end + 1) != Some(&Hiragana);
        if asked || BEHIND_NOUNS.contains(next) || WORDS_BEHIND_NOUNS.iter().any(|word| self.starts(end, word)) { return false; }
        if self.characters[end - 1] == '向' && next == 'け' { return true; }
        let mut at = start;
        while end - at > 2 { at += if end - at > 3 && STRONG_SUFFIXES.contains(self.characters[at + 2]) { 3 } else { 2 }; }
        end - at == 1
    }

    /// Words of a kanji run as a rule: two characters each, three with a prefix or a suffix. Returns the cost of a break before `at`.
    fn inside_kanji(&self, at: usize) -> f64 {
        let (mut start, mut end) = self.run(at);
        // Digits take their unit out of the run, and a katakana word or an abbreviation its suffix.
        let attached = self.attached(start, end);
        if self.stem(start, end) { end -= 1; }
        if at == end { return 7.0; }
        start += attached;
        if at == start { return if start > 0 && self.classes[start - 1] == Kanji { 2.0 } else { POOR }; }
        if at < start { return POOR; }
        while start < end {
            let rest = end - start;
            let suffixed = rest > 3 && STRONG_SUFFIXES.contains(self.characters[start + 2]);
            let prefixed = rest > 3 && rest % 2 == 1 && !SUFFIXES.contains(self.characters[end - 1]) && PREFIXES.contains(self.characters[start]);
            // "小規模" and its siblings are one word in front of any other: "小規模事業者", "中規模店舗".
            let sized = rest > 3 && self.starts(start + 1, "規模") && "大中小同".contains(self.characters[start]);
            // Nobody leaves the last kanji of "利用者数" or "自動化後" alone.
            let length = if rest <= 3 || rest == 4 && suffixed { rest } else if suffixed || prefixed || sized { 3 } else { 2 };
            start += length;
            if start == at { return if suffixed { 14.0 } else { 16.0 }; }
            if start > at { break; }
        }
        POOR
    }

    /// Characters at the start of a kanji run that belong to what stands before it: the unit of a number, or a suffix.
    fn attached(&self, start: usize, end: usize) -> usize {
        let Some(before) = start.checked_sub(1).map(|index| self.classes[index]) else { return 0; };
        let words = end - start - usize::from(self.stem(start, end));
        match before {
            Digit => UNITS.iter().find(|unit| self.starts(start, unit)).map_or(0, |unit| unit.chars().count()).min(end - start),
            Hiragana if start > 1 && (self.classes[start - 2] == Digit || NUMERALS.contains(self.characters[start - 2])) && matches!(self.characters[start - 1], 'か') => 1,
            Katakana | Word if words % 2 == 1 && SUFFIXES.contains(self.characters[start]) => 1,
            _ => 0,
        }
    }

    /// Whether the kanji before `at` opens the word that follows, as in "新システム" or "第2".
    fn prefixed(&self, at: usize) -> bool {
        let (start, end) = self.run(at - 1);
        let alone = (end - start - self.attached(start, end)) % 2 == 1;
        let era = self.classes[at] == Digit && ["令和", "平成", "昭和", "西暦"].iter().any(|era| at >= 2 && self.starts(at - 2, era));
        era || alone && PREFIXES.contains(self.characters[at - 1])
    }

    /// Cost of a break after a word of more than one kana that ends a phrase, or that leans on the noun behind it.
    fn after_word(&self, start: usize, at: usize) -> Option<f64> {
        let before = |word: &str| at.checked_sub(word.chars().count()).filter(|from| *from >= start && self.starts(*from, word));
        if ENDINGS.iter().any(|word| before(word).is_some()) { return Some(2.0); }
        // "ほどの" and "などの" end in the same kana.
        POINTERS.iter().filter_map(|word| before(word)).any(|from| from == start || "はがをにでともへや".contains(self.characters[from - 1])).then_some(8.0)
    }

    /// An adverb of four kana ("はっきり"), or one of the few others with the ending of a verb.
    fn adverb(&self, start: usize, at: usize) -> bool {
        let word = |from: usize| at - start >= from && self.characters[at - 1] == 'り';
        word(4) && self.characters[at - 3] == 'っ' && self.characters[at - 4] != 'ひ' || word(3) && ["かなり", "あまり", "やはり", "つまり"].iter().any(|word| self.starts(at - 3, word))
    }

    /// Whether the kana before `at` and the kanji behind it are one word of two verbs, which nobody divides: "たどり着く", "やり直す", "ひも付け".
    fn twofold(&self, start: usize, at: usize) -> bool {
        let verb = at - start > 1 && self.classes[at] == Kanji && self.classes.get(at + 1) == Some(&Hiragana);
        verb && (SECOND_VERBS.contains(self.characters[at]) && "りきちびみぎけげせべめれえね".contains(self.characters[at - 1]) && !self.adverb(start, at)
            || self.starts(at - 2, "ひも") && self.characters[at] == '付')
    }

    /// Cost of a break where a hiragana run ends before a word of another script.
    fn after_hiragana(&self, at: usize) -> Option<f64> {
        let (start, _) = self.run(at - 1);
        let next = self.characters[at];
        let last = self.characters[at - 1];
        let kanji = self.classes[at] == Kanji;
        // The prefix of a polite word, "お願い".
        if kanji && matches!(last, 'お' | 'ご') { return None; }
        if kanji && self.attached(at, self.run(at).1) > 0 { return None; }
        // "見える化", "進め方".
        let following = self.characters.get(at + 1).copied().unwrap_or(' ');
        if matches!(next, '化' | '的' | '性') || next == '方' && !"法向針式策面角位程言".contains(following) { return Some(POOR); }
        if last == 'に' && AFTER_NI.contains(next) && self.classes.get(at + 1).is_some_and(|class| *class == Hiragana) { return Some(10.0); }
        if let Some(cost) = self.after_word(start, at) {
            // "より良い" and its siblings are not "than".
            return Some(if last == 'り' && ADJECTIVES.contains(next) { 8.0 } else { cost });
        }
        if self.twofold(start, at) { return Some(POOR); }
        let single = at - start == 1;
        let after_kanji = start > 0 && self.classes[start - 1] == Kanji;
        // The second kana of "取り組み", before another word of two kanji.
        let noun = || start > 2 && self.classes[start - 2] == Hiragana && self.classes[start - 3] == Kanji && kanji && self.run(at).1 - at > 1;
        Some(match last {
            'は' => 1.0,
            'を' | 'が' | 'に' | 'で' | 'へ' | 'と' | 'も' | 'や' | 'か' => 1.5,
            'の' | 'な' | 'て' => 3.0,
            // Adverbs: "はっきり", "そのまま".
            'り' if self.adverb(start, at) => 4.0,
            'ま' if !single && self.characters[at - 2] == 'ま' => 4.0,
            // The ending of a verb or an adjective in front of its noun.
            'る' | 'く' | 'す' | 'つ' | 'ぬ' | 'ぶ' | 'む' | 'ぐ' | 'う' | 'た' | 'だ' => 4.0,
            'い' if !single || start > 0 && ADJECTIVES.contains(self.characters[start - 1]) => 4.0,
            // A condition: "あれば".
            'ば' if !single && "えけせてねべめれげ".contains(self.characters[at - 2]) => 3.0,
            'し' if single && after_kanji => 8.0,
            // A kana between two kanji that is no particle holds a compound together: "取り組み".
            _ if single && after_kanji => if noun() { 9.0 } else { POOR },
            _ => 8.0,
        })
    }

    /// Cost of a break between two hiragana.
    fn inside_hiragana(&self, at: usize) -> Option<f64> {
        let (start, end) = self.run(at);
        let (last, next) = (self.characters[at - 1], self.characters[at]);
        let kanji_follows = self.classes.get(end) == Some(&Kanji);
        if "ぁぃぅぇぉっゃゅょゎん".contains(next) { return None; }
        let particle = "をはがにでとものへや".contains(last);
        if kanji_follows && at + 1 == end && matches!(next, 'お' | 'ご') { return self.after_word(start, at).or_else(|| self.after_particle(last)); }
        if last == 'か' && self.starts(at, "どうか") { return None; }
        if let Some(cost) = self.phrase(start, at) { return Some(cost); }
        if OPENERS.iter().any(|word| self.starts(at, word)) { return Some(if particle { 4.0 } else { 8.0 }); }
        // "可能に / なります", but "かさなります" is one verb.
        if POLITE.iter().any(|word| self.starts(at, word)) || "にとくは".contains(last) && self.starts(at, "なりま") { return Some(if particle { 5.0 } else { 8.0 }); }
        if OPENERS[..5].iter().any(|word| at >= start + word.chars().count() && self.starts(at - word.chars().count(), word)) { return Some(2.0); }
        if last == 'を' && end - at >= 2 { return Some(2.0); }
        // A particle right after a noun, in front of a longer word in hiragana, unless the two make one expression ("について", "である").
        let noun = at - start == 1 && start > 0 && matches!(self.classes[start - 1], Kanji | Katakana | Word | Digit);
        let joined = match last {
            'に' => "よつおともはてなす", 'と' => "しともはのない", 'で' => "あきはのもす", 'の' => "でにはがみよち", 'が' => "あなで", 'は' => "なあ", 'も' => "のし", 'へ' => "のと", _ => "",
        };
        (particle && noun && end - at >= 3 && !joined.contains(next)).then_some(7.0)
    }

    /// Cost of a break in front of a word of hiragana that goes with the verb before it, or behind a condition: "できる / ようにする", "用意する /
    /// ことが", "確認して / ください", "決めなければ / ならない".
    fn phrase(&self, start: usize, at: usize) -> Option<f64> {
        let last = self.characters[at - 1];
        let before = if at >= start + 2 { self.characters[at - 2] } else { ' ' };
        let starts = |words: &[&str]| words.iter().any(|word| self.starts(at, word));
        let verb = "るうくすつぬぶむぐただ".contains(last) || last == 'い' && before == 'な';
        if last == 'ば' && "えけせてねべめれげ".contains(before) && !self.starts(at, "かり") { return Some(4.0); }
        let begins = verb && starts(&["ように", "ような", "ようだ", "ようで", "こと", "かどうか"]) || "てで".contains(last) && self.starts(at, "もら") || starts(&["くださ", "いただ"]);
        // "読んで / いる", but never "部門で / ある".
        let helps = (last == 'て' || last == 'で' && "んい".contains(before)) && starts(&HELPERS);
        if begins { Some(7.0) } else { helps.then_some(9.0) }
    }

    fn after_particle(&self, last: char) -> Option<f64> { Some(match last { 'の' | 'な' | 'て' => 3.0, 'は' => 1.0, 'を' | 'が' | 'に' | 'で' | 'へ' | 'と' | 'も' | 'や' => 1.5, _ => 8.0 }) }

    /// Whether a character belongs to the one before it, so that no line begins with it. A point in front of a letter begins a name (".NET"), and a
    /// hyphen in front of a digit a number.
    fn bound(&self, at: usize) -> bool {
        let following = self.characters.get(at + 1).copied().unwrap_or(' ');
        match self.characters[at] {
            '.' => !following.is_ascii_alphanumeric(),
            '-' => !following.is_numeric(),
            sign => crate::parts::lines::NEVER_FIRST.contains(sign) || BEHIND.contains(sign),
        }
    }

    /// Cost of a break behind a sign of half width in Japanese text, where it ends a sentence, a heading or a clause as one of full width does. The
    /// one in "Yahoo!ニュース" is part of a name.
    fn after_sign(&self, before: usize, at: usize) -> Option<f64> {
        let shown = east_asian(self.classes[at]) || self.classes[at] == Open || before > 0 && east_asian(self.classes[before - 1]) && self.characters[at].is_alphanumeric();
        match self.characters[before] {
            '!' | '?' if shown && !self.named(before) => Some(self.after_sentence(at)),
            ':' | ';' if shown => Some(-2.0),
            ',' if shown => Some(1.0),
            '%' if matches!(self.classes[at], Kanji | Katakana) => Some(14.0),
            _ => None,
        }
    }

    /// Whether a sign stands behind a Latin letter, as in the name of a product.
    fn named(&self, at: usize) -> bool { at > 0 && self.characters[at - 1].is_ascii_alphabetic() }

    /// The end of a sentence or of a heading is where a reader pauses longest.
    fn after_sentence(&self, at: usize) -> f64 { if QUOTING.iter().any(|word| self.starts(at, word)) { 8.0 } else { -2.0 } }

    /// Cost of a break between two characters that are not spaces, as if nothing stood between them; `None` where no break belongs.
    fn cost(&self, before: usize, at: usize) -> Option<f64> {
        let (last, next) = (self.characters[before], self.characters[at]);
        if self.bound(at) { return None; }
        // The two halves of a long dash stay together.
        if matches!(last, '\u{2014}' | '\u{2015}' | '\u{2500}') { return (last != next).then_some(1.0); }
        if let Some(cost) = self.after_sign(before, at) { return Some(cost); }
        match (self.classes[before], self.classes[at]) {
            (_, Close) | (Open, _) => None,
            (Close, following) => match last {
                '！' | '？' if self.named(before) => (following != Hiragana).then_some(6.0),
                '！' | '？' => Some(self.after_sentence(at)),
                '。' | '：' | '；' => Some(-2.0),
                '、' | '，' => Some(1.0),
                '…' | '‥' => Some(2.0),
                '・' => Some(3.0),
                // A range ("4月〜6月") stays together, and so does a number with its percent sign and what counts it.
                '〜' | '～' => None,
                _ if following == Hiragana => None,
                '％' | '℃' => Some(14.0),
                _ if following == Close => None,
                _ => Some(2.0),
            },
            (_, Open) => Some(1.0),
            (Kanji, Kanji) => Some(self.inside_kanji(at)),
            (Hiragana, Hiragana) => self.inside_hiragana(at),
            (Hiragana, _) => self.after_hiragana(at),
            (Digit, Kanji) | (Digit, Katakana) => Some(if self.classes[at] == Kanji && !UNITS.iter().any(|unit| self.starts(at, unit)) { POOR } else { return None; }),
            // Particles and endings belong to the word before them.
            (previous, Hiragana) => {
                let polite = matches!(next, 'お' | 'ご') && self.classes.get(at + 1) == Some(&Kanji);
                // "ご利用 / いただけます", "ご確認 / ください", "必要 / ありません".
                let asked = previous == Kanji && ["くださ", "いただ"].iter().chain(&POLITE).any(|word| self.starts(at, word));
                if previous == Digit { None } else if polite { Some(5.0) } else if asked { Some(8.0) } else { OPENERS.iter().any(|word| self.starts(at, word)).then_some(4.0) }
            }
            (Katakana, Katakana) => None,
            (Kanji, Katakana) => if self.prefixed(at) { None } else { Some(6.0) },
            // "生成AI" is one word to its readers, more than "AI活用".
            (Kanji, Word) => if self.prefixed(at) { None } else { Some(9.0) },
            (Kanji, Digit) => if self.prefixed(at) { None } else if self.dated(at) { Some(12.0) } else { Some(6.0) },
            (Katakana, Digit) => Some(12.0),
            (Katakana | Word, Kanji) => if self.attached(at, self.run(at).1) > 0 { None } else { Some(6.0) },
            (Katakana, Word) | (Word, Katakana) => Some(6.0),
            // A compound with a hyphen or a slash is divided behind it before a word is.
            (Word, Word | Digit) if matches!(last, '-' | '/') && before > 0 && self.characters[before - 1].is_alphabetic() && next.is_alphabetic() => Some(12.0),
            _ => None,
        }
    }

    /// Whether a number continues a date, as the 4 in "2027年4月".
    fn dated(&self, at: usize) -> bool { "年月日".contains(self.characters[at - 1]) && at >= 2 && self.classes[at - 2] == Digit }

    /// Cost of a break at the space between two words.
    fn at_space(&self, before: usize, at: usize) -> Option<f64> {
        let (last, next) = (self.classes[before], self.classes[at]);
        let dash = |character: char| matches!(character, '-' | '\u{2013}' | '\u{2014}' | '\u{2015}' | '|' | '/' | '／' | '｜');
        if dash(self.characters[at]) { return Some(8.0); }
        if dash(self.characters[before]) { return Some(0.0); }
        let written = |class| east_asian(class) || matches!(class, Open | Close);
        let tilde = matches!(self.characters[at], '〜' | '～' | '~');
        // As in "100 %" and "Pourquoi ?".
        if !tilde && self.bound(at) { return None; }
        // A gap that somebody put into Japanese text separates its parts; the tilde of a subtitle comes after one.
        if written(last) && (written(next) || tilde) || self.characters[before + 1..at].contains(&'\u{3000}') { return Some(0.0); }
        if last == Close || next == Open { return Some(1.0); }
        if written(last) || written(next) { return self.cost(before, at); }
        let word = |from: usize, to: usize| self.slice(from, to).to_lowercase();
        let start = (0..=before).rev().take_while(|index| self.classes[*index] != Space).last().unwrap_or(before);
        let end = (at..self.classes.len()).take_while(|index| self.classes[*index] != Space).last().map_or(at, |index| index + 1);
        let (left, right) = (word(start, before + 1), word(at, end));
        if left.ends_with([':', ';', '.', '!', '?']) { return Some(-2.0); }
        if left.ends_with(',') { return Some(0.5); }
        let number = |word: &str| word.chars().any(|character| character.is_ascii_digit()) && !word.chars().any(char::is_alphabetic);
        let cost = if DETERMINERS.contains(&left.as_str()) { 5.0 } else if LEANING.contains(&left.as_str()) || number(&left) != number(&right) { 3.0 } else if PHRASES.contains(&right.as_str()) { 0.0 } else { 1.0 };
        // Latin words inside Japanese text are mostly one name ("Azure OpenAI Service").
        Some(if self.east_asian { cost + 7.0 } else { cost })
    }

    fn pieces(&self) -> Vec<Piece> {
        let mut pieces = Vec::new();
        // A space in front of the first word belongs to its line.
        let mut start = 0;
        let Some(mut before) = self.classes.iter().position(|class| *class != Space) else { return pieces; };
        let mut at = before + 1;
        while at < self.classes.len() {
            if self.classes[at] == Space { at += 1; continue; }
            let cost = if at == before + 1 { self.cost(before, at) } else { self.at_space(before, at) };
            if let Some(cost) = cost { pieces.push(Piece { start, end: before + 1, cost }); start = at; }
            before = at; at += 1;
        }
        pieces.push(Piece { start, end: before + 1, cost: 0.0 });
        pieces
    }

    /// The pieces, those of one word together: between them a line ends only where nothing else fits.
    fn words(&self) -> Vec<Vec<Piece>> {
        let mut words: Vec<Vec<Piece>> = Vec::new();
        for piece in self.pieces() {
            match words.last_mut() { Some(word) if word[word.len() - 1].cost >= POOR => word.push(piece), _ => words.push(vec![piece]) }
        }
        words
    }

    /// A word that is longer than a line, in the parts that a text engine may put on different lines. Where the script changes it hurts least, and so
    /// it does behind the particle of a noun, which goes together with a verb in kana otherwise ("点が / ありましたら").
    fn torn(&self, word: Piece) -> Vec<Piece> {
        let mut parts = Vec::new();
        let mut start = word.start;
        for at in word.start + 1..word.end {
            if self.classes[at - 1] == Space || !crate::parts::lines::may_break(self.characters[at - 1], self.characters[at]) { continue; }
            let particle = self.classes[at - 1] == Hiragana && "はがをにでとも".contains(self.characters[at - 1]) && at > word.start + 1 && self.classes[at - 2] != Hiragana;
            parts.push(Piece { start, end: at, cost: if self.classes[at - 1] == self.classes[at] && !particle { TORN } else { POOR } });
            start = at;
        }
        parts.push(Piece { start, ..word });
        parts
    }
}

/// A text in lines, whether each of them ends where a reader would pause, and how many of them end inside a word. One that ends in the middle of
/// kanji or of kana counts twice, because it reads worse than one that ends where the script changes.
pub(crate) struct Lines { pub lines: Vec<String>, pub sound: bool, pub broken: usize }

/// Where a line of `text` may end: the number of characters up to there, and what it costs a reader. A line that ends elsewhere divides a word.
pub(crate) fn pauses(text: &str) -> Vec<(usize, f64)> { let text = Text::new(text); text.pieces().into_iter().map(|piece| (text.offsets[piece.end], piece.cost)).collect() }

/// Lines of `text` for a frame `width` wide. A text that fits on one line stays whole, and one that cannot be arranged in `limit` lines
/// comes back as its author wrote it, for the engine to wrap. `measure` gives the width of a piece of the text.
pub(crate) fn arrange(text: &str, width: f64, limit: usize, measure: &dyn Fn(&str) -> Result<f64>) -> Result<Lines> { set(text, width, limit, false, measure) }

/// The same for the headline of a slide that opens, divides or closes a deck. It has the page for itself, so lines of very different length are seen
/// first: of the places where a reader may pause it takes those that make its lines about equally long. It has as many lines as `arrange` gives it.
pub(crate) fn arrange_evenly(text: &str, width: f64, limit: usize, measure: &dyn Fn(&str) -> Result<f64>) -> Result<Lines> { set(text, width, limit, true, measure) }

fn set(text: &str, width: f64, limit: usize, even: bool, measure: &dyn Fn(&str) -> Result<f64>) -> Result<Lines> {
    let authored: Vec<&str> = text.split('\n').map(|line| line.trim_end_matches('\r')).collect();
    let limit = limit.saturating_sub(authored.len() - 1);
    let mut all = Lines { lines: Vec::new(), sound: true, broken: 0 };
    for line in authored {
        let shown = line.trim_end();
        if line.trim().is_empty() || taken(shown, measure(shown)?, measure)? <= width * EXACT { all.lines.push(line.to_owned()); continue; }
        let part = divide(line, width, limit, even, measure)?.unwrap_or_else(|| Lines { lines: vec![line.to_owned()], sound: false, broken: 0 });
        all.lines.extend(part.lines);
        all.sound &= part.sound;
        all.broken += part.broken;
    }
    Ok(all)
}

fn divide(line: &str, width: f64, limit: usize, even: bool, measure: &dyn Fn(&str) -> Result<f64>) -> Result<Option<Lines>> {
    let room = width * EXACT;
    let text = Text::new(line);
    if limit < 2 { return Ok(None); }
    let widths = |piece: &Piece| -> Result<[f64; 2]> { let words = text.slice(piece.start, piece.end); let wide = measure(&words)?; Ok([wide, taken(&words, wide, measure)?]) };
    let (mut pieces, mut lengths, words) = (Vec::new(), Vec::new(), text.words());
    // One word alone stays as its author wrote it.
    if words.len() < 2 { return Ok(None); }
    for word in words {
        // A word that is longer than a line has to be divided. The other lines still end where a reader pauses.
        let whole = Piece { start: word[0].start, ..word[word.len() - 1] };
        for piece in if widths(&whole)?[1] > room { text.torn(whole) } else { word } { lengths.push(widths(&piece)?); pieces.push(piece); }
    }
    let count = pieces.len();
    if !(2..=200).contains(&count) { return Ok(None); }
    // Width of the text up to the start and up to the end of each piece, and what it may take of a line. Pieces are measured alone and spaces as
    // the difference they make.
    let space = (measure("n n")? - measure("nn")?).max(0.0);
    let wide_space = if text.characters.contains(&'\u{3000}') { (measure("国\u{3000}国")? - measure("国国")?).max(0.0) } else { 0.0 };
    let (mut starts, mut ends, mut reached) = (Vec::with_capacity(count), Vec::with_capacity(count), [0.0; 2]);
    // The space at a break stays at the end of its line. One of full width may need its room there, so that it does not get a line of its own.
    let mut tails = vec![0.0; count];
    for (index, piece) in pieces.iter().enumerate() {
        if index > 0 {
            for character in &text.characters[pieces[index - 1].end..piece.start] {
                let [width, taken] = if *character == '\u{3000}' { [wide_space; 2] } else { [space, space * EXACT / SLACK] };
                if *character == '\u{3000}' { tails[index - 1] += wide_space; }
                reached = [reached[0] + width, reached[1] + taken];
            }
        }
        starts.push(reached);
        reached = [reached[0] + lengths[index][0], reached[1] + lengths[index][1]];
        ends.push(reached);
    }
    let least = (reached[1] / room).ceil().max(2.0) as usize;
    let mut chosen: Option<(f64, Vec<usize>)> = None;
    let mut needed = None;
    for lines in least..=limit.min(count).min(least + 2) {
        if needed.is_some_and(|needed| lines > needed + 1) { break; }
        let Some((cost, breaks)) = balance(&pieces, &starts, &ends, &tails, room, width, lines, false) else { continue; };
        let cost = cost + EXTRA_LINE * (lines - *needed.get_or_insert(lines)) as f64;
        if chosen.as_ref().is_none_or(|(best, _)| cost < *best) { chosen = Some((cost, breaks)); }
    }
    let Some((_, mut breaks)) = chosen else { return Ok(None); };
    let sound = |breaks: &[usize]| breaks.iter().all(|end| pieces[end - 1].cost < UNSOUND);
    if even && sound(&breaks) {
        if let Some((_, other)) = balance(&pieces, &starts, &ends, &tails, room, width, breaks.len(), true).filter(|(_, other)| sound(other)) { breaks = other; }
    }
    let sound = sound(&breaks);
    let broken = breaks.iter().map(|end| pieces[end - 1].cost).map(|cost| usize::from(cost >= POOR) + usize::from(cost >= TORN)).sum();
    let mut parts = Vec::with_capacity(breaks.len());
    let mut first = 0;
    for end in breaks { parts.push(text.slice(pieces[first].start, pieces[end - 1].end)); first = end; }
    // Letters are measured alone above, so kerning may add a little to the whole line.
    for part in &parts {
        let wide = measure(part)?;
        if wide > width || taken(part, wide, measure)? > width * (EXACT + 0.03) { return Ok(None); }
    }
    Ok(Some(Lines { lines: parts, sound, broken }))
}

/// The cheapest way to set the pieces in this many lines: its cost, and for each line the index of the piece after its last one. How uneven the lines
/// are goes by the width of the frame, or by the lines themselves where they have to be `even`: a short title in a wide frame is seen without its frame.
#[allow(clippy::too_many_arguments)]
fn balance(pieces: &[Piece], starts: &[[f64; 2]], ends: &[[f64; 2]], tails: &[f64], room: f64, width: f64, lines: usize, even: bool) -> Option<(f64, Vec<usize>)> {
    let count = pieces.len();
    let average = ends[count - 1][0] / lines as f64;
    let measure = if even { average } else { width };
    let mut best: Vec<Vec<Option<(f64, usize)>>> = vec![vec![None; count + 1]; lines + 1];
    best[0][0] = Some((0.0, 0));
    for line in 1..=lines {
        for end in line..=count {
            // Only the last line ends with the text.
            if (end == count) != (line == lines) { continue; }
            let reach = ends[end - 1][1] + if end < count { tails[end - 1] } else { 0.0 };
            for start in (line - 1..end).rev() {
                if reach - starts[start][1] > room + 1e-9 { break; }
                let length = ends[end - 1][0] - starts[start][0];
                let Some((before, _)) = best[line - 1][start] else { continue; };
                let mut cost = before + EVENNESS * ((length - average) / measure).powi(2);
                if end < count { cost += pieces[end - 1].cost + if even && pieces[end - 1].cost >= UNSOUND { POOR } else { 0.0 }; }
                // A short word alone at the end is what this module is there to avoid.
                else if length < average * 0.4 { cost += 6.0; }
                if best[line][end].is_none_or(|(known, _)| cost < known) { best[line][end] = Some((cost, start)); }
            }
        }
    }
    let (cost, _) = best[lines][count]?;
    let mut breaks = vec![count];
    for line in (2..=lines).rev() { breaks.push(best[line][breaks[breaks.len() - 1]]?.1); }
    breaks.reverse();
    Some((cost, breaks))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Full-width characters one em, all others 0.55 em, so that the tests do not depend on installed fonts.
    fn em(text: &str) -> Result<f64> { Ok(text.chars().map(|character| if character.is_ascii() || ('\u{a0}'..'\u{2010}').contains(&character) { 0.55 } else { 1.0 }).sum()) }

    fn set(text: &str, width: f64, limit: usize) -> Vec<String> { arrange(text, width, limit, &em).unwrap().lines }
    fn lines(text: &str, width: f64) -> String { set(text, width, 4).join(" / ") }

    #[test]
    fn japanese_titles_break_after_particles_and_where_the_script_changes() {
        for (text, width, expected) in [
            ("社内ナレッジ検索基盤の刷新計画", 13.5, "社内ナレッジ検索基盤の / 刷新計画"),
            ("全社ナレッジ検索基盤の刷新と生成AI活用に向けた段階導入の計画", 13.5, "全社ナレッジ検索基盤の / 刷新と生成AI活用に向けた / 段階導入の計画"),
            ("必要な文書に、三十秒でたどり着ける", 13.5, "必要な文書に、 / 三十秒でたどり着ける"),
            ("「誰に聞けばよいか」を探す時間が、いちばん長い", 17.0, "「誰に聞けばよいか」を / 探す時間が、いちばん長い"),
            ("働き方改革の推進と生産性向上に関する施策のご提案", 13.5, "働き方改革の推進と / 生産性向上に関する / 施策のご提案"),
            ("カスタマーサクセス部門立ち上げのご報告とお願い", 13.5, "カスタマーサクセス部門 / 立ち上げのご報告とお願い"),
            ("段階導入の承認をお願いします", 11.0, "段階導入の承認を / お願いします"),
            ("検証結果のまとめと次の一歩", 10.0, "検証結果のまとめと / 次の一歩"),
            ("探す時間が減ったので、その分だけお客様と話せるようになった", 18.0, "探す時間が減ったので、その分だけ / お客様と話せるようになった"),
            ("探し物をしていた時間が、そのままお客さまと話す時間に変わりました。", 23.0, "探し物をしていた時間が、 / そのままお客さまと話す時間に変わりました。"),
        ] {
            assert_eq!(lines(text, width), expected);
        }
    }

    #[test]
    fn the_lines_of_a_headline_are_about_equally_long() {
        let even = |text: &str, width: f64| arrange_evenly(text, width, 4, &em).unwrap().lines.join(" / ");
        for (text, width, usual, expected) in [
            ("社内問い合わせ窓口の見直し", 11.8, "社内問い合わせ窓口の / 見直し", "社内問い合わせ / 窓口の見直し"),
            // Where the lines are even already they stay, and a word stays whole however long it makes its line.
            ("質問した人が、答えを自分で探せるようにする", 14.0, "質問した人が、答えを / 自分で探せるようにする", "質問した人が、答えを / 自分で探せるようにする"),
            ("Renewing internal search for everyone", 19.0, "Renewing internal / search for everyone", "Renewing internal / search for everyone"),
            ("カスタマーサクセスの計画", 11.0, "カスタマーサクセスの / 計画", "カスタマーサクセスの / 計画"),
            ("社内ナレッジ検索", 7.0, "社内ナレッジ / 検索", "社内ナレッジ / 検索"),
        ] {
            assert_eq!((lines(text, width), even(text, width)), (usual.to_owned(), expected.to_owned()));
        }
        // It has no other number of lines than usual, and none that ends inside a word.
        for text in ["全社ナレッジ検索基盤の刷新と生成AI活用に向けた段階導入の計画", "働き方改革の推進と生産性向上に関する施策のご提案", "A phased plan to renew company-wide search with generative AI"] {
            for width in [11.5, 13.5, 16.0, 20.0] {
                let [usual, even] = [arrange(text, width, 4, &em).unwrap(), arrange_evenly(text, width, 4, &em).unwrap()];
                assert_eq!((usual.lines.len(), usual.sound), (even.lines.len(), even.sound), "{text} {width}");
            }
        }
    }

    #[test]
    fn katakana_words_digits_with_units_and_affixes_stay_whole() {
        for (text, width) in [
            ("クラウドマイグレーションプロジェクトの現状報告と課題", 21.0),
            ("2027年度上期における新システムへの移行計画と体制", 10.0),
            ("全国128拠点の問い合わせ件数を30％削減する三か年計画", 11.0),
            ("第2四半期の売上高は前年同期比で12.5%増加した", 10.0),
            ("データ化率を高めるためのガイドライン整備について", 11.0),
            ("令和9年度から始まる見える化の取り組みと進め方", 10.0),
        ] {
            let set = set(text, width, 4);
            assert!(set.len() > 1, "{text}");
            assert_eq!(set.concat(), text);
            for pair in set.windows(2) {
                let (last, next) = (pair[0].chars().last().unwrap(), pair[1].chars().next().unwrap());
                assert!(!(class(last) == Katakana && class(next) == Katakana), "katakana word divided: {set:?}");
                assert!(class(last) != Digit, "number without its unit: {set:?}");
                assert!(!"、。」）％ーっゃゅょ".contains(next), "a line begins with {next}: {set:?}");
                assert!(!(class(next) == Hiragana && class(last) != Hiragana && class(last) != Close), "a particle begins a line: {set:?}");
                assert!(!"新第約".contains(last) && !"化的率".contains(next), "affix divided: {set:?}");
            }
            for line in &set { assert!(taken(line, em(line).unwrap(), &em).unwrap() <= width * EXACT + 1e-9, "{line} is too long"); }
        }
    }

    /// What a break behind `start` costs in `text`, if a line may end there at all.
    fn behind(start: &str, text: &str) -> Option<f64> { pauses(text).into_iter().find(|(end, _)| *end == start.chars().count()).map(|(_, cost)| cost) }

    #[test]
    fn a_word_of_two_verbs_stays_whole() {
        for (start, text) in [("早くたどり", "早くたどり着ける"), ("最初からやり", "最初からやり直す"), ("枠からのはみ", "枠からのはみ出しを防ぐ"), ("費目とのひも", "費目とのひも付け"), ("時間を取り", "時間を取り戻す")] {
            assert!(behind(start, text).is_none_or(|cost| cost >= UNSOUND), "{text}: {:?}", pauses(text));
        }
        // An adverb, a particle or a noun of two verbs before another word is no half of one.
        for (start, text) in [("はっきり", "はっきり出す"), ("あまり", "あまり残らない"), ("前年より", "前年より上がった"), ("今週だけ", "今週だけ続ける"), ("決めたとき", "決めたとき出す"), ("取り組み", "取り組み事例の紹介")] {
            assert!(behind(start, text).is_some_and(|cost| cost < UNSOUND), "{text}: {:?}", pauses(text));
        }
    }

    #[test]
    fn a_polite_verb_in_kana_and_one_that_helps_another_begin_a_line() {
        for (start, text) in [("ご不明な点が", "ご不明な点がありましたら"), ("転記は必要", "転記は必要ありません"), ("例外では", "例外ではありません"), ("可能に", "可能になります"), ("対象と", "対象となります"), ("早く", "早くなります"),
            ("無料で", "無料でできます"), ("誰でも利用", "誰でも利用できます"), ("よろしくお願い", "よろしくお願いいたします"), ("試してみては", "試してみてはいかがでしょうか"), ("条件を保存して", "条件を保存しておくと"),
            ("目標に届いて", "目標に届いていない"), ("今も読んで", "今も読んでいる人"), ("何度も見て", "何度も見ている人"), ("件数が増えて", "件数が増えてきた")] {
            assert!(behind(start, text).is_some_and(|cost| cost < UNSOUND), "{text}: {:?}", pauses(text));
        }
        // One word, or one expression.
        for (start, text) in [("条件が重", "条件が重なります"), ("値が異", "値が異なります"), ("予定がかさ", "予定がかさなります"), ("管理部門で", "管理部門である"), ("課題が", "課題がある"), ("品質に", "品質について"), ("部門で", "部門ではない")] {
            assert!(behind(start, text).is_none_or(|cost| cost >= UNSOUND), "{text}: {:?}", pauses(text));
        }
    }

    #[test]
    fn a_line_of_full_width_characters_may_fill_its_frame() {
        // Six cards in a row of three are 315 px wide, and twelve characters of 26 px take 312 of them.
        assert_eq!(lines("期限が近づくと、担当者と上司の両方に通知が届くようになっています", 315.0 / 26.0), "期限が近づくと、担当者と / 上司の両方に通知が / 届くようになっています");
        assert_eq!(lines("赤い数字は目標に届いていないことを、青い数字は達成したことを表します", 315.0 / 26.0), "赤い数字は目標に届いて / いないことを、青い数字は / 達成したことを表します");
    }

    #[test]
    fn a_line_ends_behind_a_particle_and_not_behind_a_word_that_points_to_the_next_one() {
        let cost = |start: &str, text: &str| behind(start, text).unwrap();
        for (leaning, text, better) in [("結果と、その", "結果と、その理由だけ説明する", "結果と、その理由だけ"), ("今はこの", "今はこの三つなど小さく試す", "今はこの三つなど"), ("次に、より", "次に、より早く試す", "次に、")] {
            assert!(cost(leaning, text) > cost(better, text) + 3.0, "{text}: {:?}", pauses(text));
        }
        // "ほどの" and "などの" end in the kana of a word that points.
        assert_eq!(cost("十分ほどの", "十分ほどの説明"), cost("今日の", "今日の説明"));
    }

    #[test]
    fn a_size_stays_one_word_in_front_of_what_has_it() {
        for text in ["小規模事業者", "中規模店舗", "大規模改修工事"] {
            let first = pauses(text).into_iter().find(|(_, cost)| *cost < POOR).map(|(end, _)| end);
            assert_eq!(first, Some(3), "{text}: {:?}", pauses(text));
        }
    }

    #[test]
    fn a_word_of_three_kanji_stays_whole_in_front_of_a_particle_and_of_a_verb() {
        for text in ["担当者から届く", "保存先まで運ぶ", "利用者より先に", "関係者だけに見せる", "具体的な方法", "不可欠な準備", "大規模な改修", "自動化する範囲", "標準化して広げる", "再確認した結果", "可視化される作業", "管理者ごとに分ける",
            "担当者か上司が見る", "利用者たちの声", "利用者数の推移", "自動化後の姿", "利用者向けの案内", "担当者任せの作業", "可視化済みの業務"] {
            assert!(pauses(text).iter().all(|(end, cost)| ![1, 2].contains(end) || *cost >= POOR), "{text}: {:?}", pauses(text));
        }
        // The last kanji begins a verb or a noun made of one.
        for (start, text) in [("部門", "部門立ち上げの時期"), ("書類", "書類持ち込みの窓口"), ("経費", "経費取り扱いの規則"), ("顧客", "顧客向けの案内"), ("課題", "課題出しの場"), ("現場", "現場任せの運用"), ("一人", "一人暮らしの部屋"),
            ("利用者", "利用者向けの案内"), ("新製品", "新製品向けの広告"), ("担当者", "担当者引き継ぎの手順"), ("新入社員", "新入社員向けの研修"), ("変更管理者", "変更管理者向けの手引き")] {
            assert!(behind(start, text).is_some_and(|cost| cost < UNSOUND), "{text}: {:?}", pauses(text));
        }
        // Two kanji that begin a verb together.
        for (whole, half, text) in [("業務", "業務見", "業務見直しの計画"), ("自動化", "自動化見", "自動化見直しの計画"), ("大幅", "大幅値", "大幅値下げの影響")] {
            assert!(behind(whole, text).is_some_and(|cost| cost < POOR) && behind(half, text).is_none_or(|cost| cost >= POOR), "{text}: {:?}", pauses(text));
        }
    }

    #[test]
    fn a_counter_stays_with_its_number_in_kanji_or_digits() {
        for text in ["四か月の計測", "数か所で試す", "3か国の例"] { assert!(pauses(text).iter().all(|(end, _)| *end != 2), "{text}: {:?}", pauses(text)); }
        // The same kana after another word is a particle, and a line may end with it.
        assert!(pauses("採否か保留か決める").iter().any(|(end, cost)| *end == 3 && *cost < UNSOUND));
    }

    #[test]
    fn no_line_begins_with_a_sign_that_belongs_to_the_word_before_it() {
        for (text, width, expected) in [
            ("検索がもっと速く、もっと便利に! 社内ナレッジ検索の刷新計画をご説明します", 21.0, "検索がもっと速く、もっと便利に! / 社内ナレッジ検索の刷新計画をご説明します"),
            ("なぜ今、検索を見直すのか? 社内ナレッジ検索の刷新計画", 15.0, "なぜ今、検索を見直すのか? / 社内ナレッジ検索の刷新計画"),
            ("探す時間をなくす――社内ナレッジ検索の刷新", 14.0, "探す時間をなくす―― / 社内ナレッジ検索の刷新"),
            ("らーめん店舗とおーぷんキッチン", 9.0, "らーめん店舗と / おーぷんキッチン"),
        ] { assert_eq!(lines(text, width), expected); }
        // Where the script changes in front of the sign, and behind it.
        for text in ["速く!次へ", "本当か?次へ", "対象:全社員", "三割,四割", "営業/企画", "売上-費用", "三月–六月", "探す――次へ", "探す——次へ", "おーぷん", "とぉ", "100 %増", "速く !次へ", "ナビ™の", "約50%減", "売上~費用"] {
            let characters: Vec<char> = text.chars().collect();
            assert!(pauses(text).iter().all(|(end, _)| characters.get(*end).is_none_or(|next| !"!?:,/-–%~™ーぉ".contains(*next)) && !(*end > 0 && *end < characters.len() && characters[*end] == characters[*end - 1])), "{text}: {:?}", pauses(text));
        }
        // The end of a sentence is a good place, and the end of a name, or of what is quoted, is none.
        let cost = |start: &str, text: &str| behind(start, text).unwrap_or(f64::INFINITY);
        assert!(cost("速く!", "速く!次へ") < 0.0 && cost("速い！", "速い！AIで") < 0.0 && cost("速い!", "速い!AIで") < 0.0 && cost("対象:", "対象:全社員") < 0.0 && cost("探す――", "探す――次へ") < UNSOUND);
        assert!(cost("Yahoo!", "Yahoo!ニュース") > 5.0 && cost("Yahoo!", "Yahoo!の検索") > 5.0 && cost("Yahoo！", "Yahoo！の検索") > 5.0 && cost("速い！", "速い！という声") > 5.0);
        // A point or a hyphen may begin a name or a number.
        assert!(behind("次の", "次の.NET版").is_some() && behind("朝は", "朝は-5度").is_some() && behind("次は", "次は.").is_none() && behind("です", "です.次は").is_none());
    }

    #[test]
    fn marks_stay_on_their_letter_and_count_as_characters_of_the_text() {
        // The kanji of a name with its own shape, a voiced kana written as two characters, and an emoji with a color.
        for (text, start) in [("奈良県葛\u{e0100}城市の計画", "奈良県葛\u{e0100}城市の"), ("か\u{3099}くしゅうの計画", "か\u{3099}くしゅうの"), ("手\u{1f44d}\u{1f3fd}を振る計画", "手\u{1f44d}\u{1f3fd}を")] {
            let characters: Vec<char> = text.chars().collect();
            assert!(pauses(text).iter().all(|(end, _)| characters.get(*end).is_none_or(|next| !mark(*next))), "{text}: {:?}", pauses(text));
            assert!(behind(start, text).is_some_and(|cost| cost < UNSOUND), "{text}: {:?}", pauses(text));
        }
        assert_eq!(set("奈良県葛\u{e0100}城市の計画のご説明", 9.0, 2).concat(), "奈良県葛\u{e0100}城市の計画のご説明");
    }

    #[test]
    fn a_space_of_full_width_at_the_end_of_a_line_has_its_room() {
        // Nine characters and the space do not fit on nine and a half.
        assert_eq!(lines("社内検索の刷新計画\u{3000}来年度の進め方", 10.5), "社内検索の刷新計画 / 来年度の進め方");
        assert_ne!(lines("社内検索の刷新計画\u{3000}来年度の進め方", 9.5), "社内検索の刷新計画 / 来年度の進め方");
        // A space in front of the first word stays, and takes its part of the line.
        assert_eq!(set("\u{3000}社内検索の刷新計画のご説明", 10.5, 3), ["\u{3000}社内検索の", "刷新計画のご説明"]);
    }

    #[test]
    fn latin_titles_are_even_and_leave_no_short_word_alone() {
        for (text, width, expected) in [
            ("A phased plan to renew company-wide search with generative AI", 14.0, "A phased plan to renew / company-wide search / with generative AI"),
            ("Renewing internal search for everyone", 16.0, "Renewing internal / search for everyone"),
            ("Reach the document you need in thirty seconds", 16.0, "Reach the document you need / in thirty seconds"),
            ("Rollout and its checkpoints", 10.0, "Rollout and / its checkpoints"),
            ("A phased plan to renew company-wide search with generative AI", 11.5, "A phased plan / to renew / company-wide search / with generative AI"),
            // A hyphen is no place to pause while another line helps.
            ("A phased plan to renew company-wide search with generative AI", 20.0, "A phased plan to renew / company-wide search / with generative AI"),
            ("Quarterly report: findings and next steps", 15.0, "Quarterly report: / findings and next steps"),
        ] {
            assert_eq!(lines(text, width), expected);
        }
        let set = set("Rollout across every department during the second half of the year", 18.0, 4);
        assert!(set.last().unwrap().contains(' '), "{set:?}");
    }

    #[test]
    fn mixed_text_keeps_names_and_numbers_together() {
        assert_eq!(lines("Azure OpenAI Service を使った社内検索の刷新", 14.0), "Azure OpenAI Service を / 使った社内検索の刷新");
        assert_eq!(lines("2027年4月12日 全社説明会 〜新しい働き方に向けて〜", 14.0), "2027年4月12日 全社説明会 / 〜新しい働き方に向けて〜");
    }

    #[test]
    fn one_line_authored_breaks_and_text_without_a_place_to_break_stay_as_they_are() {
        assert_eq!(set("現状と課題", 13.0, 3), ["現状と課題"]);
        assert_eq!(set("刷新計\n画の概要", 13.0, 3), ["刷新計", "画の概要"]);
        // Only the line that does not fit is divided, and the author's break stays.
        assert_eq!(set("中間報告\n社内ナレッジ検索基盤の刷新計画", 13.5, 3), ["中間報告", "社内ナレッジ検索基盤の", "刷新計画"]);
        let word = "ドナウダンプシッファールトゲゼルシャフト";
        assert_eq!(set(word, 10.0, 3), [word]);
        assert_eq!(set(&"長い文章が続きます。".repeat(12), 10.0, 3).len(), 1, "too long for three lines");
        assert_eq!(set("", 10.0, 3), [""]);
    }

    #[test]
    fn a_word_that_is_longer_than_a_line_is_divided_once_where_the_script_changes() {
        let set = |text: &str, width: f64, limit: usize| { let set = arrange(text, width, limit, &em).unwrap(); (set.lines.join(" / "), set.sound, set.broken) };
        assert_eq!(set("題名だけでなく、本文と添付ファイルも対象にする", 7.2, 5), ("題名 / だけでなく、 / 本文と / 添付ファイルも / 対象にする".into(), false, 1));
        assert_eq!(set("不明な点がなくなるまで、担当者が説明する", 7.2, 4), ("不明な点が / なくなるまで、 / 担当者が / 説明する".into(), false, 1));
        // There is no room for a fifth line here.
        assert_eq!(set("題名だけでなく、本文と添付ファイルも対象にする", 7.2, 4), ("題名だけでな / く、本文と / 添付ファイルも / 対象にする".into(), false, 2));
        assert_eq!(set("題名だけでなく、本文と添付ファイルも対象にする", 9.5, 4), ("題名だけでなく、 / 本文と / 添付ファイルも / 対象にする".into(), true, 0));
        // A line in a narrow column takes as many characters as the text engine puts there.
        assert_eq!(set("検索にかかる時間を比べる。", 7.2, 2), ("検索にかかる / 時間を比べる。".into(), true, 0));
    }

    #[test]
    fn a_break_inside_a_word_is_reported_as_unsound() {
        let sound = |text: &str, width: f64, limit| arrange(text, width, limit, &em).unwrap().sound;
        let statement = "データを集めることではなく、使われる仕組みをつくることが目的である。小さく始めて、確かめながら広げていく。";
        assert!(sound(statement, 23.0, 3), "three sentences on three lines");
        assert!(!sound(statement, 19.0, 3), "a line has to end inside a word");
        assert!(!sound(statement, 19.0, 2), "no room at all");
        assert!(sound("現状と課題", 13.0, 3) && sound("現状と\n課題", 13.0, 1), "nothing to divide");
    }
}
