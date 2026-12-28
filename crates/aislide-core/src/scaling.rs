//! How an element gets larger or smaller with everything in it: with its page (`canvas`), with a selection or a group (`selection`), with the canvas of the
//! part that it is in (`parts::state`), and in the XML of its file (`native_save`). What is measured against a frame, as a padding is, takes the factors of its
//! two sides. What would look stretched takes one even factor: text, margins, indents, tabs, exact spacing and lines. Nothing here fails. Whether a text may
//! get so small is for the caller to say.

use crate::{model::Element, rich_text::{RichParagraph, scale_frame, scale_measures, scale_run}};

/// The widths in pixels that the line of an element can have. It stops at them, as a line of a file does that is thinner or thicker.
pub(crate) fn strokes(element: &Element) -> (f64, f64) { (if matches!(element, Element::Connector { .. }) { 0.5 } else { 0.0 }, 20.0) }

/// Scales an element by `sides`, which are the factors of the page or the group that it is in, and by `even` what would look stretched.
pub(crate) fn scale(element: &mut Element, sides: (f64, f64), even: f64) {
    let place = crate::model::placed(element, sides);
    // What is measured along the sides of an object on its side takes the factors of these.
    let own = if crate::native::lies_on_side(crate::model::turn(element), sides) { (sides.1, sides.0) } else { sides };
    let (_, x, y, width, height) = crate::selection::geometry_mut(element);
    [*x, *y, *width, *height] = place;
    contents(element, own, even);
}

/// Scales what an element has in its frame, which has its new size already. `sides` are the factors of its own width and height.
pub(crate) fn contents(element: &mut Element, sides: (f64, f64), even: f64) {
    let (least, most) = strokes(element);
    match element {
        Element::Text { font_size, format, .. } | Element::Shape { font_size, format, .. } => {
            scale_frame(font_size, &format.paragraphs, even);
            scale_paragraphs(&mut format.paragraphs, even);
            if let Some(padding) = &mut format.padding { padding.scale(sides.0, sides.1); }
        }
        Element::Table { width, height, font_size, format, .. } => {
            *font_size *= even;
            format.follow_frame(*width, *height);
            format.scale_cells(sides.0, sides.1, even);
            for text in format.cell_texts() { scale_paragraphs(&mut text.paragraphs, even); }
        }
        Element::Chart { options, .. } => if let Some(style) = &mut options.style { style.text_size = (style.text_size * even).clamp(8.0, 40.0); },
        Element::Group { view_width, view_height, children, .. } => {
            // The size of a group within itself goes along, so that it stays as large as its frame. PowerPoint leaves text and lines alone
            // where the two differ, and a preview would scale the text a second time.
            let view = (*view_width * sides.0, *view_height * sides.1);
            let sides = if [view.0, view.1].iter().all(|size| (1.0..=4096.0).contains(size)) { (*view_width, *view_height) = view; sides } else { (1.0, 1.0) };
            for child in children { scale(child, sides, even); }
        }
        _ => {}
    }
    if let Element::Shape { stroke_width, .. } | Element::Polygon { stroke_width, .. } | Element::Connector { stroke_width, .. } = element { *stroke_width = (*stroke_width * even).clamp(least, most); }
}

fn scale_paragraphs(paragraphs: &mut [RichParagraph], even: f64) {
    for paragraph in paragraphs {
        for size in paragraph.runs.iter_mut().filter_map(|run| run.style.font_size.as_mut()) { scale_run(size, even); }
        scale_measures(paragraph, even);
    }
}

#[cfg(test)]
mod tests {
    use crate::model::Element;
    use serde_json::json;

    /// A group that gets another size with its page is the same as one whose frame somebody drags to that size.
    #[test]
    fn every_way_to_scale_agrees() {
        let paragraphs = json!([{"margin_left":190500,"indent":-190500,"line_spacing":{"kind":"points","value":2400},"space_before":{"kind":"points","value":600},"space_after":{"kind":"percent","value":50000},
            "tabs":[{"position":381000}],"runs":[{"text":"Words","style":{"font_size":32}}]}]);
        let words = |id: &str| json!({"type":"text","id":id,"x":10,"y":10,"width":150,"height":60,"text":"Words","font_size":24,"color":"@dk1","bold":false,"format":{"paragraphs":paragraphs,"padding":{"left":8,"right":8,"top":4,"bottom":4}}});
        let shape = |id: &str, x: f64, rotation: f64| json!({"type":"shape","id":id,"x":x,"y":90,"width":100,"height":60,"preset":"rect","fill":"@lt2","stroke":"@dk1","stroke_width":15,"rotation":rotation,"text":"Words","font_size":24,"color":"@dk1","bold":false,
            "format":{"paragraphs":paragraphs,"padding":{"left":8,"right":8,"top":4,"bottom":4}}});
        let group: Element = serde_json::from_value(json!({"type":"group","id":"group","x":0,"y":0,"width":400,"height":300,"view_width":400,"view_height":300,"children":[
            words("text"), shape("upright", 10.0, 0.0), shape("on its side", 150.0, 90.0),
            {"type":"connector","id":"line","x":10,"y":170,"width":200,"height":20,"color":"@dk1","stroke_width":0.75,"arrow":false},
            {"type":"polygon","id":"outline","x":300,"y":10,"width":50,"height":50,"points":[[0,0],[1,0],[0,1]],"fill":"@lt2","stroke":"@dk1","stroke_width":1},
            {"type":"table","id":"table","x":10,"y":200,"width":200,"height":80,"rows":[["Words","Two"]],"font_size":20,"format":{"column_widths":{"unit":"absolute","values":[120,80]},
                "cells":[{"row":0,"column":0,"style":{"outline":{"color":"@dk1","width":2},"padding":{"left":8,"right":8,"top":4,"bottom":4},"text_format":{"paragraphs":paragraphs}}}]}},
            {"type":"chart","id":"chart","x":220,"y":200,"width":160,"height":90,"kind":"bar","categories":["A","B"],"series":[{"name":"Units","values":[1,2],"color":"@accent1"}],"options":{"style":{"text_size":18}}},
            {"type":"group","id":"inner","x":200,"y":10,"width":80,"height":80,"view_width":80,"view_height":80,"children":[words("deep")]},
        ]})).unwrap();
        for sides in [(2.0, 2.0), (1.5, 0.5), (0.5, 1.5), (2.0, 1.0)] {
            let (mut with_page, mut dragged) = (group.clone(), group.clone());
            super::scale(&mut with_page, sides, f64::min(sides.0, sides.1));
            crate::selection::transform(&mut dragged, [0.0; 2], [0.0; 2], [sides.0, sides.1]).unwrap();
            assert_eq!(serde_json::to_value(&with_page).unwrap(), serde_json::to_value(&dragged).unwrap(), "{sides:?}");
        }
    }
}
