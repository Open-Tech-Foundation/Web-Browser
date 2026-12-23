//! Selectors asked of a parsed page: what the tests of others do not cover.

#![forbid(unsafe_code)]

use otf_browser_css::{Content, Context, Parent, Rule, SelectorList, Source, Specificity};
use otf_browser_dom::{Document, NodeId};
use otf_browser_page::parse_document;
use otf_browser_style::{Page, PageState};

fn find(document: &Document, id: &str) -> Option<NodeId> {
    document
        .descendants(document.root())
        .map(|(node, _)| node)
        .find(|node| document.element(*node).and_then(|e| e.attribute("id")) == Some(id))
}

/// The IDs of what matches.
fn matched(document: &Document, state: &PageState, list: &SelectorList) -> String {
    let page = Page::new(document, state);
    let mut context = Context::new(1_000_000);
    let ids: Vec<&str> = document
        .descendants(document.root())
        .filter_map(|(node, _)| page.element(node))
        .filter(|element| list.matches(*element, &mut context))
        .filter_map(|element| document.element(element.node())?.attribute("id"))
        .collect();
    assert!(!context.is_exhausted());
    ids.join(" ")
}

#[allow(clippy::expect_used, reason = "for tests")]
fn select(html: &str, selectors: &str) -> String {
    let document = parse_document(html).expect("a page");
    let list = SelectorList::parse(&Source::new(selectors).values()).expect(selectors);
    matched(&document, &PageState::default(), &list)
}

#[allow(clippy::expect_used, reason = "for tests")]
fn specificity(selectors: &str) -> [u32; 3] {
    let list = SelectorList::parse(&Source::new(selectors).values()).expect(selectors);
    let Specificity {
        ids,
        classes,
        names,
    } = list.specificity();
    [ids, classes, names]
}

#[test]
fn what_is_hovered_is_so_with_all_around_it() {
    let html = "<div id=a><p id=b><i id=c></i></p><p id=d></p></div>";
    let document = parse_document(html).expect("a page");
    let hover = SelectorList::parse(&Source::new(":hover").values()).expect("valid");
    let state = PageState {
        hovered: find(&document, "b"),
        ..PageState::default()
    };
    assert_eq!(matched(&document, &state, &hover), "a b");
    assert_eq!(matched(&document, &PageState::default(), &hover), "");
}

#[test]
fn a_page_is_never_told_what_was_visited() {
    let html = "<a id=a href=x></a><a id=b></a>";
    assert_eq!(select(html, ":visited"), "");
    assert_eq!(select(html, ":link"), "a");
    assert_eq!(select(html, "a:not(:visited)"), "a b");
}

#[test]
fn languages_and_directions_come_from_around() {
    let html = "<p id=a lang=ta><i id=b><i id=c lang=''></i></i></p><p id=d lang=de-Latn-CH>";
    assert_eq!(select(html, ":lang(ta)"), "a b");
    assert_eq!(select(html, ":lang('*-ch')"), "d");
    let html = "<p id=a dir=rtl><i id=b></i><bdi id=c>12 abc</bdi></p>\
                <p id=d dir=auto><bdi>x</bdi>\u{5e9}<i id=e></i></p><p id=f dir=auto>12</p>";
    assert_eq!(select(html, ":dir(rtl)"), "a b d e");
    assert_eq!(select(html, "[id]:dir(ltr)"), "c f");
}

#[test]
fn case_counts_only_where_html_says_so() {
    let html = "<P id=a Class=X TYPE=TeXt data-x=Y><svg><linearGradient id=b viewBox=1 />";
    assert_eq!(select(html, "p[TYPE=text]"), "a");
    assert_eq!(select(html, "[type=text s]"), "");
    assert_eq!(select(html, "[data-x=y]"), "");
    assert_eq!(select(html, "[data-x=y i]"), "a");
    assert_eq!(select(html, ".x"), "");
    assert_eq!(select(html, "linearGradient[viewBox]"), "b");
    assert_eq!(select(html, "lineargradient"), "");
}

#[test]
fn a_disabled_fieldset_spares_its_first_legend() {
    let html = "<fieldset disabled id=f><legend><input id=a></legend><legend><input id=b></legend>\
                <input id=c><p id=d></fieldset><input id=e>";
    assert_eq!(select(html, ":disabled"), "f b c");
    assert_eq!(select(html, ":enabled"), "a e");
}

