//! The number formats of styled charts. All labels on an axis share one format, which has to suit the largest value and the smallest: no label reads 0
//! for a value that is not 0, and no two steps of an axis read the same. Office and the preview have to write the same text, too. "General" gives that
//! for numbers of usual length only: Office turns to powers of ten earlier than the preview does and writes them in another way.
use super::*;

/// Office divides an axis into no more steps than this.
const STEPS: f64 = 14.0;
/// A number with more decimals than this is easier to read as a power of ten.
const DECIMALS: usize = 6;
/// The most decimals that the preview writes.
const MOST_DECIMALS: usize = 12;

/// A unit that a number format reaches by dropping groups of three digits: `#,##0,,"M"`. Numbers take it from `from` on: their digits would say less
/// than their size and would not fit beside a mark.
struct Unit { from: f64, size: f64, commas: &'static str, name: &'static str }

/// The letters that most readers know, and the words of Japanese and Chinese readers, each time the largest unit first. 億 is not among them: it stands
/// for eight digits, and a format drops three at a time.
const LETTERS: [Unit; 3] = [Unit { from: 1e13, size: 1e12, commas: ",,,,", name: "T" }, Unit { from: 1e10, size: 1e9, commas: ",,,", name: "B" }, Unit { from: 1e7, size: 1e6, commas: ",,", name: "M" }];
const WORDS: [Unit; 2] = [Unit { from: 1e12, size: 1e12, commas: ",,,,", name: "兆" }, Unit { from: 1e7, size: 1e6, commas: ",,", name: "百万" }];

impl Unit { fn format(&self, decimals: usize) -> String { signed(&format!("#,##0{}{}\"{}\"", point(decimals), self.commas, self.name)) } }

/// Zero has a section of its own: it goes without a unit or a power of ten.
fn signed(number: &str) -> String { format!("{number};-{number};0") }
fn power_of_ten(decimals: usize) -> String { signed(&format!("0{}E+00", point(decimals))) }
fn point(decimals: usize) -> String { if decimals == 0 { String::new() } else { format!(".{}", "0".repeat(decimals)) } }

impl<'a> Look<'a> {
    /// The number format of the labels on an axis, `None` where the plain number is right: the author's or thousands separators from 1,000 on, a unit
    /// from ten million on, and one common number of decimals.
    pub fn label_format(&self, axis: ChartAxis) -> Option<String> {
        if let Some(format) = self.options.data_labels.as_ref().and_then(|labels| labels.number_format.clone()) { return Some(format); }
        if self.content().is_some_and(|labels| labels.show_percent && !labels.show_value) {
            let whole = self.whole(0); return Some(percent_format(self.labelled(axis).into_iter().map(|value| value / whole)));
        }
        if let Some((unit, decimals)) = self.label_unit(axis) { return Some(unit.format(decimals)); }
        plain_format(&self.values(axis), smallest(self.labelled(axis)))
    }

    /// The unit of the labels on an axis and their decimals: as many as the largest value deserves, and more where the smallest one would read 0.
    /// With more than two of them a number is shorter in a smaller unit.
    fn label_unit(&self, axis: ChartAxis) -> Option<(&'static Unit, usize)> {
        let (most, least) = (largest(self.values(axis)), smallest(self.labelled(axis)));
        // The parts of a stack are written in the unit of the axis beside them.
        self.units(largest(self.reach(axis)))
            .map(|unit| (unit, places(least / unit.size).max(if most >= unit.size * 100.0 { 0 } else if most >= unit.size * 10.0 { 1 } else { 2 })))
            .find(|(_, decimals)| *decimals <= 2)
    }

