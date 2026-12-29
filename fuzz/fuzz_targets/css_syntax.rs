//! Any text as a style sheet, a block, a `style` attribute and more: nothing may
//! panic or take long, and each view must be whole.
//!
//! An input counts as one that reaches this if it has a declaration, or a rule with a block.
#![no_main]

use libfuzzer_sys::fuzz_target;
use otf_browser_css::{Content, Nth, Rule, Source, TokenKind, Value, Values};
use otf_browser_fuzz::record;

fuzz_target!(|bytes: &[u8]| {
    let css = String::from_utf8_lossy(bytes);
    let mut has_content = false;
    for source in [Source::new(&css), Source::with_unicode_ranges(&css)] {
        let all = source.values();
        walk(all.clone());
        Nth::take(&mut all.clone());
        let _ = all.as_rule();
        let _ = all.as_declaration();
        all.declarations().for_each(|d| walk(d.value));
        assert!(all.split_commas().count() <= source.text().len());

        // Blocks wait here: they can be very deep.
        let mut waiting: Vec<Content<'_>> = all.rules().map(Content::Rule).collect();
        waiting.extend(all.contents());
        while let Some(content) = waiting.pop() {
            match content {
                Content::Declaration(d) => {
                    has_content = true;
                    assert!(!matches!(
                        d.value.peek(),
                        Some(Value::Token(TokenKind::Whitespace))
                    ));
                }
                Content::Rule(Rule::At(rule)) => {
                    has_content |= rule.block.is_some();
                    waiting.extend(rule.block.iter().flat_map(Values::contents));
                }
                Content::Rule(Rule::Qualified(rule)) => {
                    has_content = true;
                    waiting.extend(rule.block.contents());
                }
            }
        }
    }
    record(has_content);
});

/// Goes through all values, which must be in order and add up to the text.
fn walk(values: Values<'_>) {
    let mut waiting = vec![values];
    while let Some(values) = waiting.pop() {
        let mut left = values.text().len();
        for value in values {
            let inside = match value {
                Value::Function(_, inside) | Value::Block(_, inside) => inside,
                Value::Token(_) => continue,
            };
            // Brackets are not a part of what is inside them.
            left = left.checked_sub(inside.text().len() + 1).unwrap();
            waiting.push(inside);
        }
    }
}
