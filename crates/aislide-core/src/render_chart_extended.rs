//! The preview of the styled `chartEx` kinds. A waterfall, a histogram, a funnel and a box plot stand on the axes of the other charts with marks of
//! their own; a treemap and a sunburst fill their whole area.
use super::{plain, Anchor, Area, Board, Sector};
use crate::{chart_style::{decimals, places, shown, Look, Paint, BOX_FILL, FUNNEL_GAP}, model::{chart_format::{format_chart_number, AxisLabelPosition, AxisOptions, BoxWhiskerOptions, ChartAxis, DataLabels, LabelPosition, ParentLabelLayout}, ChartKind, ChartOptions, ChartSeries}, render::{hierarchy_tree, histogram_bins, sample_quantile, HierarchyNode}, Result};
use std::f64::consts::TAU;

/// Marks that do not simply start at zero: where each one begins and ends, how it is painted, and the gap between two of them in percent of their width.
pub(super) struct Marks<'a> { pub spans: Vec<[f64; 2]>, pub paints: Vec<Paint<'a>>, pub gap: f64, pub form: Form }
pub(super) enum Form { Steps, Bins, Funnel, Boxes { spreads: Vec<Spread>, mean_line: bool, mean_marker: bool } }

/// What a box shows of its samples, and the samples that are drawn as points.
pub(super) struct Spread { low: f64, first: f64, median: f64, third: f64, high: f64, mean: f64, points: Vec<f64>, range: [f64; 2] }

impl Spread {
    fn of(samples: &[f64], options: &BoxWhiskerOptions) -> Self {
        let mut sorted = samples.to_vec(); sorted.sort_by(f64::total_cmp);
        let [first, median, third] = [0.25, 0.5, 0.75].map(|share| sample_quantile(&sorted, share, options.quartile_method));
        let reach = (third - first) * 1.5; let inside = |value: &f64| *value >= first - reach && *value <= third + reach;
        Self {
            first, median, third, mean: samples.iter().sum::<f64>() / samples.len() as f64,
            low: sorted.iter().copied().find(|value| inside(value)).unwrap_or(median), high: sorted.iter().rev().copied().find(|value| inside(value)).unwrap_or(median),
            points: sorted.iter().copied().filter(|value| if inside(value) { options.nonoutliers } else { options.outliers }).collect(),
            range: [sorted[0], sorted[sorted.len() - 1]],
        }
    }
}