    fn units(&self, reach: f64) -> impl Iterator<Item = &'static Unit> {
        let units: &'static [Unit] = if self.east_asian() { &WORDS } else { &LETTERS };
        units.iter().filter(move |unit| reach >= unit.from)
    }

    fn entries(&self, axis: ChartAxis) -> impl Iterator<Item = (usize, &'a ChartSeries)> { self.series.iter().enumerate().filter(move |(_, entry)| entry.axis.unwrap_or_default() == axis) }
    fn values(&self, axis: ChartAxis) -> Vec<f64> { self.entries(axis).flat_map(|(_, entry)| &entry.values).copied().collect() }

    /// The values on an axis that have a label or, where the kind labels its marks in a way of its own, all of them.
    fn labelled(&self, axis: ChartAxis) -> Vec<f64> {
        // Every part of an ordinary stack is measured against the same length.
        let longest = matches!(self.kind, ChartKind::StackedColumn | ChartKind::StackedBar).then(|| self.whole(0));
        let mut labelled = Vec::new();
        for (series, entry) in self.entries(axis) { for (point, value) in entry.values.iter().enumerate() {
            if self.label_in(entry.kind.unwrap_or(self.kind), series, point, || longest.unwrap_or_else(|| self.whole(point))).is_some() { labelled.push(*value); }
        } }
        if labelled.is_empty() { self.values(axis) } else { labelled }
    }

    /// What an axis has to show: in a stack what lies on top of each other, in a waterfall the levels between its steps, else the values.
    fn reach(&self, axis: ChartAxis) -> Vec<f64> {
        if let Some(statistics) = &self.options.box_whisker { return statistics.samples.iter().flatten().copied().collect(); }
        match self.kind {
            ChartKind::Waterfall => { let mut level = 0.0; self.values(axis).into_iter().enumerate().map(|(point, value)| { level = if self.total(point) { value } else { level + value }; level }).collect() }
            ChartKind::StackedColumn | ChartKind::StackedBar => (0..self.categories.len()).flat_map(|point| [f64::max as fn(f64, f64) -> f64, f64::min].map(|side| self.entries(axis).map(|(_, entry)| side(entry.values.get(point).copied().unwrap_or(0.0), 0.0)).sum())).collect(),
            _ => self.values(axis),
        }
    }

    /// The number format of a value axis and whether it follows the source, as the file writes them.
    pub fn axis_format(&self, axis: ChartAxis) -> (String, &'static str) {
        let options = if axis == ChartAxis::Secondary { &self.options.secondary_axis } else { &self.options.primary_axis };
        let limits = crate::charts::default_axis(self.kind, self.series, axis);
        // One chart does not count in two units: the axis takes that of the labels beside it.
        let beside = self.content().is_some_and(|labels| labels.show_value && labels.number_format.is_none()) || self.mark_labels().is_some_and(|(_, _, value)| value);
        let unit = if beside { self.label_unit(axis).map_or(1.0, |(unit, _)| unit.size) } else { f64::INFINITY };
        self.numbers(&self.reach(axis), options, limits.min.is_some() || limits.max.is_some(), unit)
    }

    /// The number format of the X axis, `None` as long as "General" does: it stays with the numbers that the author wrote as categories.
    pub fn x_format(&self) -> Option<String> {
        if !self.kind.is_xy() { return None; }
        let values: Vec<f64> = self.categories.iter().filter_map(|value| value.parse().ok()).collect();
        let (format, _) = self.numbers(&values, &self.options.category_axis, false, f64::INFINITY);
        (largest(values) >= 1e10 || format.contains("E+")).then_some(format)
    }

    /// The format of the numbers along an axis in a unit of at most this size. The steps of an axis are 1, 2 or 5 of some decimal place and at least a
    /// fourteenth of what it spans. It spans the values, and zero as well where bars and areas stand on it (`zero`) or unless the values lie close
    /// together far from it.
    fn numbers(&self, values: &[f64], axis: &AxisOptions, zero: bool, unit: f64) -> (String, &'static str) {
        let most = largest(values.iter().copied()); let percent = self.kind.is_percent();
        if most == 0.0 && !percent { return ("General".into(), "1"); }
        let (mut low, mut high) = if percent { (0.0, 1.0) } else { values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| (low.min(*value), high.max(*value))) };
        if let Some(base) = axis.log_base { return self.powers(axis.min.map_or((low, false), |min| (min, true)), axis.max.unwrap_or(high), base, unit); }
        if zero || !close_together(low, high) { (low, high) = (low.min(0.0), high.max(0.0)); }
        (low, high) = (axis.min.unwrap_or(low), axis.max.unwrap_or(high));
        let step = axis.major_unit.unwrap_or_else(|| nice_step(if high > low { high - low } else { low.abs().max(1.0) } / STEPS));
        // An axis that starts at a number of the author's counts its steps from there.
        let needed = |size: f64| { let step = decimals(step / size); step.max(decimals(axis.min.unwrap_or(0.0) / size).min(step + 2)) };
        if percent { return (format!("0{}%", point(needed(0.01).min(MOST_DECIMALS - 2))), "0"); }
        if let Some(unit) = self.units(most).find(|candidate| candidate.size <= unit && decimals(step / candidate.size) <= 2) { return (unit.format(needed(unit.size).min(2)), "0"); }
        let (needed, top) = (needed(1.0), low.abs().max(high.abs()) * 1.1 + step);
        if needed > DECIMALS && top < 1e-3 { return (power_of_ten((needed as i32 + digits(top).1).clamp(0, MOST_DECIMALS as i32) as usize), "0"); }
        if most >= 1000.0 { return (format!("#,##0{}", point(needed.min(MOST_DECIMALS))), "0"); }
        if most >= 1.0 && needed <= DECIMALS { return ("General".into(), "1"); }
        // Below one, General drops the zeros at the end, and the numbers of an axis would differ in length.
        (format!("0{}", point(needed.clamp(1, MOST_DECIMALS))), "0")
    }

    /// The format of the powers of its base along a logarithmic axis: the lowest one has to read as more than 0. `low` says whether the author chose
    /// it.
    fn powers(&self, low: (f64, bool), high: f64, base: f64, unit: f64) -> (String, &'static str) {
        let power = |value: f64| value.max(f64::MIN_POSITIVE).ln() / base.ln();
        let first = base.powf(if low.1 { (power(low.0) - 1e-9).ceil() } else { (power(low.0) + 1e-9).floor() });
        let last = base.powf((power(high) - 1e-9).ceil());
        let (tens, whole) = (digits(base).0 == 100_000_000_000_000, decimals(base) == 0);
        if let Some(unit) = self.units(last).find(|candidate| tens && candidate.size <= unit && candidate.size <= first * 1.001) { return (unit.format(0), "0"); }
        if last < 1e10 {
            if whole && first > 0.9 { return if last >= 1000.0 { ("#,##0".into(), "0") } else { ("General".into(), "1") }; }
            if whole && first > 0.9e-4 && decimals(first) <= DECIMALS { return ("General".into(), "1"); }
            // The powers of a base with decimals have ever more of them; each is at least twice as large as the one before.
            let shown = places(first) + 2;
            if shown <= DECIMALS { return (format!("{}{}", if last >= 1000.0 { "#,##0" } else { "0" }, point(shown)), "0"); }
        }
        (power_of_ten(usize::from(!tens)), "0")
    }
}

