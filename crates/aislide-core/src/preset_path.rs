//! The outlines of the presets of PowerPoint that the model has neither as a shape nor nearly (`native::nearest_outline`): a ring, a moon, a
//! brace, a curved arrow. A shape with one of them and without a text is read as a polygon with the path that is drawn here. The formulas are meant to
//! be those of the preset shapes of ECMA-376 (`presetShapeDefinitions.xml`). They were written from memory and not held against that file yet. They
//! count in 100,000ths of the shorter side of the frame and in 60,000ths of a degree. Here a length is in the unit of the frame, and an angle in
//! degrees, clockwise from the right.

use crate::{model::Element, native::{A, child}, vector::{PathCommand, VectorPath}};
use roxmltree::Node;

/// Whether the outline of a preset does not come back to its start, as that of a brace does not. Its line is open, and its fill is not.
pub(crate) fn is_open(geometry: Node<'_, '_>) -> bool { geometry.has_tag_name((A, "prstGeom")) && matches!(geometry.attribute("prst"), Some("arc" | "leftBracket" | "rightBracket" | "leftBrace" | "rightBrace" | "bracketPair" | "bracePair")) }

/// Whether the inner side of a preset is darker than its outer one. The path here has one color.
pub(crate) fn is_shaded(geometry: Node<'_, '_>) -> bool { matches!(geometry.attribute("prst"), Some("curvedRightArrow" | "curvedLeftArrow" | "curvedUpArrow" | "curvedDownArrow")) }

/// The outline of the shape with these properties in a frame of this size, or `None` where its preset has none here. `filled` tells whether the
/// shape has a fill (`vector::close`).
pub(crate) fn read(properties: Node<'_, '_>, size: [f64; 2], filled: bool) -> Option<VectorPath> {
    let geometry = child(properties, A, "prstGeom")?;
    let mut given = Vec::new();
    for guide in child(geometry, A, "avLst").into_iter().flat_map(|list| list.children()).filter(|node| node.is_element()) {
        // The only adjustment of a preset may have no number.
        let index = match guide.attribute("name")?.strip_prefix("adj")? { "" => 1, index => index.parse().ok()? };
        given.push((index, guide.attribute("fmla")?.strip_prefix("val ")?.trim().parse::<f64>().ok()?));
    }
    let mut pen = Pen { size, at: [0.0; 2], mirrored: false, upright: false, commands: Vec::new() };
    draw(&mut pen, geometry.attribute("prst")?, |index: usize, default: f64| given.iter().find(|(place, _)| *place == index).map_or(default, |(_, value)| *value), filled)?;
    let path = VectorPath { commands: crate::vector::close(pen.commands, filled) };
    path.validate().ok().map(|_| path)
}

/// Whether a polygon has the outline that its preset has in the size that the polygon has now.
pub(crate) fn fits(properties: Node<'_, '_>, element: &Element, filled: bool) -> bool {
    let Element::Polygon { width, height, points, .. } = element else { return true };
    read(properties, [*width, *height], filled).is_some_and(|path| {
        let own = path.points();
        own.len() == points.len() && own.iter().flatten().zip(points.iter().flatten()).all(|(own, point)| (own - point).abs() < 1e-5)
    })
}

/// Draws the contours of a shape. The origin is the top left corner of its frame. A mirrored one has it on the right, and an upright one goes
/// down where the pen goes to the right.
struct Pen { size: [f64; 2], at: [f64; 2], mirrored: bool, upright: bool, commands: Vec<PathCommand> }

/// The point of an ellipse around the origin on a ray with this angle.
fn on_ellipse([across, down]: [f64; 2], angle: f64) -> [f64; 2] { let [x, y] = parameter([across, down], angle); [across * x, down * y] }

/// The same with radii of one: the cosine and the sine of the parameter of the ellipse there.
fn parameter([across, down]: [f64; 2], angle: f64) -> [f64; 2] {
    let (sine, cosine) = crate::model::direction(angle);
    let (x, y) = (down * cosine, across * sine);
    [x / x.hypot(y), y / x.hypot(y)]
}

