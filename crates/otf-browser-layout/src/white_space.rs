//! CSS Text §4.1.1: what is left of white space before there are lines.

use otf_browser_style::values::WhiteSpaceCollapse;

/// What CSS means by white space in a document.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n')
}

/// The characters of Unicode that only tell the order of others. CSS Text §4.1.1 looks for
/// white space as if they were not there.
fn is_control(c: char) -> bool {
    matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Adds text to that of the lines.
///
/// `after_space` is whether a space here would follow another one, or start the text.
/// It is kept from one piece of text to the next, also across inline boxes.
pub(crate) fn add(out: &mut String, text: &str, mode: WhiteSpaceCollapse, after_space: &mut bool) {
    let keeps_breaks = match mode {
        WhiteSpaceCollapse::Collapse => false,
        WhiteSpaceCollapse::PreserveBreaks => true,
        WhiteSpaceCollapse::Preserve | WhiteSpaceCollapse::BreakSpaces => {
            out.push_str(text);
            if !text.is_empty() {
                *after_space = false;
            }
            return;
        }
    };
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.find(is_space).unwrap_or(rest.len());
        let (word, spaces) = rest.split_at(end);
        if !word.is_empty() {
            out.push_str(word);
            *after_space &= word.chars().all(is_control);
        }
        let end = spaces.find(|c| !is_space(c)).unwrap_or(spaces.len());
        let (spaces, after) = spaces.split_at(end);
        let breaks = spaces.matches('\n').count();
        if keeps_breaks && breaks > 0 {
            out.extend(std::iter::repeat_n('\n', breaks));
            *after_space = true;
        } else if !spaces.is_empty() && !*after_space {
            out.push(' ');
            *after_space = true;
        }
        rest = after;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(pieces: &[&str], mode: WhiteSpaceCollapse) -> String {
        let mut out = String::new();
        let mut after_space = true;
        for piece in pieces {
            add(&mut out, piece, mode, &mut after_space);
        }
        out
    }

    #[test]
    fn collapses_across_pieces() {
        let mode = WhiteSpaceCollapse::Collapse;
        assert_eq!(all(&["  a \n", "\t b", "c ", " "], mode), "a bc ");
        assert_eq!(
            all(&["a\u{a0} \u{a0}b\u{3000}c"], mode),
            "a\u{a0} \u{a0}b\u{3000}c"
        );
    }

    #[test]
    fn collapses_around_controls() {
        let mode = WhiteSpaceCollapse::Collapse;
        assert_eq!(
            all(&["a \u{2067} b\u{2069} c"], mode),
            "a \u{2067}b\u{2069} c"
        );
    }

    #[test]
    fn keeps_what_it_should() {
        assert_eq!(
            all(&[" a  \n\n b "], WhiteSpaceCollapse::PreserveBreaks),
            "a\n\nb "
        );
        assert_eq!(
            all(&[" a \n", " b"], WhiteSpaceCollapse::Preserve),
            " a \n b"
        );
    }
}