/// The format of shares of a whole as percentages, with the decimals that the smallest one needs.
pub(crate) fn percent_format(shares: impl IntoIterator<Item = f64>) -> String { format!("0{}%", point(places(smallest(shares) * 100.0).min(MOST_DECIMALS - 2))) }

/// The format of values without a unit, with at least one digit of the smallest one.
fn plain_format(values: &[f64], least: f64) -> Option<String> {
    let (most, needed) = (largest(values.iter().copied()), values.iter().map(|value| decimals(*value)).max().unwrap_or(0));
    // Values with a long tail are measurements: the first digits say what the mark shows.
    let usual = if needed <= 2 { needed } else if most >= 1000.0 { 0 } else if most >= 100.0 { 1 } else if most >= 1.0 { 2 } else { places(most) + 2 };
    let shown = usual.max(places(least)).min(needed);
    // Office keeps fifteen digits of a number.
    if shown > DECIMALS || shown as i32 + digits(most).1 > 14 { return Some(power_of_ten(values.iter().map(|value| tail(*value).0 as usize).max().unwrap_or(0).min(2))); }
    (shown > 0 || most >= 1000.0).then(|| format!("{}{}", if most >= 1000.0 { "#,##0" } else { "0" }, point(shown)))
}

fn largest(values: impl IntoIterator<Item = f64>) -> f64 { values.into_iter().fold(0.0, |largest, value| largest.max(value.abs())) }
/// The size of the smallest value that is not 0, infinite when there is none.
fn smallest(values: impl IntoIterator<Item = f64>) -> f64 { values.into_iter().map(f64::abs).filter(|value| *value > 0.0).fold(f64::INFINITY, f64::min) }