impl<'a> Board<'a, '_, '_> {
    pub(super) fn extended(&mut self, area: Area) -> Result<()> {
        let look = self.look;
        if look.options.hierarchy.is_some() { return self.hierarchy(area); }
        let entry = &look.series[0]; let solid = Paint::solid(&entry.color);
        let (mut kind, mut categories, mut values) = (ChartKind::Column, look.categories.to_vec(), entry.values.clone());
        let mut options = ChartOptions { style: look.options.style.clone(), ..Default::default() };
        options.primary_axis = AxisOptions { number_format: Some(look.axis_format(ChartAxis::Primary).0), label_position: (!look.value_axis()).then_some(AxisLabelPosition::Hidden), ..Default::default() };
        let label = |position: Option<LabelPosition>| look.mark_labels().map(|_| DataLabels { show_value: true, position, number_format: look.label_format(ChartAxis::Primary), ..Default::default() });
        let marks = match look.kind {
            ChartKind::Waterfall => {
                let mut level = 0.0;
                let spans = values.iter().enumerate().map(|(point, value)| { let from = if look.total(point) { 0.0 } else { level }; level = from + value; [from, level] }).collect();
                options.data_labels = label(None);
                Marks { spans, paints: (0..values.len()).map(|point| look.step(point)).collect(), gap: look.step_gap(), form: Form::Steps }
            }
            ChartKind::Histogram => {
                (categories, values) = look.options.histogram.as_ref().map(histogram_bins).unwrap_or_default().into_iter().unzip();
                categories = bin_names(&categories);
                Marks { spans: values.iter().map(|count| [0.0, *count]).collect(), paints: vec![solid; values.len()], gap: 0.0, form: Form::Bins }
            }
            ChartKind::Funnel => {
                kind = ChartKind::Bar; options.category_axis.reverse = true.into(); options.data_labels = label(Some(LabelPosition::Center));
                // The widest bar fills the frame.
                let half = values.iter().copied().fold(0.0, f64::max) / 2.0;
                options.primary_axis = AxisOptions { min: Some(-half), max: Some(half), label_position: Some(AxisLabelPosition::Hidden), ..Default::default() };
                Marks { spans: values.iter().map(|value| [-value / 2.0, value / 2.0]).collect(), paints: vec![look.body(); values.len()], gap: FUNNEL_GAP * 100.0, form: Form::Funnel }
            }
            _ => {
                let Some(statistics) = &look.options.box_whisker else { return Ok(()); };
                // Boxes stand on an axis that may start near them, as lines do.
                kind = ChartKind::Line;
                let spreads: Vec<_> = statistics.samples.iter().map(|samples| Spread::of(samples, statistics)).collect();
                values = spreads.iter().map(|spread| spread.median).collect();
                Marks { spans: spreads.iter().map(|spread| spread.range).collect(), paints: vec![solid; spreads.len()], gap: 100.0, form: Form::Boxes { spreads, mean_line: statistics.mean_line, mean_marker: statistics.mean_marker } }
            }
        };
        let series = [ChartSeries { name: entry.name.clone(), values, color: entry.color.clone(), ..Default::default() }];
        let look = Look { kind, categories: &categories, series: &series, options: &options, style: look.style };
        let mut board = Board { look, formats: Board::formats(look), scene: &mut *self.scene, id: self.id, size: self.size, taken: std::mem::take(&mut self.taken), left_out: 0, measured: std::mem::take(&mut self.measured), marks: Some(marks) };
        board.cartesian(area)?;
        let left_out = board.left_out; self.left_out += left_out;
        Ok(())
    }

    /// Draws the marks into the areas that the plot gives them; `level` is the height of a value.
    pub(super) fn draw_marks(&mut self, marks: &Marks<'_>, areas: &[Area], level: &dyn Fn(f64) -> f64) {
        let (page, ink) = (Paint::solid(self.look.page()), Paint::faint(self.look.ink(), 0.45));
        let middle = |area: &Area| (area.left + area.right) / 2.0;
        match &marks.form {
            Form::Boxes { spreads, mean_line, mean_marker } => {
                for ((spread, area), paint) in spreads.iter().zip(areas).zip(&marks.paints) {
                    let (line, x, cap) = (Some((*paint, 2.0)), middle(area), area.width() / 4.0);
                    let body = Area { top: level(spread.third), bottom: level(spread.first), ..*area };
                    for (end, side) in [(level(spread.high), body.top), (level(spread.low), body.bottom)] { self.path(&format!("M{:.2} {end:.2}H{:.2}M{x:.2} {end:.2}V{side:.2}", x - cap, x + cap), None, line, None); }
                    self.path(&body.path(), Some(Paint { alpha: BOX_FILL, ..*paint }), line, None);
                    let y = level(spread.median); self.path(&format!("M{:.2} {y:.2}H{:.2}", area.left, area.right), None, line, None);
                    for value in &spread.points { self.dot((x, level(*value)), 3.0, *paint, false); }
                    if *mean_marker { let (y, arm) = (level(spread.mean), 4.0); self.path(&format!("M{:.2} {:.2}L{:.2} {:.2}M{:.2} {:.2}L{:.2} {:.2}", x - arm, y - arm, x + arm, y + arm, x - arm, y + arm, x + arm, y - arm), None, line, None); }
                }
                if *mean_line && spreads.len() > 1 {
                    let path: String = spreads.iter().zip(areas).enumerate().map(|(index, (spread, area))| format!("{}{:.2} {:.2}", if index == 0 { 'M' } else { 'L' }, middle(area), level(spread.mean))).collect();
                    self.path(&path, None, Some((marks.paints[0], 2.0)), None);
                }
            }
            form => {
                // Thin lines carry the level that one step reaches to the next one.
                if matches!(form, Form::Steps) { for (pair, span) in areas.windows(2).zip(&marks.spans) { let y = level(span[1]); self.path(&format!("M{:.2} {y:.2}H{:.2}", pair[0].right, pair[1].left), None, Some((ink, 1.0)), None); } }
                for (area, paint) in areas.iter().zip(&marks.paints) { if area.right - area.left > 0.01 && area.bottom - area.top > 0.01 { self.path(&area.path(), Some(*paint), matches!(form, Form::Bins).then_some((page, 1.0)), None); } }
            }
        }
    }

