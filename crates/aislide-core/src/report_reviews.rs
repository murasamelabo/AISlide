//! What people have set on the slides of a report beside the elements, when these slides are made anew: comments, descriptions, the headers of a table and
//! the reading order. All of it goes to where the changed report has what it is about, and the caller is told what has no such place any more.
use crate::{model::{element_list, Deck, Element, Issue, Slide}, parts::state::{declared_headers, PartInstance}, report::{CompiledReport, Layout, Section}, report_pictures::stated, report_sources::{content, in_common, paired, texts, without}, review::SlideReview};
use serde_json::{json, Value};
use std::{cmp::Reverse, collections::{BTreeMap, BTreeSet}, mem::discriminant};

/// How much a text tells about a slide: a name or a sentence tells more than "Q1" or a number.
fn weight(text: &str) -> usize { text.chars().take(40).count() }

/// The words that tell what a text is about, sorted: those of more than three letters and abbreviations, and of Japanese each character but hiragana, in which
/// most of the grammar is written.
fn telling(texts: &[String]) -> Vec<String> {
    let wide = |character: char| character >= '\u{2e80}';
    let mut found = Vec::new();
    for text in texts {
        let words = text.split(|character: char| wide(character) || !character.is_alphabetic());
        found.extend(words.filter(|word| word.chars().count() > 3 || word.chars().count() > 1 && word.chars().all(char::is_uppercase)).map(str::to_lowercase));
        found.extend(text.chars().filter(|character| wide(*character) && character.is_alphabetic() && !('\u{3040}'..='\u{309f}').contains(character)).map(String::from));
    }
    found.sort();
    found
}

/// What a slide says, each with what it says that about: a number with its series and its month, a cell with its row and its column, a detail with its step.
fn entries(section: &Section, content: &Value) -> Vec<String> {
    fn collect(value: &Value, about: &str, field: &str, found: &mut Vec<String>) {
        match value {
            Value::Array(values) => values.iter().for_each(|value| collect(value, about, field, found)),
            Value::Object(fields) => {
                let about = ["label", "name", "heading"].iter().find_map(|name| fields.get(*name)?.as_str()).unwrap_or(about);
                fields.iter().for_each(|(field, value)| collect(value, about, field, found));
            }
            value => found.extend(texts(value).into_iter().map(|text| format!("{about}\n{field}\n{text}"))),
        }
    }
    let mut found = Vec::new();
    for field in ["body", "metrics", "items", "part", "graph", "image", "notes"] { collect(&content[field], "", field, &mut found); }
    for (chart, series) in section.chart.iter().flat_map(|chart| chart.series.iter().map(move |series| (chart, series))) {
        found.extend(chart.categories.iter().zip(&series.values).map(|(name, value)| format!("{}\n{name}\n{value}", series.name)));
    }
    if let Some((header, rows)) = section.rows.split_first() {
        for row in rows { found.extend(header.iter().zip(row).skip(usize::from(row.len() > 1)).filter(|(_, cell)| !cell.is_empty()).map(|(name, cell)| format!("{}\n{name}\n{cell}", row[0]))); }
    }
    found.sort();
    found
}

/// The numbers in a value by their digits, for "1,280", "1.280" and "1 280" are the same. Dates and times are none.
fn numbers(value: &Value) -> Vec<String> {
    let joins = |character: char| matches!(character, '.' | ',' | '\'' | '’' | '/' | '-' | ':' | '年' | '月' | '\u{a0}' | '\u{202f}' | '\u{2009}');
    let year = |digits: &str| digits.len() == 4 && ("1900".."2100").contains(&digits);
    match value {
        Value::Array(values) => values.iter().flat_map(numbers).collect(),
        Value::Object(fields) => fields.values().flat_map(numbers).collect(),
        Value::Number(number) => vec![number.to_string().trim_end_matches(".0").replace(['.', '-'], "")],
        Value::String(text) => text.split(|character: char| !character.is_ascii_digit() && !joins(character)).filter_map(|number| {
            let parts: Vec<&str> = number.split(joins).filter(|part| !part.is_empty()).collect();
            let dated = number.contains(':') || parts.iter().any(|part| year(part)) && parts.iter().all(|part| part.len() < 3 || year(part));
            (!parts.is_empty() && !dated).then(|| parts.concat())
        }).collect(),
        _ => Vec::new(),
    }
}