/// The fifteen digits that Office keeps of a number, read as one whole number, and the power of ten of the first.
fn digits(value: f64) -> (u64, i32) {
    let text = format!("{:.14e}", value.abs()); let (mantissa, power) = text.split_once('e').unwrap_or((&text, "0"));
    (mantissa.replace('.', "").parse().unwrap_or(0), power.parse().unwrap_or(0))
}

/// How many digits follow the first one of a number, and the power of ten of the first.
fn tail(value: f64) -> (i32, i32) {
    let (mut whole, power) = digits(value); let mut tail = 14;
    while tail > 0 && whole % 10 == 0 { whole /= 10; tail -= 1; }
    (tail, power)
}

/// The decimals that a number has.
pub(crate) fn decimals(value: f64) -> usize { let (tail, power) = tail(value); (tail - power).max(0) as usize }

/// The decimals that it takes to see the first digit of a number, none from 1 on.
pub(crate) fn places(value: f64) -> usize { if value.is_finite() { (-digits(value).1).max(0) as usize } else { 0 } }

/// Whether values from `low` to `high` lie so close together, far from zero, that Office starts their axis near them. Equal values do not: they have no
/// range that an axis could show, and the last digits of a sum are no difference.
pub(crate) fn close_together(low: f64, high: f64) -> bool { let (spread, far) = (high - low, low.abs().max(high.abs())); spread > far * 1e-12 && spread <= far / 6.0 }

/// The next number of the form 1, 2 or 5 times a power of ten.
pub(crate) fn nice_step(raw: f64) -> f64 {
    let power = 10.0_f64.powf(raw.log10().floor()); let fraction = raw / power;
    power * [1.0, 2.0, 5.0].into_iter().find(|step| fraction <= step * (1.0 + 1e-9)).unwrap_or(10.0)
}

/// A number as Office rounds it: from the fifteen digits that it keeps, and a half away from zero.
fn rounded(value: f64, decimals: i32) -> f64 {
    let (whole, power) = digits(value); let cut = 10_u64.pow((14 - power - decimals).clamp(0, 18) as u32);
    format!("{}e{}", (whole + cut / 2) / cut * cut, power - 14).parse::<f64>().map_or(value, |rounded| rounded.copysign(value))
}

