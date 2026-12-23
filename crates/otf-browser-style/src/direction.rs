use otf_browser_css::{Direction, Element};
use otf_browser_dom::NodeData;

use crate::element::ElementRef;

impl ElementRef<'_> {
    /// The direction by HTML: that of the nearest `dir`, or of the text itself for
    /// `auto`.
    pub(crate) fn find_direction(self) -> Direction {
        for element in self.ancestors() {
            match element.own_direction() {
                Some(Own::Is(direction)) => return direction,
                Some(Own::Auto) => {
                    let known = element.page.directions.borrow().get(&element.node).copied();
                    return known.unwrap_or_else(|| {
                        let direction = element.direction_of_text();
                        element
                            .page
                            .directions
                            .borrow_mut()
                            .insert(element.node, direction);
                        direction
                    });
                }
                None => {}
            }
        }
        Direction::Ltr
    }

    fn own_direction(self) -> Option<Own> {
        if !self.is_html() {
            return None;
        }
        match self.attribute("dir") {
            Some(dir) if dir.eq_ignore_ascii_case("ltr") => Some(Own::Is(Direction::Ltr)),
            Some(dir) if dir.eq_ignore_ascii_case("rtl") => Some(Own::Is(Direction::Rtl)),
            Some(dir) if dir.eq_ignore_ascii_case("auto") => Some(Own::Auto),
            _ if self.name() == "bdi" => Some(Own::Auto),
            _ => None,
        }
    }

    /// The direction of the first letter that has one.
    fn direction_of_text(self) -> Direction {
        let document = self.page.document;
        // The depth of an element whose text does not count.
        let mut skip = None;
        for (node, depth) in document.descendants(self.node) {
            if skip.is_some_and(|skip| depth > skip) {
                continue;
            }
            skip = None;
            match document.data(node) {
                Some(NodeData::Text(text)) => {
                    if let Some(direction) = text.chars().find_map(direction_of) {
                        return direction;
                    }
                }
                Some(NodeData::Element(element)) => {
                    let name = element.name.as_str();
                    if matches!(name, "bdi" | "script" | "style" | "textarea")
                        || self
                            .page
                            .element(node)
                            .is_some_and(|e| e.own_direction().is_some())
                    {
                        skip = Some(depth);
                    }
                }
                _ => {}
            }
        }
        Direction::Ltr
    }
}

/// What an element says of its direction.
enum Own {
    Is(Direction),
    Auto,
}

/// The direction of a letter. Digits and signs have none. By blocks: Unicode keeps
/// these for scripts from right to left.
fn direction_of(c: char) -> Option<Direction> {
    if !c.is_alphabetic() {
        return None;
    }
    Some(match c {
        '\u{590}'..='\u{8FF}'
        | '\u{FB1D}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFF}'
        | '\u{10800}'..='\u{10FFF}'
        | '\u{1E800}'..='\u{1EFFF}' => Direction::Rtl,
        _ => Direction::Ltr,
    })
}