#[test]
fn how_specific_selectors_are() {
    // The examples of the standard.
    assert_eq!(specificity("*"), [0, 0, 0]);
    assert_eq!(specificity("UL OL+LI"), [0, 0, 3]);
    assert_eq!(specificity("H1 + *[REL=up]"), [0, 1, 1]);
    assert_eq!(specificity("LI.red.level"), [0, 2, 1]);
    assert_eq!(specificity("#s12:not(FOO)"), [1, 0, 1]);
    assert_eq!(specificity(".foo :is(.bar, #baz)"), [1, 1, 0]);
    assert_eq!(specificity(".qux:where(em, #foo#bar#baz)"), [0, 1, 0]);
    assert_eq!(specificity(":nth-child(even of li, .item)"), [0, 2, 0]);
    assert_eq!(specificity(":not(em, strong#foo)"), [1, 0, 1]);
    assert_eq!(specificity("a:has(> .b c)::before"), [0, 1, 3]);
    assert_eq!(specificity("p:only-child"), [0, 1, 1]);
    assert_eq!(specificity("a::before:not(:hover)"), [0, 1, 2]);
}

/// Each selector of nested rules, with what it matches.
#[allow(clippy::expect_used, reason = "for tests")]
fn nested(html: &str, css: &str) -> Vec<String> {
    let document = parse_document(html).expect("a page");
    let source = Source::new(css);
    let mut waiting: Vec<(Option<Parent>, Rule<'_>)> =
        source.values().rules().map(|rule| (None, rule)).collect();
    waiting.reverse();
    let mut out = Vec::new();
    while let Some((parent, rule)) = waiting.pop() {
        let Rule::Qualified(rule) = rule else {
            continue;
        };
        let list = match parent {
            None => SelectorList::parse(&rule.prelude),
            Some(parent) => SelectorList::parse_nested(&rule.prelude, &parent),
        };
        let Some(list) = list else {
            out.push("invalid".to_owned());
            continue;
        };
        out.push(matched(&document, &PageState::default(), &list));
        let inner: Vec<Rule<'_>> = rule
            .block
            .contents()
            .filter_map(|content| match content {
                Content::Rule(rule) => Some(rule),
                Content::Declaration(_) => None,
            })
            .collect();
        waiting.extend(
            inner
                .into_iter()
                .rev()
                .map(|rule| (Some(list.to_parent()), rule)),
        );
    }
    out
}

#[test]
fn rules_inside_rules() {
    let html = "<div id=a class=x><p id=b class=y><i id=c></i></p></div><p id=d class=y>";
    let found = nested(
        html,
        ".x { p {} > p { i {} } + p {} .y& {} & {} &p {} :is(&, #d) {} p:not(& *) {} }
         .x, .x::before { &#a {} }",
    );
    // `p` alone is inside, but `p:not(& *)` has an `&` and stands for itself.
    assert_eq!(
        found,
        [
            "a", "b", "b", "c", "d", "", "a", "invalid", "a d", "d", "a", "a"
        ]
    );
}

#[test]
fn nesting_has_an_end() {
    // Without one, this would need a stack as deep as the page likes.
    let deep = format!("{}a{}", ":is(".repeat(100_000), ")".repeat(100_000));
    let strict = deep.replace(":is", ":not");
    assert!(SelectorList::parse(&Source::new(&strict).values()).is_none());
    // `:is()` leaves out what is not valid in it.
    assert_eq!(select("<a id=a>", &deep), "");

    // Each rule here asks twice for the one around it, so 2^30 times in all.
    let document = parse_document("<a>").expect("a page");
    let source = Source::new("&& ");
    let mut list = SelectorList::parse(&Source::new("a:not(b)").values()).expect("valid");
    let mut depth = 0;
    while let Some(next) = SelectorList::parse_nested(&source.values(), &list.to_parent()) {
        list = next;
        depth += 1;
    }
    assert!((20..=32).contains(&depth), "{depth}");
    let state = PageState::default();
    let page = Page::new(&document, &state);
    let mut context = Context::new(1_000_000);
    for (node, _) in document.descendants(document.root()) {
        if let Some(element) = page.element(node) {
            list.matches(element, &mut context);
        }
    }
    assert!(context.is_exhausted());
}

#[test]
fn long_selectors_and_lists_end_soon() {
    let document = parse_document(&"<p><i></i><b></b></p>".repeat(1000)).expect("a page");
    let state = PageState::default();
    for selectors in [
        "p ".repeat(100_000),
        "p>".repeat(100_000) + "p",
        "i~".repeat(100_000) + "b",
        "p,".repeat(100_000) + "p",
        ":nth-child(2n of p)".repeat(1000),
        "p:has(~ p x)".to_owned(),
        "p:nth-last-of-type(2n)".to_owned(),
        "p".to_owned() + &":not(.a)".repeat(100_000),
    ] {
        let list = SelectorList::parse(&Source::new(&selectors).values()).expect("valid");
        let page = Page::new(&document, &state);
        let mut context = Context::new(300_000);
        for (node, _) in document.descendants(document.root()) {
            if let Some(element) = page.element(node) {
                list.matches(element, &mut context);
            }
        }
    }
}