    fn hierarchy(&mut self, area: Area) -> Result<()> {
        let look = self.look; let Some(hierarchy) = &look.options.hierarchy else { return Ok(()); };
        let tree = hierarchy_tree(&hierarchy.paths, &look.series[0].values);
        if look.kind == ChartKind::Sunburst {
            let ring = area.width().min(area.height()) / 2.0 / (hierarchy.paths[0].len() as f64 + 0.9);
            return self.rings(&tree.children, None, Sector { center: ((area.left + area.right) / 2.0, (area.top + area.bottom) / 2.0), hole: ring * 0.9, radius: ring * 1.9, from: 0.0, to: TAU });
        }
        let (layout, ink, page) = (look.parent_labels(), look.part_ink(), Paint::solid(look.page()));
        let (line, pad) = (self.line(), self.size * 0.45);
        let format = look.label_format(ChartAxis::Primary);
        for (branch, room) in squares(&tree.children, area) {
            let (node, paint) = (&tree.children[branch], look.branch(branch));
            let named = layout != Some(ParentLabelLayout::None) && room.height() >= line * 1.5 && room.width() >= self.size * 2.0;
            let mut inner = room;
            if named && layout == Some(ParentLabelLayout::Banner) { inner.top += line * 1.35; self.path(&room.path(), Some(paint), None, None); }
            let mut parts = Vec::new(); leaves(node, inner, &mut parts);
            for (_, place) in &parts { self.path(&place.path(), Some(paint), Some((page, 1.0)), None); }
            self.path(&room.path(), None, Some((page, 3.0)), None);
            let heading = Area { bottom: room.top + line * 1.35, ..room };
            if named { let name = self.shorten(&plain(&node.name), room.width() - pad * 2.0); self.write(&name, room.left + pad, room.top + line * 0.7, Anchor::Start, ink, false)?; }
            for (leaf, place) in parts {
                // A name that lies over the parts takes its line from those below it.
                let top = if named && inner.top == room.top && place.meets(&heading) { heading.bottom } else { place.top };
                let limit = ((place.bottom - top - pad * 0.7) / line).max(0.0) as usize;
                let text = format!("{}, {}", plain(&leaf.name), shown(leaf.value, format.as_deref()).0);
                match if limit > 0 { self.wrap(&text, place.width() - pad * 2.0, limit) } else { None } {
                    Some(lines) => for (index, text) in lines.iter().enumerate() { self.write(text, place.left + pad, top + pad * 0.5 + (index as f64 + 0.5) * line, Anchor::Start, ink, false)?; },
                    None => self.left_out += 1,
                }
            }
        }
        Ok(())
    }

    /// One ring of a sunburst and then the rings around it. The parts of a branch keep its color.
    fn rings(&mut self, nodes: &[HierarchyNode], branch: Option<usize>, ring: Sector) -> Result<()> {
        let (look, line) = (self.look, self.line()); let total: f64 = nodes.iter().map(|node| node.value).sum(); let mut from = ring.from;
        for index in falling(nodes) {
            let (node, branch) = (&nodes[index], branch.unwrap_or(index));
            let part = Sector { from, to: from + (ring.to - ring.from) * node.value / total, ..ring }; from = part.to;
            self.path(&part.path(), Some(look.branch(branch)), Some((Paint::solid(look.page()), 2.0)), None);
            let name = plain(&node.name); let middle = part.at((part.from + part.to) / 2.0, (ring.hole + ring.radius) / 2.0);
            // One line, or the narrowest two that the name breaks into.
            let mut lines = vec![name.clone()]; let whole = self.extent(&name, false); let mut wide = whole;
            if !part.holds(middle, (wide / 2.0, self.size * 0.5)) { for share in [0.5, 0.6, 0.7, 0.8] { if let Some(two) = self.wrap(&name, whole * share + 1.0, 2) { lines = two; wide = whole * share; break; } } }
            if part.holds(middle, (wide / 2.0, lines.len() as f64 * line / 2.0)) { self.block(&lines, middle.0, middle.1, Anchor::Middle, look.part_ink())?; } else { self.left_out += 1; }
            if !node.children.is_empty() { self.rings(&node.children, Some(branch), Sector { hole: ring.radius, radius: ring.radius * 2.0 - ring.hole, ..part })?; }
        }
        Ok(())
    }
}

