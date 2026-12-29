//! Any text as selectors, asked of every element of a small page: nothing may panic
//! or take long, also inside other rules. What comes after `{` is the inner rule.
//!
//! An input counts as one that reaches this if its first selectors are valid.
#![no_main]

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use otf_browser_css::{Context, SelectorList, Source};
use otf_browser_dom::Document;
use otf_browser_fuzz::record;
use otf_browser_page::parse_document;
use otf_browser_style::{Page, PageState};

static DOCUMENT: LazyLock<Document> = LazyLock::new(|| {
    parse_document(
        "<html lang=en-GB><title>t</title><body id=b class='a b'><nav><a href=x>1</a><a>2</a>\
         </nav><ul dir=auto><li>\u{5d0}<li class=a><p>x<p><b></b><i></i><b></b></ul>\
         <form><fieldset disabled><legend><input></legend><input type=checkbox checked>\
         <select><option selected>o</select></fieldset></form><svg><a/><foreignObject><p>",
    )
    .unwrap()
});

fuzz_target!(|bytes: &[u8]| {
    let css = String::from_utf8_lossy(bytes);
    let mut parent = None;
    let sources: Vec<Source> = css.split('{').map(Source::new).collect();
    let mut lists = Vec::new();
    for source in &sources {
        let list = match &parent {
            None => SelectorList::parse(&source.values()),
            Some(parent) => SelectorList::parse_nested(&source.values(), parent),
        };
        let Some(list) = list else {
            break;
        };
        parent = Some(list.to_parent());
        lists.push(list);
    }
    record(!lists.is_empty());
    let state = PageState::default();
    let page = Page::new(&DOCUMENT, &state);
    let mut context = Context::new(100_000);
    for list in &lists {
        for (node, _) in DOCUMENT.descendants(DOCUMENT.root()) {
            if let Some(element) = page.element(node) {
                let any = list.matches(element, &mut context);
                let specificity = list.match_specificity(element, &mut context);
                assert!(any || specificity.is_none() || context.is_exhausted());
                assert!(specificity.is_none_or(|s| s <= list.specificity()));
            }
        }
    }
});