/// The numbers that a slide is known by, sorted. Three or more in a row are none, for these count steps, quarters or months: slides about anything have them.
fn figures(content: &Value) -> Vec<String> {
    let mut found = numbers(content);
    let known: BTreeSet<u64> = found.iter().filter_map(|number| number.parse::<u32>().ok()).map(u64::from).collect();
    let in_a_row = |number: u64| (number.saturating_sub(2)..=number).any(|first| (first..first + 3).all(|number| known.contains(&number)));
    found.retain(|number| !number.parse::<u32>().is_ok_and(|number| in_a_row(number.into())));
    found.sort();
    found
}

/// The letters that some texts are written in, as the number of a block of them, and 0 for Latin ones. The names of products are Latin in any language, so a
/// third of the texts is enough for others. Japanese is told from Chinese by its kana, though not each of its texts has any.
fn script<'a>(texts: impl Iterator<Item = &'a String>) -> u32 {
    const KANA: u32 = 0x30;
    const HAN: u32 = 0x4e;
    let block = |character: char| match character as u32 {
        0x3041..=0x30ff | 0xff66..=0xff9d => KANA,
        0x3400..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x323af => HAN,
        0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af => 0xac,
        code @ 0x370..=0x10ff => code >> 8,
        _ => 0,
    };
    let (mut all, mut found) = (0, BTreeMap::new());
    for text in texts {
        let blocks: BTreeSet<u32> = text.chars().filter(|character| character.is_alphabetic()).map(block).collect();
        let Some(last) = blocks.last() else { continue };
        all += 1;
        *found.entry(if blocks.contains(&KANA) { KANA } else { *last }).or_insert(0) += 1;
    }
    let [kana, han] = [KANA, HAN].map(|block| found.get(&block).copied().unwrap_or(0));
    if 4 * kana >= han { found.remove(&HAN); found.insert(KANA, kana + han); }
    found.into_iter().filter(|(block, count)| *block > 0 && *count > 0 && 3 * count >= all).max_by_key(|(_, count)| *count).map_or(0, |(block, _)| block)
}

/// What a slide is known by: its title, and all that its section says beside it. Under another title it is known by its pictures, by what it says about what, by
/// its numbers, and by its words, with the names along which it shows something and without them.
struct Known<'a> { section: &'a Section, title: &'a str, words: Vec<String>, texts: Vec<String>, pictures: Vec<String>, entries: Vec<String>, figures: Vec<String>, telling: [Vec<String>; 2] }

impl<'a> Known<'a> {
    fn of(section: &'a Section) -> Self {
        let (mut all, mut pictures) = (content(section), Vec::new());
        let mut words = texts(&all);
        words.sort();
        without(&mut all, &mut |name, value| name == "base64" && { pictures.extend(texts(value)); true });
        pictures.sort();
        // The names along which a slide shows something are the same for many subjects: those of regions, products and months.
        let mut own = all.clone();
        let names = |value: &Value| value.as_array().is_some_and(|values| values.iter().all(Value::is_string));
        without(&mut own, &mut |name, value| matches!(name, "date" | "period") || matches!(name, "categories" | "labels" | "periods") && names(value));
        for row in own["rows"].as_array_mut().into_iter().flatten().skip(1).filter_map(Value::as_array_mut).filter(|row| row.len() > 1) { row.remove(0); }
        let entries = entries(section, &own);
        let [all, own] = [all, own].map(|content| json!([content, section.title]));
        Self { section, title: section.title.trim(), words, pictures, entries, figures: figures(&own), telling: [&all, &own].map(|content| telling(&texts(content))), texts: texts(&all) }
    }