/// The names of the bins of a histogram. An end is that of the next bin too, so all of them are rounded alike: to what tells the ends of the
/// narrowest bin apart, for a third of something would fill the axis with digits. Ends that have hardly more decimals keep them all.
fn bin_names(names: &[String]) -> Vec<String> {
    let digit = |character: char| character.is_ascii_digit() || matches!(character, '.' | '-');
    let mut ends: Vec<f64> = names.iter().flat_map(|name| name.split(|character| !digit(character))).filter_map(|part| part.parse().ok()).collect();
    ends.sort_by(f64::total_cmp);
    let far = ends.iter().fold(0.0_f64, |far, end| far.max(end.abs()));
    let narrowest = ends.windows(2).map(|pair| pair[1] - pair[0]).filter(|width| *width > far * 1e-12).fold(f64::INFINITY, f64::min);
    let least = if narrowest.is_finite() { (1.0 - narrowest.log10()).ceil().clamp(2.0, 9.0) as usize } else { places(far) + 2 };
    let all = ends.iter().map(|end| decimals(*end)).max().unwrap_or(0);
    let digits = if all <= least + 2 { all } else { least };
    names.iter().map(|name| {
        let (mut text, mut number) = (String::new(), String::new());
        for character in name.chars().map(Some).chain([None]) {
            if let Some(character) = character.filter(|character| digit(*character)) { number.push(character); continue; }
            match number.parse::<f64>() { Ok(value) => text.push_str(&format_chart_number((value * 10.0_f64.powi(digits as i32)).round() / 10.0_f64.powi(digits as i32), None).0), Err(_) => text.push_str(&number) }
            number.clear(); text.extend(character);
        }
        text
    }).collect()
}

/// The order in which Office lays out the parts of a hierarchy: the largest first.
fn falling(nodes: &[HierarchyNode]) -> Vec<usize> {
    let mut order: Vec<_> = (0..nodes.len()).collect(); order.sort_by(|first, second| nodes[*second].value.total_cmp(&nodes[*first].value)); order
}

fn leaves<'n>(node: &'n HierarchyNode, area: Area, parts: &mut Vec<(&'n HierarchyNode, Area)>) {
    if node.children.is_empty() { parts.push((node, area)); return; }
    for (index, room) in squares(&node.children, area) { leaves(&node.children[index], room, parts); }
}