/// Where a line cuts an ellipse around the origin, next to the second of the two points that it goes through. A line that misses the ellipse
/// gives the place where it is nearest.
fn cut(radii: [f64; 2], points: [[f64; 2]; 2]) -> [f64; 2] {
    // The ellipse is a circle of the radius one in these units.
    let [from, to] = points.map(|[x, y]| [x / radii[0], y / radii[1]]);
    let length = (to[0] - from[0]).hypot(to[1] - from[1]);
    let step = [(to[0] - from[0]) / length, (to[1] - from[1]) / length];
    let along = to[0] * step[0] + to[1] * step[1];
    let near = [to[0] - along * step[0], to[1] - along * step[1]];
    let reach = (1.0 - near[0] * near[0] - near[1] * near[1]).max(0.0).sqrt().copysign(along);
    [(near[0] + reach * step[0]) * radii[0], (near[1] + reach * step[1]) * radii[1]]
}

impl Pen {
    /// A place in parts of the frame, as fine as AISlide writes it. The last digits of a sine differ between systems, and these do not.
    fn part(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let part = |value: f64, size: f64| ((value / size).clamp(0.0, 1.0) * 1e6).round() / 1e6 + 0.0;
        let [x, y] = [part(if self.mirrored { self.size[0] - x } else { x }, self.size[0]), part(y, self.size[1])];
        if self.upright { [y, x] } else { [x, y] }
    }

    /// Goes straight to a point, or begins a contour there. A pen that is there already stays.
    fn to(&mut self, point: [f64; 2]) {
        self.at = point;
        let point = self.part(point);
        match self.commands.last() {
            None | Some(PathCommand::Close) => self.commands.push(PathCommand::Move { point }),
            Some(PathCommand::Move { point: place } | PathCommand::Line { point: place } | PathCommand::Cubic { point: place, .. }) if *place == point => {}
            Some(_) => self.commands.push(PathCommand::Line { point }),
        }
    }

    /// Ends a contour, or drops one after the first that is too small to be seen, such as the hole of a ring that is as wide as it can be.
    fn close(&mut self) {
        let start = self.commands.iter().rposition(|command| matches!(command, PathCommand::Move { .. })).unwrap_or(0);
        let points = VectorPath { commands: self.commands[start..].to_vec() }.points();
        let area: f64 = points.iter().zip(points.iter().cycle().skip(1)).map(|(point, next)| point[0] * next[1] - next[0] * point[1]).sum();
        if start > 0 && area.abs() < 1e-5 { self.commands.truncate(start); } else { self.commands.push(PathCommand::Close); }
    }
    fn contour(&mut self, points: &[[f64; 2]]) { for point in points { self.to(*point); } self.close(); }

    /// Goes on along an ellipse with these radii (`arcTo`). The curve is divided at its axes, so that its control points stay in the frame. A flat
    /// ellipse is a line, as at the end of a bracket with square corners.
    fn arc(&mut self, radii: [f64; 2], start: f64, sweep: f64) {
        if radii.iter().all(|radius| *radius <= 0.0) { return; }
        if radii.iter().any(|radius| *radius <= 0.0) {
            let [from, to] = [start, start + sweep].map(|angle| { let (sine, cosine) = crate::model::direction(angle); [radii[0].max(0.0) * cosine, radii[1].max(0.0) * sine] });
            return self.to([self.at[0] + to[0] - from[0], self.at[1] + to[1] - from[1]]);
        }
        let (from, end) = (on_ellipse(radii, start), start + sweep);
        let middle = [self.at[0] - from[0], self.at[1] - from[1]];
        let mut angle = start;
        while (end - angle) * sweep.signum() > 1e-6 {
            let next = if sweep > 0.0 { (((angle / 90.0 + 1e-9).floor() + 1.0) * 90.0).min(end) } else { (((angle / 90.0 - 1e-9).ceil() - 1.0) * 90.0).max(end) };
            let [from, to] = [angle, next].map(|angle| parameter(radii, angle));
            let reach = 4.0 / 3.0 * ((from[0] * to[1] - from[1] * to[0]).atan2(from[0] * to[0] + from[1] * to[1]) / 4.0).tan();
            let place = |x: f64, y: f64| [middle[0] + radii[0] * x, middle[1] + radii[1] * y];
            self.at = place(to[0], to[1]);
            let [control1, control2, point] = [place(from[0] - reach * from[1], from[1] + reach * from[0]), place(to[0] + reach * to[1], to[1] - reach * to[0]), self.at].map(|point| self.part(point));
            self.commands.push(PathCommand::Cubic { control1, control2, point });
            angle = next;
        }
    }

    /// A whole ellipse. One that goes the other way around is a hole in what it stands in.
    fn ellipse(&mut self, middle: [f64; 2], radii: [f64; 2], hole: bool) {
        if radii.iter().any(|radius| *radius <= 0.0) { return; }
        self.to([middle[0] - radii[0], middle[1]]);
        self.arc(radii, 180.0, if hole { -360.0 } else { 360.0 });
        self.close();
    }
}