/// A value as Office writes it with this format, and whether the preview knows the format. Besides the formats of the plain preview these are
/// the ones that drop groups of three digits.
pub(crate) fn shown(value: f64, format: Option<&str>) -> (String, bool) {
    let Some(code) = format.filter(|code| !code.eq_ignore_ascii_case("general")) else { return format_chart_number(value, None); };
    if let Some((number, _)) = code.split_once(';').filter(|(number, rest)| *rest == format!("-{number};0")) { return if value == 0.0 { ("0".into(), true) } else { shown(value, Some(number)) }; }
    if code.contains(';') { return format_chart_number(value, Some(code)); }
    // The last digit of the number, how many decimals it has and whether it is a power of ten; what stands in quotes or after a backslash is text.
    let (mut last, mut decimals, mut fraction, mut power, mut quoted) = (0, 0, false, false, false);
    let mut characters = code.char_indices();
    while let Some((at, character)) = characters.next() {
        match character {
            '\\' => { characters.next(); }
            '"' => quoted = !quoted,
            _ if quoted => {}
            '0' if !power => { last = at + 1; decimals += i32::from(fraction); }
            '.' => fraction = true,
            'E' => power = true,
            '%' => decimals += 2,
            _ => {}
        }
    }
    let groups = code[last..].bytes().take_while(|byte| *byte == b',').count();
    let part = value / 1000.0_f64.powi(groups as i32);
    let short = format!("{}{}", &code[..last], &code[last + groups..]);
    let text = format_chart_number(rounded(part, if power { decimals - digits(part).1 } else { decimals }), Some(&short));
    if text.1 { text } else { format_chart_number(value, Some(code)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Example { kind: ChartKind, categories: Vec<String>, series: Vec<ChartSeries>, options: ChartOptions }

    impl Example {
        fn new(kind: ChartKind, name: &str, rows: &[&[f64]]) -> Self {
            let series = rows.iter().map(|values| ChartSeries { values: values.to_vec(), ..Default::default() }).collect();
            Self { kind, categories: vec![name.to_owned(); rows[0].len()], series, options: ChartOptions { style: Some(ChartStyle::default()), ..Default::default() } }
        }
        fn labelled(mut self) -> Self { self.options.data_labels = Some(DataLabels { show_value: true, ..Default::default() }); self }
        fn look(&self) -> Look<'_> { Look::of(self.kind, &self.categories, &self.series, &self.options).unwrap() }
        /// The labels of the points that have one, with their values.
        fn labels(&self) -> Vec<(f64, String)> {
            let look = self.look(); let code = look.label_format(ChartAxis::Primary);
            let mut labels = Vec::new();
            for (series, entry) in self.series.iter().enumerate() { for (point, value) in entry.values.iter().enumerate() {
                if look.label(self.kind, series, point).is_none() { continue; }
                let (text, known) = shown(*value, code.as_deref()); assert!(known, "the preview does not know {code:?}"); labels.push((*value, text));
            } }
            labels
        }
    }

    fn labels(name: &str, values: &[f64]) -> Vec<String> { Example::new(ChartKind::Column, name, &[values]).labelled().labels().into_iter().map(|(_, text)| text).collect() }

    #[test]
    fn the_smallest_value_keeps_a_digit_in_the_unit_of_the_largest_or_both_go_without() {
        for (name, values, texts) in [
            ("第1期", &[250_000_000.0, 300_000.0, 80_000_000.0][..], &["250.0百万", "0.3百万", "80.0百万"][..]),
            ("Q1", &[12_000_000.0, 40_000.0], &["12.00M", "0.04M"]),
            ("Q1", &[12_000_000.0, 4_000.0], &["12,000,000", "4,000"]),
            ("Q1", &[25_000_000_000.0, 4_000_000.0, 0.0], &["25,000M", "4M", "0"]),
            ("Q1", &[-250_000_000.0, 250_000.0], &["-250.0M", "0.3M"]),
            ("Q1", &[1234.567, 0.004], &["1,234.567", "0.004"]),
            ("Q1", &[1200.0, 0.4], &["1,200.0", "0.4"]),
            ("Q1", &[5.1234, 0.02], &["5.12", "0.02"]),
            ("Q1", &[0.9123, 0.5, 0.00012], &["0.9123", "0.5000", "0.0001"]),
            ("Q1", &[0.1 + 0.2, 0.7], &["0.3", "0.7"]),
        ] { assert_eq!(labels(name, values), texts, "{values:?}"); }
    }

    #[test]
    fn very_large_and_very_small_values_have_a_unit_or_a_power_of_ten() {
        assert_eq!(labels("第1期", &[1.2e15, 3.0e14]), ["1,200兆", "300兆"]);
        assert_eq!(labels("第1期", &[1.2e12, 8.0e11]), ["1.20兆", "0.80兆"]);
        assert_eq!(labels("第1期", &[9.0e11, 8.0e11]), ["900,000百万", "800,000百万"]);
        assert_eq!(labels("Q1", &[2.5e14, 1.0e13]), ["250T", "10T"]);
        assert_eq!(labels("Q1", &[1.2e-7, 3.0e-8, 0.0]), ["1.2E-07", "3.0E-08", "0"]);
        assert_eq!(labels("Q1", &[1.0e14, 0.5]), ["1E+14", "5E-01"], "Office keeps fifteen digits");
    }

    #[test]
    fn a_half_is_rounded_away_from_zero_as_office_does_it() {
        for (value, code, text) in [(0.125, "0%", "13%"), (250.5, "0", "251"), (-250.5, "#,##0", "-251"), (1.005, "0.00", "1.01"), (0.45, "0.0", "0.5"), (999.5, "#,##0", "1,000"), (1.25e-7, "0.0E+00", "1.3E-07"), (2_500_000.0, "#,##0,,\"M\"", "3M"), (0.4, "0", "0"), (1e15, "#,##0", "1,000,000,000,000,000")] {
            assert_eq!(shown(value, Some(code)), (text.into(), true), "{value} {code}");
        }
        assert_eq!(shown(1.23456, Some("[Red]0.0")), ("1.23456".into(), false), "a format that the preview does not know leaves the number as it is");
        for code in ["$#,##0.0,,\"M\"", "[$¥-411]#,##0,"] { assert_eq!(shown(24_500_000.0, Some(code)), ("24500000".into(), false), "{code}: also where the format would drop groups of digits"); }
    }

    /// The numbers along an axis from `low` to `high`, as Office may divide it: any step of 1, 2 or 5 of a decimal place that gives 3 to 14 steps.
    fn ticks(low: f64, high: f64, code: &str) {
        let mut step = nice_step((high - low) / STEPS);
        for _ in 0..3 {
            let first = (low / step).floor(); let count = ((high - low) / step).ceil() as usize + 1;
            let texts: Vec<_> = (0..=count).map(|index| { let value = (first + index as f64) * step; let (text, known) = shown(value, Some(code)); assert!(known, "{code}"); (value, text) }).collect();
            for pair in texts.windows(2) { assert_ne!(pair[0].1, pair[1].1, "{low}..{high} by {step} in {code}"); }
            for (value, text) in &texts { assert!(value.abs() < step / 2.0 || text.chars().any(|digit| ('1'..='9').contains(&digit)), "{value} reads {text} in {code}"); }
            step = nice_step(step * 1.5);
        }
    }

    #[test]
    fn no_label_reads_zero_and_no_axis_repeats_a_number_at_any_size() {
        let mut checked = 0;
        for name in ["Q1", "第1期"] { for power in -12..15 { for first in [1.0, 1.2, 2.5, 7.0, 9.99] {
            let most = first * 10.0_f64.powi(power);
            for part in [1.0, 0.93, 0.3, 0.02, 1.2e-3, 1.0e-4, -0.5, -1.0e-3, 0.0] {
                let values = [most, most * part, most * 0.8];
                for kind in [ChartKind::Column, ChartKind::StackedColumn, ChartKind::Line, ChartKind::Radar, ChartKind::Scatter] {
                    let mut example = Example::new(kind, name, &[&values, &[most * 0.4, most * 0.1, most * part.abs()]]);
                    if kind == ChartKind::Scatter { example.categories = (1..=3).map(|value| (f64::from(value) * most).to_string()).collect(); }
                    for example in [example.clone(), example.labelled()] {
                        for (value, text) in if example.options.data_labels.is_some() { example.labels() } else { Vec::new() } {
                            assert!(value == 0.0 || text.chars().any(|digit| ('1'..='9').contains(&digit)), "{kind:?} {values:?}: {value} reads {text}");
                        }
                        let look = example.look(); let reach = look.reach(ChartAxis::Primary);
                        let (low, high) = reach.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| (low.min(*value), high.max(*value)));
                        // Values close together far from zero may have an axis of their own, and bars stand on zero.
                        let near = !matches!(kind, ChartKind::Column | ChartKind::StackedColumn) && high - low <= largest(reach) / 6.0;
                        let (low, high) = if near { (low, high) } else { (low.min(0.0), high.max(0.0)) };
                        ticks(low, high, &look.axis_format(ChartAxis::Primary).0);
                        if kind == ChartKind::Scatter { ticks(0.0, most * 3.0, look.x_format().as_deref().unwrap_or("General")); }
                        checked += 1;
                    }
                }
            }
        } } }
        assert_eq!(checked, 2 * 27 * 5 * 9 * 5 * 2);
    }

    #[test]
    fn the_powers_along_a_logarithmic_axis_all_read_differently() {
        for base in [2.0, 2.5, 3.0, 10.0, 16.0, 100.0, 1000.0] { for power in -12..14 { for decades in [1, 4, 9] {
            let (low, high) = (3.0 * 10.0_f64.powi(power), (3.0 * 10.0_f64.powi(power + decades)).min(9.0e14));
            let mut example = Example::new(ChartKind::Line, "Q1", &[&[low, high]]); example.options.primary_axis.log_base = Some(base);
            let (code, _) = example.look().axis_format(ChartAxis::Primary);
            let exponent = |value: f64| value.ln() / base.ln();
            let texts: Vec<_> = (exponent(low).floor() as i32..=exponent(high).ceil() as i32).map(|power| shown(base.powi(power), Some(&code)).0).collect();
            assert!(texts.windows(2).all(|pair| pair[0] != pair[1]) && texts.iter().all(|text| text.chars().any(|digit| ('1'..='9').contains(&digit))), "base {base}, {low} to {high}, {code}: {texts:?}");
        } } }
    }

    #[test]
    fn an_axis_counts_in_the_unit_of_the_labels_beside_it_and_from_the_start_that_the_author_gave_it() {
        let axis = |example: &Example| example.look().axis_format(ChartAxis::Primary).0;
        let values: &[f64] = &[12_000_000.0, 4_000.0];
        assert!(axis(&Example::new(ChartKind::Column, "Q1", &[values])).contains('M'));
        assert_eq!(axis(&Example::new(ChartKind::Column, "Q1", &[values]).labelled()), "#,##0", "the labels go without a unit, and so does the axis");
        let mut start = Example::new(ChartKind::Column, "Q1", &[&[1500.0, 2400.0]]);
        start.options.primary_axis = AxisOptions { min: Some(1000.25), major_unit: Some(500.0), ..Default::default() };
        assert_eq!(axis(&start), "#,##0.00");
        let mut part = Example::new(ChartKind::PercentStackedColumn, "Q1", &[&[1.0, 2.0], &[99.0, 98.0]]);
        assert_eq!(axis(&part), "0%");
        part.options.primary_axis.max = Some(0.05);
        assert_eq!(axis(&part), "0.0%");
    }

    #[test]
    fn the_share_of_a_thin_slice_keeps_a_digit() {
        let code = |values: &[f64], labels: DataLabels| { let mut example = Example::new(ChartKind::Pie, "Q1", &[values]); example.options.data_labels = Some(labels); example.look().label_format(ChartAxis::Primary).unwrap() };
        let percent = DataLabels { show_percent: true, ..Default::default() };
        assert_eq!(code(&[50.0, 30.0, 20.0], percent.clone()), "0%");
        assert_eq!(code(&[997.0, 3.0], percent.clone()), "0.0%");
        assert_eq!(code(&[999_999.0, 1.0], percent.clone()), "0%", "a slice of a ten thousandth of a percent has no label");
        assert_eq!(code(&[999_999.0, 1.0], DataLabels { show_category_name: true, ..percent }), "0.0000%", "with a name it has one");
    }
}