    fn weight(&self) -> usize { weight(self.title) + self.words.iter().map(|word| weight(word)).sum::<usize>() }

    fn titled(&self, other: &Known<'_>) -> bool { !self.title.is_empty() && self.title == other.title }

    fn says(&self, other: &Known<'_>) -> bool { !self.words.is_empty() && self.words == other.words }

    /// Whether it is about the same as a slide with another title: with most of its pictures or of what it says, with the same numbers or with half of the words.
    /// Another chart of the same regions is about something else. In a report that is `translated` nobody can compare a slide with one in other letters.
    fn means(&self, other: &Known<'_>, translated: bool) -> bool {
        let most = |own: &[String], others: &[String]| 2 * in_common(own, others).len() > own.len().max(others.len());
        let figures = self.figures == other.figures && self.figures.iter().collect::<BTreeSet<_>>().len() > 2;
        let words = || self.telling.iter().zip(&other.telling).all(|(own, others)| { let common = in_common(own, others).len(); common > 0 && 4 * common >= own.len() + others.len() });
        most(&self.pictures, &other.pictures) || most(&self.entries, &other.entries) || figures || words() || translated && script(self.texts.iter()) != script(other.texts.iter())
    }
}

/// Which slide each old one is now. A title that only one slide had and only one has tells it wherever it stands, and so does all that a slide says beside its
/// title. Else it is one with its title, or one that is about the same: with half of what either of them says, or of the same layout at its place among as many
/// slides, where a cover stays the cover whatever it says. A slide that would have gone past one that is known for sure is another one, and a new subject has no
/// comments.
fn slides(old: &[Section], new: &[Section]) -> Vec<Option<usize>> {
    let [was, now] = [old, new].map(|sections| sections.iter().map(Known::of).collect::<Vec<_>>());
    let [before, after] = [&was, &now].map(|slides| script(slides.iter().flat_map(|slide| &slide.texts)));
    let translated = before != after;
    let once = |same: &dyn Fn(&Known<'_>) -> bool| [&was, &now].iter().all(|slides| slides.iter().filter(|slide| same(slide)).count() == 1);
    let (mut pairs, mut sure) = (Vec::new(), BTreeSet::new());
    for (left, one) in was.iter().enumerate() {
        let alone = [once(&|slide| one.titled(slide)), once(&|slide| one.says(slide))];
        for (right, other) in now.iter().enumerate() {
            let same = [one.titled(other), one.says(other)];
            let known = (0..2).any(|index| alone[index] && same[index]);
            let common = in_common(&one.words, &other.words).into_iter().map(weight).sum::<usize>() + if same[0] { weight(one.title) } else { 0 };
            let half = || common > 0 && 2 * common >= one.weight().max(other.weight()) && one.means(other, translated);
            let in_place = || was.len() == now.len() && left == right && one.section.layout == other.section.layout && (one.section.layout == Layout::Cover || one.means(other, translated));
            let rank = if same == [true; 2] { 0 } else if known { 1 } else if same[0] || half() { 2 } else if in_place() { 3 } else { continue };
            if known { sure.insert((left, right)); }
            pairs.push(((rank, Reverse(common)), left, right));
        }
    }
    let mut found = paired(was.len(), pairs);
    let fixed: Vec<(usize, usize)> = found.iter().enumerate().filter_map(|(left, right)| right.map(|right| (left, right))).filter(|pair| sure.contains(pair)).collect();
    for (left, slot) in found.iter_mut().enumerate() {
        if slot.is_some_and(|right| !sure.contains(&(left, right)) && fixed.iter().any(|(before, after)| (*before < left) != (*after < right))) { *slot = None; }
    }
    found
}

/// Whether two elements have the same content, in whatever look.
fn says_the_same(left: &Element, right: &Element) -> bool {
    let speaks = |element: &&Element| match element {
        Element::Text { text, .. } | Element::Shape { text, .. } => !text.trim().is_empty(),
        Element::Table { .. } | Element::Chart { .. } | Element::Picture { .. } => true,
        _ => false,
    };
    let [left, right] = [left, right].map(|element| element_list(std::slice::from_ref(element)).into_iter().filter(speaks).collect::<Vec<_>>());
    left.len() == right.len() && left.into_iter().zip(right).all(|pair| match pair {
        (Element::Text { text, .. } | Element::Shape { text, .. }, Element::Text { text: other, .. } | Element::Shape { text: other, .. }) => text == other,
        (Element::Table { rows, .. }, Element::Table { rows: others, .. }) => rows == others,
        (Element::Chart { kind, categories, series, .. }, Element::Chart { kind: other, categories: names, series: others, .. }) => {
            kind == other && categories == names && series.len() == others.len() && series.iter().zip(others).all(|(series, other)| series.name == other.name && series.values == other.values)
        }
        (Element::Picture { base64, .. }, Element::Picture { base64: other, .. }) => base64 == other,
        _ => false,
    })
}

/// The ID that an element of the slide `old` has on the slide `new`: a design puts the number of the slide into it.
fn renumbered(id: &str, old: usize, new: usize) -> String {
    id.strip_prefix(&format!("s{}-", old + 1)).map_or_else(|| id.to_owned(), |rest| format!("s{}-{rest}", new + 1))
}

/// The element of a new slide that an old one is now. A setting that is about its content (`same`) needs one with the same content. A chart, a table or a
/// picture has another ID in another design, and is known where the slide has only one that it can be.
fn counterpart(id: &str, (old, before): (usize, &Slide), (new, after): (usize, &Slide), same: bool) -> Option<String> {
    let element = element_list(&before.elements).into_iter().find(|element| element.bounds().0 == id)?;
    let own = renumbered(id, old, new);
    let alike: Vec<&Element> = element_list(&after.elements).into_iter().filter(|other| discriminant(*other) == discriminant(element) && (!same || says_the_same(element, other))).collect();
    let only = match alike[..] { [other] if matches!(other, Element::Table { .. } | Element::Chart { .. } | Element::Picture { .. }) => Some(other), _ => None };
    alike.iter().copied().find(|other| other.bounds().0 == own).or(only).map(|other| other.bounds().0.to_owned())
}

/// The pictures of a slide by their ID, each with its description and its bytes. A description stands in the element itself, and not among the settings.
fn pictures(slide: &Slide) -> BTreeMap<&str, [&str; 2]> {
    element_list(&slide.elements).into_iter().filter_map(|element| match element { Element::Picture { id, alt, base64, .. } => Some((id.as_str(), [alt.as_str(), base64.as_str()])), _ => None }).collect()
}

fn describe(elements: &mut [Element], id: &str, words: &str) {
    for element in elements {
        match element {
            Element::Picture { id: own, alt, .. } if own == id => *alt = words.to_owned(),
            Element::Group { children, .. } => describe(children, id, words),
            _ => {}
        }
    }
}

/// Takes over what people have set on the slides of `deck`, which were made from the sections `before` and have the managed parts `parts`: it goes to the slides
/// that were made from `report`, and a warning says what has no place there any more.
pub(crate) fn carry(deck: &Deck, parts: &[PartInstance], before: &[Section], report: &[Section], compiled: &mut CompiledReport) {
    let quiet = |slide: &Slide| slide.review.is_none() && pictures(slide).is_empty();
    if deck.slides.iter().all(quiet) { return; }
    let (slides, nothing) = (slides(before, report), SlideReview::default());
    let mut lost = Vec::new();
    for (old, slide) in deck.slides.iter().enumerate().filter(|(_, slide)| !quiet(slide)) {
        let review = slide.review.as_ref().unwrap_or(&nothing);
        let next = slides.get(old).copied().flatten().filter(|new| *new < compiled.deck.slides.len());
        let now = |id: &str, same: bool| next.and_then(|new| counterpart(id, (old, slide), (new, &compiled.deck.slides[new]), same));
        let mut own = next.and_then(|new| compiled.deck.slides[new].review.clone()).unwrap_or_default();
        let place = format!("on slide {}", old + 1);
        let (mut descriptions, mut order, mut undescribed) = (Vec::new(), Vec::new(), BTreeSet::new());
        let known = pictures(slide);
        let said = |base64: &str| before.get(old).map(|section| stated(section, base64)).unwrap_or_default();
        // What the report says about a picture by now is a later word than what was set on the slide, unless it said that before.
        let reworded = |new: usize, id: &str, base64: &str| {
            let (was, given) = (said(base64), pictures(&compiled.deck.slides[new]).get(id).map(|[given, _]| *given).unwrap_or_default());
            was != stated(&report[new], base64) && was.iter().all(|(alt, _)| alt != given)
        };
        let own_words = |words: &str, said: &BTreeSet<(String, bool)>| !words.trim().is_empty() && said.iter().all(|(alt, _)| alt.trim() != words.trim());
        for (id, [words, base64]) in &known {
            match now(id, true).zip(next) {
                Some((id, new)) => {
                    let has = pictures(&compiled.deck.slides[new]).get(id.as_str()).is_some_and(|[given, _]| given == words);
                    if !has && !reworded(new, &id, base64) { descriptions.push((id, (*words).to_owned())); }
                }
                // A picture that is not from the report was put on the slide by hand, and goes with the other edits.
                None => { let said = said(base64); if !said.is_empty() && own_words(words, &said) { undescribed.insert(*id); } }
            }
        }
        if next.is_some() {
            own.comments.clone_from(&review.comments);
            own.modern_threads.clone_from(&review.modern_threads);
        } else {
            let count = review.comments.len() + review.modern_threads.as_ref().map_or(0, Vec::len);
            if count > 0 { lost.push(format!("{count} comment{} {place}", if count == 1 { "" } else { "s" })); }
        }
        // What the core has written itself it writes again.
        let declared = |id: &str| parts.iter().filter(|part| part.slide_id == slide.id).find(|part| {
            slide.elements.iter().find(|element| element.bounds().0 == part.element_id).is_some_and(|part| element_list(std::slice::from_ref(part)).iter().any(|element| element.bounds().0 == id))
        }).and_then(|part| declared_headers(&part.spec));
        for (id, headers) in review.table_headers.iter().filter(|(id, headers)| declared(id) != Some(**headers)) {
            match now(id, false) { Some(id) => { own.table_headers.insert(id, *headers); } None => lost.push(format!("the headers of the table {id} {place}")) }
        }
        for (id, metadata) in review.accessibility.iter().filter(|(_, metadata)| !metadata.generated) {
            let picture = known.get(id.as_str());
            match now(id, true).zip(next) {
                Some((id, new)) if picture.is_some_and(|[_, base64]| reworded(new, &id, base64)) => {}
                Some((id, _)) => { own.accessibility.insert(id, metadata.clone()); }
                None if picture.is_some_and(|[words, base64]| own_words(words, &said(base64))) || metadata.title.is_some() || metadata.description.is_some() => { undescribed.insert(id); }
                // A picture that the report describes had its mark from somebody. Any other mark of a picture is written again with it.
                None if metadata.decorative == Some(true) && picture.is_none_or(|[_, base64]| { let said = said(base64); !said.is_empty() && said.iter().all(|(alt, decorative)| !decorative && !alt.trim().is_empty()) }) => {
                    lost.push(format!("the mark of {id} as a decoration {place}"));
                }
                None => {}
            }
        }
        lost.extend(undescribed.into_iter().map(|id| format!("the description of {id} {place}")));
        if !review.reading_order.is_empty() {
            let known = next.map(|new| review.reading_order.iter().map(|id| renumbered(id, old, new)).collect::<Vec<_>>());
            let top = next.map(|new| compiled.deck.slides[new].elements.iter().map(|element| element.bounds().0).collect::<BTreeSet<_>>());
            match known.zip(top).filter(|(known, top)| known.len() == top.len() && known.iter().map(String::as_str).collect::<BTreeSet<_>>() == *top) {
                Some((known, _)) => order = known,
                None => lost.push(format!("the reading order {place}")),
            }
        }
        let Some(new) = next else { continue; };
        let slide = &mut compiled.deck.slides[new];
        for (id, words) in descriptions { describe(&mut slide.elements, &id, &words); }
        // The elements stand in the order in which they are read.
        if !order.is_empty() { slide.elements.sort_by_key(|element| order.iter().position(|id| id == element.bounds().0)); }
        own.reading_order = order;
        slide.review = Some(own).filter(|review| *review != SlideReview::default());
    }
    if lost.is_empty() { return; }
    let more = if lost.len() > 3 { format!(" and {} more", lost.len() - 3) } else { String::new() };
    lost.truncate(3);
    compiled.issues.push(Issue { severity: "warning".into(), code: "SLIDE_REVIEW_REMOVED".into(), message: format!("the changed report has no place any more for what was set on the slides as they were before: {}{more}; set again what is still needed", lost.join(", ")) });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether a slide is taken for the only one of the changed report, asked in both directions.
    fn same(one: &Value, other: &Value) -> bool {
        let [one, other]: [Section; 2] = [one, other].map(|section| serde_json::from_value(section.clone()).unwrap_or_else(|error| panic!("{error}: {section}")));
        let found = slides(std::slice::from_ref(&one), std::slice::from_ref(&other)) == [Some(0)];
        assert_eq!(found, slides(std::slice::from_ref(&other), std::slice::from_ref(&one)) == [Some(0)]);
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
    fn dates_and_numbers_that_only_count_are_no_figures() {
        let found = |text: &str| figures(&json!(text)).join(" ");
        for (text, expected) in [
            ("87 % of 1,280 users", "1280 87"), ("1.280.000 and 1\u{a0}280\u{202f}000", "1280000 1280000"), ("99.9% 99,9 %", "999 999"), ("No 7, no 9.", "7 9"), ("up to 2,000", "2000"),
            ("2026-12-01, 01.12.2026, 12/2026, 2026年12月1日, FY2026, 2026年度", ""), ("From 9:30 to 12:00", ""), ("Q1 Q2 Q3 Q4", ""), ("4月 5月 6月 40人", "40"), ("Step 1 of 2", "1 2"), ("Three", ""),
        ] { assert_eq!(found(text), expected, "{text}"); }
        // The numbers of a chart are no years.
        assert_eq!(figures(&json!({"name": "2026", "values": [1950.0, 2010.5, -640.0, 7]})), ["1950", "20105", "640", "7"]);
    }

    #[test]
    fn a_report_is_in_the_letters_of_a_third_of_its_texts() {
        let found = |texts: &[&str]| script(texts.iter().map(|text| (*text).to_owned()).collect::<Vec<_>>().iter());
        let (latin, japanese, chinese) = (0, found(&["ひらがな"]), found(&["企业搜索"]));
        assert!(japanese != latin && chinese != latin && japanese != chinese);
        for (texts, expected) in [
            (&["Costs", "Licenses are paid for each user.", "The Tokyo office (東京) opened in May.", "Offices"][..], latin), (&["SLA", "Azure AI Search", "社内文書の検索に使う", "Cosmos DB", "体制", "Microsoft Entra の一般提供"], japanese),
            (&["体制", "予算", "会議は月に 1 回"], japanese), (&["决定", "十一月开始", "SLA"], chinese), (&["12 + 3", ""], latin), (&["Δ of 5 %", "Costs", "Sales", "Users"], latin),
        ] { assert_eq!(found(texts), expected, "{texts:?}"); }
        let others: BTreeSet<u32> = ["Решение", "Απόφαση", "القرار", "החלטה", "결정", "การตัดสินใจ", "निर्णय"].iter().map(|text| found(&[text])).collect();
        assert!(others.len() == 7 && !others.contains(&latin) && !others.contains(&japanese) && !others.contains(&chinese), "{others:?}");
    }
}