/// Draws a preset. `given` answers one of its adjustments, or else the default.
fn draw(pen: &mut Pen, preset: &str, given: impl Fn(usize, f64) -> f64, filled: bool) -> Option<()> {
    let [w, h] = pen.size;
    let (side, x, y) = (w.min(h), w / 2.0, h / 2.0);
    let bounded = |index: usize, default: f64, most: f64| given(index, default).clamp(0.0, most.max(0.0));
    let long = |value: f64| side * value / 100_000.0;
    let share = |value: f64| value / 100_000.0;
    // The head and the shaft of an arrow, and the length of its tip, from the adjustments that all bent arrows have in common.
    let arrow = |default: f64, most: f64| { let head = bounded(2, default, most); (long(head), long(bounded(1, default, 2.0 * head)), head) };
    match preset {
        // Rings and bars without a width have nothing to fill.
        "donut" | "noSmoking" | "frame" | "mathEqual" if given(1, 1.0) <= 0.0 => return None,
        "donut" => { let ring = long(bounded(1, 25_000.0, 50_000.0)); pen.ellipse([x, y], [x, y], false); pen.ellipse([x, y], [x - ring, y - ring], true); }
        "noSmoking" => {
            let ring = long(bounded(1, 18_750.0, 50_000.0));
            let inner = [x - ring, y - ring];
            pen.ellipse([x, y], [x, y], false);
            if inner.iter().any(|radius| *radius <= 0.0) { return Some(()); }
            // The bar runs from the top left to the bottom right and is as wide as the ring.
            let bar = h.atan2(w).to_degrees();
            let across = on_ellipse(inner, bar);
            let half = (ring / 2.0).atan2(across[0].hypot(across[1])).to_degrees();
            for start in [bar - half, bar - half - 180.0] { let from = on_ellipse(inner, start); pen.to([x + from[0], y + from[1]]); pen.arc(inner, start, 2.0 * half - 180.0); pen.close(); }
        }
        "pie" | "chord" | "arc" | "blockArc" => {
            let defaults = match preset { "pie" => [0.0, 16_200_000.0], "chord" => [2_700_000.0, 16_200_000.0], "arc" => [16_200_000.0, 0.0], _ => [10_800_000.0, 0.0] };
            let [start, end] = [0, 1].map(|index| bounded(index + 1, defaults[index], 21_599_999.0) / 60_000.0);
            let sweep = if end > start { end - start } else { end - start + 360.0 };
            let ray = |radii: [f64; 2], angle: f64| { let point = on_ellipse(radii, angle); [x + point[0], y + point[1]] };
            pen.to(ray([x, y], start)); pen.arc([x, y], start, sweep);
            match preset {
                "blockArc" => { let ring = long(bounded(3, 25_000.0, 50_000.0)); let inner = [x - ring, y - ring]; if inner.iter().all(|radius| *radius > 0.0) { pen.to(ray(inner, end)); pen.arc(inner, end, -sweep); } else { pen.to([x, y]); } }
                "arc" if !filled => return Some(()),
                "pie" | "arc" => pen.to([x, y]),
                _ => {}
            }
            pen.close();
        }
        "pieWedge" => { pen.to([0.0, h]); pen.arc([w, h], 180.0, 90.0); pen.to([w, h]); pen.close(); }
        "frame" => {
            let edge = long(bounded(1, 12_500.0, 50_000.0));
            pen.contour(&[[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]);
            if edge * 2.0 < side { pen.contour(&[[edge, edge], [edge, h - edge], [w - edge, h - edge], [w - edge, edge]]); }
        }
        "halfFrame" => {
            let across = long(bounded(2, 33_333.0, 100_000.0 * w / side));
            let down = long(bounded(1, 33_333.0, 100_000.0 * (h - h * across / w) / side));
            pen.contour(&[[0.0, 0.0], [w, 0.0], [w - down * w / h, down], [across, down], [across, h - across * h / w], [0.0, h]]);
        }
        "corner" => { let (up, across) = (long(bounded(1, 50_000.0, 100_000.0 * h / side)), long(bounded(2, 50_000.0, 100_000.0 * w / side))); pen.contour(&[[0.0, 0.0], [across, 0.0], [across, h - up], [w, h - up], [w, h], [0.0, h]]); }
        "diagStripe" => { let at = share(bounded(1, 50_000.0, 100_000.0)); pen.contour(&[[0.0, h * at], [w * at, 0.0], [w, 0.0], [0.0, h]]); }
        "lightningBolt" => {
            const BOLT: [[f64; 2]; 11] = [[8472.0, 0.0], [12860.0, 6080.0], [11050.0, 6797.0], [16577.0, 12007.0], [14767.0, 12877.0], [21600.0, 21600.0], [10012.0, 14915.0], [12222.0, 13987.0], [5022.0, 9705.0], [7602.0, 8382.0], [0.0, 3890.0]];
            pen.contour(&BOLT.map(|point| [point[0] / 21600.0 * w, point[1] / 21600.0 * h]));
        }
        "moon" => {
            // The inner edge is a part of a circle through both tips in a frame of 1 x 2, where the outer one is a half circle.
            let edge = share(bounded(1, 50_000.0, 87_500.0));
            let middle = (2.0 - edge * edge) / (2.0 - 2.0 * edge);
            let tip = y.atan2((1.0 - middle) * w).to_degrees();
            pen.to([w, h]); pen.arc([w, y], 90.0, 180.0); pen.arc([(middle - edge) * w, (middle - edge) * y], 360.0 - tip, 2.0 * tip - 360.0);
            pen.close();
        }
        "sun" => {
            let reach = 50_000.0 - given(1, 25_000.0).clamp(12_500.0, 46_875.0);
            let [near, aside] = [30_274.0, 12_540.0].map(|part| (50_000.0 - reach * part / 32_768.0) * 0.75);
            // A ray to the right and one to the bottom right, from the middle. The others are these after a quarter turn, and so on.
            let mut rays = [[50_000.0, 0.0], [50_000.0 - near, 37_500.0 - aside], [50_000.0 - near, aside - 37_500.0], [35_352.0, 35_352.0], [46_338.0 - aside, 46_338.0 - near], [46_338.0 - near, 46_338.0 - aside]];
            for _ in 0..4 {
                let points = rays.map(|point| [x + share(point[0]) * w, y + share(point[1]) * h]);
                pen.contour(&points[..3]); pen.contour(&points[3..]);
                rays = rays.map(|point| [-point[1], point[0]]);
            }
            pen.ellipse([x, y], [share(reach) * w, share(reach) * h], false);
        }
        "leftBracket" | "rightBracket" => {
            pen.mirrored = preset == "rightBracket";
            let bend = long(bounded(1, 8_333.0, 50_000.0 * h / side));
            pen.to([w, h]); pen.arc([w, bend], 90.0, 90.0); pen.to([0.0, bend]); pen.arc([w, bend], 180.0, 90.0);
        }
        "leftBrace" | "rightBrace" => {
            pen.mirrored = preset == "rightBrace";
            let tip = bounded(2, 50_000.0, 100_000.0);
            let bend = long(bounded(1, 8_333.0, tip.min(100_000.0 - tip) / 2.0 * h / side));
            let tip = share(tip) * h;
            pen.to([w, h]); pen.arc([x, bend], 90.0, 90.0); pen.to([x, tip + bend]); pen.arc([x, bend], 0.0, -90.0); pen.arc([x, bend], 90.0, -90.0); pen.to([x, bend]); pen.arc([x, bend], 180.0, 90.0);
        }
        // A path has one line, so each of the two is a ring here, so thin that it looks like a line. With a fill there is one around both. The
        // contours of a path do not touch in the model, so what touches in a preset is that far apart too.
        "bracketPair" => {
            let thin = w.max(h) / 5_000.0;
            let bend = long(bounded(1, 16_667.0, 50_000.0));
            let bend = if filled { bend } else { bend.min(x - thin).max(2.0 * thin) };
            let (round, inside) = ([bend; 2], [bend - thin; 2]);
            if filled {
                pen.to([0.0, bend]); pen.arc(round, 180.0, 90.0); pen.to([w - bend, 0.0]); pen.arc(round, 270.0, 90.0); pen.to([w, h - bend]); pen.arc(round, 0.0, 90.0); pen.to([bend, h]); pen.arc(round, 90.0, 90.0); pen.close();
            } else {
                for mirrored in [false, true] {
                    pen.mirrored = mirrored;
                    pen.to([bend, h]); pen.arc(round, 90.0, 90.0); pen.to([0.0, bend]); pen.arc(round, 180.0, 90.0);
                    pen.to([bend, thin]); pen.arc(inside, 270.0, -90.0); pen.to([thin, h - bend]); pen.arc(inside, 180.0, -90.0); pen.close();
                }
            }
        }
        "bracePair" => {
            let thin = w.max(h) / 5_000.0;
            let bend = long(bounded(1, 8_333.0, 25_000.0));
            let bend = if filled { bend } else { bend.min((x - thin) / 2.0).max(2.0 * thin) };
            let (round, inside, outside) = ([bend; 2], [bend - thin; 2], [bend + thin; 2]);
            let line = |pen: &mut Pen| { pen.to([2.0 * bend, h]); pen.arc(round, 90.0, 90.0); pen.to([bend, y + bend]); pen.arc(round, 0.0, -90.0); pen.arc(round, 90.0, -90.0); pen.to([bend, bend]); pen.arc(round, 180.0, 90.0); };
            line(pen);
            if filled {
                let right = w - bend;
                pen.to([right - bend, 0.0]); pen.arc(round, 270.0, 90.0); pen.to([right, y - bend]); pen.arc(round, 180.0, -90.0); pen.arc(round, 270.0, -90.0); pen.to([right, h - bend]); pen.arc(round, 0.0, 90.0); pen.close();
            } else {
                // The way back passes the tip where its two curves meet.
                let tip = bend.atan2(((bend + thin).powi(2) - bend * bend).sqrt()).to_degrees();
                for mirrored in [false, true] {
                    if mirrored { pen.mirrored = true; line(pen); }
                    pen.to([2.0 * bend, thin]); pen.arc(inside, 270.0, -90.0); pen.to([bend + thin, y - bend]); pen.arc(outside, 0.0, tip); pen.arc(outside, 360.0 - tip, tip); pen.to([bend + thin, h - bend]); pen.arc(inside, 180.0, -90.0); pen.close();
                }
            }
        }
        // A band that comes from the back, bends at the left and ends in a head at the bottom right. The others are this one mirrored or upright.
        "curvedRightArrow" | "curvedLeftArrow" | "curvedUpArrow" | "curvedDownArrow" => {
            pen.mirrored = matches!(preset, "curvedLeftArrow" | "curvedUpArrow");
            pen.upright = matches!(preset, "curvedUpArrow" | "curvedDownArrow");
            if pen.upright { pen.size = [h, w]; }
            let [w, h] = pen.size;
            let stated = bounded(2, 50_000.0, 50_000.0 * h / side);
            let (shaft, head) = (long(bounded(1, 25_000.0, stated)), long(stated));
            // Both edges of the band are ellipses of this height around the right side. They cross where the back comes to the front.
            let tall = h / 2.0 - (shaft + head) / 4.0;
            let cross = w * (4.0 * tall * tall - shaft * shaft).sqrt() / (2.0 * tall);
            let tip = long(bounded(3, 25_000.0, 100_000.0 * cross / side));
            let drop = tall * (w * w - tip * tip).max(0.0).sqrt() / w;
            let [behind, end] = [(shaft / 2.0).atan2(cross), drop.atan2(tip)].map(f64::to_degrees);
            let (radii, neck, wing) = ([w, tall], w - tip, (head - shaft) / 2.0);
            pen.to([w, 0.0]); pen.to([w, shaft]); pen.arc(radii, 270.0, behind - 90.0); pen.arc(radii, 180.0 - behind, behind - end);
            for point in [[neck, tall + drop - wing], [w, h - head / 2.0], [neck, tall + shaft + drop + wing], [neck, tall + shaft + drop]] { pen.to(point); }
            pen.arc(radii, 180.0 - end, end); pen.to([0.0, tall]); pen.arc(radii, 180.0, 90.0); pen.close();
        }
        "circularArrow" => {
            let stated = bounded(5, 12_500.0, 25_000.0);
            let (half, shaft) = (long(stated), long(bounded(1, 12_500.0, 2.0 * stated)));
            let (end, start) = (given(3, 20_457_681.0).clamp(1.0, 21_599_999.0) / 60_000.0, bounded(4, 10_800_000.0, 21_599_999.0) / 60_000.0);
            let [outer, between, inner] = [0.5, 0.0, -0.5].map(|part| [x + part * shaft - half, y + part * shaft - half]);
            if inner.iter().any(|radius| *radius <= 0.0) { return None; }
            // The base of the head goes through the middle of the band here. It is turned as far as the tip is ahead, but not into the inner edge.
            let base = on_ellipse(between, end);
            let most = {
                let (inside, [across, down]) = (inner[0].min(inner[1]).powi(2), base.map(|value| value * value));
                let slope = (1.0 + (1.0 - (across - inside) * (down - inside) / across / down).sqrt()) * base[0] * base[1] / (across - inside);
                let turn = (slope.atan().to_degrees() - end).rem_euclid(360.0);
                if turn > 180.0 { 360.0 - turn } else { turn }
            };
            let ahead = end + (given(2, 1_142_319.0) / 60_000.0).min(most).max(0.0);
            let (sine, cosine) = crate::model::direction(ahead);
            let [low, high] = [-half, half].map(|part| [base[0] + part * cosine, base[1] + part * sine]);
            let (far, near) = (cut(outer, [low, high]), cut(inner, [high, low]));
            // A head that is narrower than the band is as wide as the band.
            let narrow = (far[0] - near[0]).hypot(far[1] - near[1]) / 2.0 > half;
            let angle = |point: [f64; 2]| point[1].atan2(point[0]).to_degrees().rem_euclid(360.0);
            let place = |point: [f64; 2]| [x + point[0], y + point[1]];
            let round = |sweep: f64| if sweep > 0.0 { sweep } else { sweep + 360.0 };
            pen.to(place(on_ellipse(outer, start))); pen.arc(outer, start, round(angle(far) - start));
            for point in [if narrow { far } else { high }, on_ellipse(between, ahead), if narrow { near } else { low }, near] { pen.to(place(point)); }
            pen.arc(inner, angle(near), -round(angle(near) - start)); pen.close();
        }
        "bentUpArrow" => {
            let (head, shaft, tip) = (long(bounded(2, 25_000.0, 50_000.0)), long(bounded(1, 25_000.0, 50_000.0)), long(bounded(3, 25_000.0, 50_000.0)));
            let (at, half) = (w - head, shaft / 2.0);
            pen.contour(&[[0.0, h - shaft], [at - half, h - shaft], [at - half, tip], [at - head, tip], [at, 0.0], [w, tip], [at + half, tip], [at + half, h], [0.0, h]]);
        }
        "leftUpArrow" => {
            let (head, shaft, stated) = arrow(25_000.0, 50_000.0);
            let (tip, half, [right, low]) = (long(bounded(3, 25_000.0, 100_000.0 - 2.0 * stated)), shaft / 2.0, [w - head, h - head]);
            pen.contour(&[[0.0, low], [tip, low - head], [tip, low - half], [right - half, low - half], [right - half, tip], [right - head, tip], [right, 0.0], [w, tip], [right + half, tip], [right + half, low + half], [tip, low + half], [tip, h]]);
        }
        "leftRightUpArrow" => {
            let (head, shaft, stated) = arrow(25_000.0, 50_000.0);
            let (tip, half, low) = (long(bounded(3, 25_000.0, 50_000.0 - stated)), shaft / 2.0, h - head);
            pen.contour(&[[0.0, low], [tip, low - head], [tip, low - half], [x - half, low - half], [x - half, tip], [x - head, tip], [x, 0.0], [x + head, tip], [x + half, tip], [x + half, low - half], [w - tip, low - half], [w - tip, low - head], [w, low],
                [w - tip, h], [w - tip, low + half], [tip, low + half], [tip, h]]);
        }
        "quadArrow" => {
            let (head, shaft, stated) = arrow(22_500.0, 50_000.0);
            let (tip, half) = (long(bounded(3, 22_500.0, 50_000.0 - stated)), shaft / 2.0);
            pen.contour(&[[0.0, y], [tip, y - head], [tip, y - half], [x - half, y - half], [x - half, tip], [x - head, tip], [x, 0.0], [x + head, tip], [x + half, tip], [x + half, y - half], [w - tip, y - half], [w - tip, y - head],
                [w, y], [w - tip, y + head], [w - tip, y + half], [x + half, y + half], [x + half, h - tip], [x + head, h - tip], [x, h], [x - head, h - tip], [x - half, h - tip], [x - half, y + half], [tip, y + half], [tip, y + head]]);
        }
        "bentArrow" => {
            let (head, shaft, _) = arrow(25_000.0, 50_000.0);
            let (right, low) = (w - long(bounded(3, 25_000.0, 50_000.0)), head - shaft / 2.0);
            let bend = long(bounded(4, 43_750.0, 100_000.0 * right.min(h - low) / side));
            let inner = (bend - shaft).max(0.0);
            pen.to([0.0, h]); pen.to([0.0, low + bend]); pen.arc([bend; 2], 180.0, 90.0);
            for point in [[right, low], [right, 0.0], [w, head], [right, 2.0 * head], [right, low + shaft], [shaft + inner, low + shaft]] { pen.to(point); }
            pen.arc([inner; 2], 270.0, -90.0); pen.to([shaft, h]); pen.close();
        }
        "uturnArrow" => {
            let (head, shaft, stated) = arrow(25_000.0, 25_000.0);
            let wide = bounded(1, 25_000.0, 2.0 * stated);
            let tip = bounded(3, 25_000.0, (100_000.0 - wide * side / h) * h / side);
            let end = share(given(5, 75_000.0).clamp(((tip + wide) * side / h).min(100_000.0), 100_000.0)) * h;
            let (low, right) = (end - long(tip), w - head + shaft / 2.0);
            let bend = long(bounded(4, 43_750.0, 100_000.0 * (right / 2.0).min(low) / side));
            let (inner, left) = ((bend - shaft).max(0.0), right - shaft);
            pen.to([0.0, h]); pen.to([0.0, bend]); pen.arc([bend; 2], 180.0, 90.0); pen.to([right - bend, 0.0]); pen.arc([bend; 2], 270.0, 90.0);
            for point in [[right, low], [w, low], [w - head, end], [w - 2.0 * head, low], [left, low], [left, shaft + inner]] { pen.to(point); }
            pen.arc([inner; 2], 0.0, -90.0); pen.to([shaft + inner, shaft]); pen.arc([inner; 2], 270.0, -90.0); pen.to([shaft, h]); pen.close();
        }
        "mathMinus" | "mathEqual" | "mathDivide" | "mathNotEqual" => {
            // The bars are as long as 73,490 of 100,000 of the frame.
            let long = share(36_745.0) * w;
            let bar = |pen: &mut Pen, top: f64, bottom: f64| pen.contour(&[[x - long, top], [x + long, top], [x + long, bottom], [x - long, bottom]]);
            match preset {
                "mathMinus" => { let half = share(bounded(1, 23_520.0, 100_000.0)) * y; bar(pen, y - half, y + half); }
                "mathEqual" => {
                    let thick = bounded(1, 23_520.0, 36_745.0);
                    let (gap, thick) = ((share(bounded(2, 11_760.0, 100_000.0 - 2.0 * thick)) * y).max(h / 5_000.0), share(thick) * h);
                    bar(pen, y - gap - thick, y - gap); bar(pen, y + gap, y + gap + thick);
                }
                "mathDivide" => {
                    let thick = given(1, 23_520.0).clamp(1_000.0, 36_745.0);
                    let dot = given(3, 11_760.0).clamp(1_000.0, ((73_490.0 - thick) / 4.0).min(36_745.0 * w / h).max(1_000.0));
                    let gap = bounded(2, 5_880.0, 73_490.0 - 4.0 * dot - thick);
                    let (half, dot, away) = (share(thick) * y, (share(dot) - (1.0 / 5_000.0 - share(gap)).max(0.0)) * h, share(gap + dot) * h + share(thick) * y);
                    pen.ellipse([x, y - away], [dot; 2], false); pen.ellipse([x, y + away], [dot; 2], false);
                    bar(pen, y - half, y + half);
                }
                _ => {
                    let thick = bounded(1, 23_520.0, 50_000.0);
                    let (gap, thick) = (share(bounded(3, 11_760.0, 100_000.0 - 2.0 * thick)) * y, share(thick) * h);
                    // The stroke through both bars leans by this much over the half height, and is cut at a right angle.
                    let (sine, cosine) = crate::model::direction(given(2, 6_600_000.0).clamp(4_200_000.0, 6_600_000.0) / 60_000.0 - 90.0);
                    let lean = y * sine / cosine;
                    let length = lean.hypot(y);
                    let (wide, left) = (length * thick / y, x + lean - length * thick / y / 2.0);
                    let at = |level: f64| left - lean * level / y;
                    let (aside, below) = (thick * y / length, thick * lean / length);
                    let (first, second) = if lean > 0.0 { ([left, 0.0], [left + aside, below]) } else { ([left + wide - aside, -below], [left + wide, 0.0]) };
                    let [one, two, three, four] = [y - gap - thick, y - gap, y + gap, y + gap + thick];
                    pen.contour(&[[x - long, one], [at(one), one], first, second, [at(one) + wide, one], [x + long, one], [x + long, two], [at(two) + wide, two], [at(three) + wide, three], [x + long, three], [x + long, four], [at(four) + wide, four],
                        [w - first[0], h - first[1]], [w - second[0], h - second[1]], [at(four), four], [x - long, four], [x - long, three], [at(three), three], [at(two), two], [x - long, two]]);
                }
            }
        }
        "mathMultiply" => {
            let thick = long(bounded(1, 23_520.0, 51_965.0));
            let length = w.hypot(h);
            let (cosine, sine) = (w / length, h / length);
            // The middle of the end of a bar, and its two corners.
            let end = length * share(48_035.0) / 2.0;
            let [low, high] = [[cosine * end - sine * thick / 2.0, sine * end + cosine * thick / 2.0], [cosine * end + sine * thick / 2.0, sine * end - cosine * thick / 2.0]];
            let (notch, inner) = (high[1] + (x - high[0]) * h / w, low[0] + (y - low[1]) * w / h);
            pen.contour(&[low, high, [x, notch], [w - high[0], high[1]], [w - low[0], low[1]], [w - inner, y], [w - low[0], h - low[1]], [w - high[0], h - high[1]], [x, h - notch], [high[0], h - high[1]], [low[0], h - low[1]], [inner, y]]);
        }
        "flowChartCollate" => pen.contour(&[[0.0, 0.0], [w, 0.0], [x, y], [w, h], [0.0, h], [x, y]]),
        "flowChartMerge" => pen.contour(&[[0.0, 0.0], [w, 0.0], [x, h]]),
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRESETS: [&str; 38] = ["donut", "noSmoking", "pie", "chord", "arc", "blockArc", "pieWedge", "frame", "halfFrame", "corner", "diagStripe", "lightningBolt", "moon", "sun", "leftBracket", "rightBracket", "bracketPair", "leftBrace", "rightBrace", "bracePair",
        "bentUpArrow", "leftUpArrow", "leftRightUpArrow", "quadArrow", "bentArrow", "uturnArrow", "curvedRightArrow", "curvedLeftArrow", "curvedUpArrow", "curvedDownArrow", "circularArrow", "mathMinus", "mathMultiply", "mathDivide", "mathEqual", "mathNotEqual",
        "flowChartCollate", "flowChartMerge"];

    fn drawn(preset: &str, guides: &str, size: [f64; 2], filled: bool) -> Option<VectorPath> {
        let text = format!(r#"<p:spPr xmlns:p="{}" xmlns:a="{A}"><a:prstGeom prst="{preset}"><a:avLst>{guides}</a:avLst></a:prstGeom></p:spPr>"#, crate::native::P);
        read(roxmltree::Document::parse(&text).unwrap().root_element(), size, filled)
    }

    /// The handles of a shape go as far as its formulas let them. Every outline has a path there too, unless it has no area.
    #[test]
    fn every_outline_has_a_path_at_the_ends_of_its_handles() {
        let mut missing = std::collections::BTreeSet::new();
        for preset in PRESETS { for size in [[300.0, 40.0], [40.0, 300.0]] { for filled in [false, true] {
            assert!(drawn(preset, "", size, filled).is_some(), "{preset}");
            for handle in 1..=5 { for value in [0, 100_000_000] {
                if drawn(preset, &format!(r#"<a:gd name="adj{handle}" fmla="val {value}"/>"#), size, filled).is_none() { missing.insert(format!("{preset} {handle} {value}")); }
            } }
        } } }
        assert_eq!(missing.into_iter().collect::<Vec<_>>(), ["circularArrow 5 0", "donut 1 0", "frame 1 0", "mathEqual 1 0", "noSmoking 1 0"]);
    }

    /// An arc without a height is a line, so that a bracket without round corners is a square one, and a hole without a width is none.
    #[test]
    fn flat_arcs_are_lines_and_flat_holes_are_gone() {
        let points = |preset: &str, value: u32| drawn(preset, &format!(r#"<a:gd name="adj" fmla="val {value}"/>"#), [100.0, 200.0], true).unwrap().points();
        assert_eq!(points("leftBracket", 0), [[1.0, 1.0], [0.0, 1.0], [0.0, 0.0], [1.0, 0.0]]);
        assert_eq!(points("rightBrace", 0), [[0.0, 1.0], [0.5, 1.0], [0.5, 0.5], [1.0, 0.5], [0.5, 0.5], [0.5, 0.0], [0.0, 0.0]]);
        assert_eq!([("donut", 50_000), ("noSmoking", 50_000), ("noSmoking", 49_999), ("donut", 49_000)].map(|(preset, value)| drawn(preset, &format!(r#"<a:gd name="adj" fmla="val {value}"/>"#), [100.0, 200.0], true).unwrap().commands.iter().filter(|command| **command == PathCommand::Close).count()), [1, 1, 1, 2]);
    }
}