/// Divides an area in proportion to the values into rectangles that are as square as they get: rows along the shorter side, each with as many parts as
/// make its longest rectangle shorter.
fn squares(nodes: &[HierarchyNode], area: Area) -> Vec<(usize, Area)> {
    let order = falling(nodes); let value = |at: usize| nodes[order[at]].value;
    let (mut rest, mut first, mut left, mut parts) = (area, 0, (0..order.len()).map(value).sum::<f64>(), Vec::new());
    while first < order.len() {
        let (width, height) = (rest.width(), rest.height()); let (side, unit) = (width.min(height), width * height / left);
        let sum = |count: usize| (first..first + count).map(value).sum::<f64>();
        let stretch = |count: usize| { let thick = sum(count) * unit / side; [value(first), value(first + count - 1)].map(|part| { let long = part * unit / thick; (long / thick).max(thick / long) }).into_iter().fold(0.0, f64::max) };
        let mut count = 1; while first + count < order.len() && stretch(count + 1) <= stretch(count) { count += 1; }
        let thick = sum(count) * unit / side; let mut at = 0.0;
        for index in first..first + count {
            let long = value(index) * unit / thick;
            parts.push((order[index], if width >= height { Area { left: rest.left, top: rest.top + at, right: rest.left + thick, bottom: rest.top + at + long } } else { Area { left: rest.left + at, top: rest.top, right: rest.left + at + long, bottom: rest.top + thick } }));
            at += long;
        }
        left -= sum(count); first += count;
        if width >= height { rest.left += thick; } else { rest.top += thick; }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_treemap_fills_its_area_in_proportion_to_the_values() {
        let node = |value: f64| HierarchyNode { value, ..Default::default() };
        let nodes = [node(10.0), node(40.0), node(25.0), node(15.0), node(10.0)];
        let area = Area { left: 20.0, top: 10.0, right: 620.0, bottom: 410.0 };
        let parts = squares(&nodes, area);
        assert_eq!(parts[0].0, 1, "the largest part comes first");
        for (index, part) in &parts {
            let share = (part.right - part.left) * (part.bottom - part.top) / 240_000.0;
            assert!((share - nodes[*index].value / 100.0).abs() < 1e-9, "{index}: {share}");
            assert!(part.left >= 20.0 - 1e-6 && part.top >= 10.0 - 1e-6 && part.right <= 620.0 + 1e-6 && part.bottom <= 410.0 + 1e-6);
            let (width, height) = (part.width(), part.height()); assert!((width / height).max(height / width) < 3.0, "{index}: {width} x {height}");
        }
        assert!(parts.iter().enumerate().all(|(at, (_, part))| parts[at + 1..].iter().all(|(_, other)| (part.right.min(other.right) - part.left.max(other.left)).min(part.bottom.min(other.bottom) - part.top.max(other.top)) < 1e-6)), "no two parts overlap");
    }

    #[test]
    fn the_ends_of_a_bin_have_only_the_decimals_that_tell_them_apart() {
        for (names, shown) in [
            (&["[1, 3.3333333333333335]", "(3.3333333333333335, 5.666666666666667]"][..], &["[1, 3.33]", "(3.33, 5.67]"][..]),
            (&["(-0.0123, -0.0042000000000000001)"], &["(-0.0123, -0.0042)"]),
            (&["<=1200", "(1200, 1300]", ">8500.5"], &["<=1200", "(1200, 1300]", ">8500.5"]),
            // The first and the last bin have one end only. It is that of their neighbor.
            (&["<=0.002", "(0.002, 0.004]", "(0.004, 0.006]", "(0.006, 0.008]", ">0.008"], &["<=0.002", "(0.002, 0.004]", "(0.004, 0.006]", "(0.006, 0.008]", ">0.008"]),
            (&["<=1.125", "(1.125, 2.25]", "(2.25, 3.375]", ">3.375"], &["<=1.125", "(1.125, 2.25]", "(2.25, 3.375]", ">3.375"]),
            (&["<=0.33333333333333331", "(0.33333333333333331, 0.66666666666666663]"], &["<=0.33", "(0.33, 0.67]"]),
            (&["<=0.0004", ">0.0004"], &["<=0.0004", ">0.0004"]),
        ] { assert_eq!(bin_names(&names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>()), shown); }
    }

    #[test]
    fn a_box_shows_the_quartiles_and_keeps_the_outliers_apart() {
        let options = BoxWhiskerOptions { samples: Vec::new(), quartile_method: crate::model::chart_format::QuartileMethod::Inclusive, mean_line: false, mean_marker: true, nonoutliers: false, outliers: true };
        let spread = Spread::of(&[5.0, 1.0, 2.0, 3.0, 4.0, 30.0], &options);
        assert_eq!((spread.low, spread.first, spread.median, spread.third, spread.high), (1.0, 2.25, 3.5, 4.75, 5.0));
        assert_eq!((spread.points.as_slice(), spread.range, spread.mean), ([30.0].as_slice(), [1.0, 30.0], 7.5));
    }
}
