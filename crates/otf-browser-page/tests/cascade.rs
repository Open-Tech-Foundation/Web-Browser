//! Which rules win on a parsed page: what the tests of others do not cover.

#![forbid(unsafe_code)]

use std::fmt::Write;
use std::time::{Duration, Instant};

use otf_browser_css::{Contrast, Device, FontSizes, Units};
use otf_browser_dom::NodeId;
use otf_browser_page::{STYLE_WORK, parse_document};
use otf_browser_style::{
    Cascade, LimitReached, Origin, Page, PageState, Property, Rules, Style, StyleSheet,
};

fn device(width: f64) -> Device {
    let font = FontSizes::assumed(16.0);
    Device {
        units: Units {
            font,
            root_font: font,
            width,
            height: 600.0,
        },
        pixel_ratio: 1.0,
        is_dark: false,
        reduces_motion: false,
        contrast: Contrast::Any,
        has_scripts: false,
    }
}

/// The style of each element with an ID, in order.
#[allow(clippy::expect_used, reason = "for tests")]
fn styles(
    html: &str,
    sheets: &[(Origin, &str)],
    width: f64,
    budget: u64,
) -> Result<Vec<Style>, LimitReached> {
    let document = parse_document(html).expect("a page");
    let state = PageState::default();
    let page = Page::new(&document, &state);
    let sheets: Vec<StyleSheet> = sheets
        .iter()
        .map(|(origin, css)| StyleSheet::new(css, *origin))
        .collect();
    let rules = Rules::new(&sheets, &device(width));
    let mut cascade = Cascade::new(&rules, budget);
    // Each with the style of its parent, which was there before.
    let mut all: Vec<(NodeId, Style)> = Vec::new();
    for (node, _) in document.descendants(document.root()) {
        let Some(element) = page.element(node) else {
            continue;
        };
        let parent = document
            .parent(node)
            .and_then(|parent| all.iter().rev().find(|(other, _)| *other == parent));
        let style = cascade.style(element, parent.map(|(_, style)| style))?;
        all.push((node, style));
    }
    let has_id = |node| {
        document
            .element(node)
            .is_some_and(|e| e.attribute("id").is_some())
    };
    Ok(all
        .into_iter()
        .filter(|(node, _)| has_id(*node))
        .map(|(_, style)| style)
        .collect())
}

/// The value of a property.
#[allow(clippy::expect_used, reason = "for tests")]
fn show(style: &Style, name: &str) -> String {
    style
        .computed
        .show(Property::from_name(name).expect("known"))
}

/// The `z-index` of `<p id=a class=b>`.
#[allow(clippy::expect_used, reason = "for tests")]
fn z_index(sheets: &[(Origin, &str)], attribute: &str) -> String {
    let html = format!("<p id=a class=b style='{attribute}'>");
    let styles = styles(&html, sheets, 800.0, 1_000_000).expect("within the budget");
    styles
        .first()
        .map(|style| show(style, "z-index"))
        .unwrap_or_default()
}

fn author(css: &str) -> String {
    z_index(&[(Origin::Author, css)], "")
}

#[test]
fn origins_and_importance() {
    use Origin::{Author, User, UserAgent};
    let sheets = [
        (UserAgent, "p{z-index:1}"),
        (User, "p{z-index:2}"),
        (Author, "p{z-index:3}"),
    ];
    assert_eq!(z_index(&sheets, ""), "3");
    assert_eq!(z_index(&sheets, "z-index:4"), "4");
    let important = [
        (UserAgent, "p{z-index:1!important}"),
        (User, "p{z-index:2!important}"),
        (Author, "p{z-index:3!important}"),
    ];
    assert_eq!(z_index(&important, "z-index:4!important"), "1");
    assert_eq!(z_index(&important[1..], "z-index:4!important"), "2");
    assert_eq!(z_index(&important[2..], "z-index:4!important"), "4");
    assert_eq!(z_index(&important[2..], "z-index:4"), "3");

    // `revert` goes back to an earlier origin, also from what is `!important`.
    assert_eq!(z_index(&sheets, "z-index:revert"), "2");
    assert_eq!(z_index(&sheets, "z-index:revert!important"), "2");
    let user = [
        (UserAgent, "p{z-index:1}"),
        (User, "p{z-index:revert}"),
        (Author, "p{all:revert}"),
    ];
    assert_eq!(z_index(&user, ""), "1");
    assert_eq!(z_index(&[(UserAgent, "p{z-index:revert}")], ""), "auto");
    assert_eq!(z_index(&sheets, "z-index:revert-layer"), "3");
    assert_eq!(
        z_index(&important[2..], "z-index:revert-layer!important"),
        "3"
    );
}

#[test]
fn specificity_then_order() {
    assert_eq!(author(".b{z-index:1} p{z-index:2}"), "1");
    assert_eq!(author("p{z-index:1} p{z-index:2}"), "2");
    // A rule has the specificity of its best selector that matches.
    assert_eq!(author("p, #a, #no#no{z-index:1} .b.b{z-index:2}"), "1");
    assert_eq!(author("p, #no#no{z-index:1} .b{z-index:2}"), "2");
    // What is not valid or not known counts for nothing.
    assert_eq!(
        author("p{z-index:1; z-index:; z-index:2 !; zindex:3; z-index:var()}"),
        "1"
    );
    assert_eq!(author("p, ::foo {z-index:1}"), "auto");
}

#[test]
fn nested_rules_keep_their_place() {
    assert_eq!(author("p{&{z-index:1} z-index:2}"), "2");
    assert_eq!(author("p{z-index:2; &{z-index:1}}"), "1");
    assert_eq!(author("p{z-index:2; @media all{z-index:1}}"), "1");
    // `&` has the highest specificity of the list, but what is only in `@media` has
    // that of the selector that matches.
    assert_eq!(author("p, #no{&{z-index:1}} .b{z-index:2}"), "1");
    assert_eq!(author("p, #no{@media all{z-index:1}} .b{z-index:2}"), "2");
    // Declarations outside of style rules are none.
    assert_eq!(
        author("@media all{z-index:1} @layer{z-index:1; p{z-index:2}}"),
        "2"
    );
}

#[test]
fn layers_in_the_order_they_are_first_named() {
    // The example of the standard.
    let css = "h1{} @layer reset.type{p{z-index:1}} @layer framework{p{z-index:4} \
               @layer theme{p{z-index:3}}} @layer reset{p{z-index:2}}";
    assert_eq!(author(css), "4");
    assert_eq!(author(&format!("{css} p{{z-index:5}}")), "5");
    let important = css
        .replace('}', "!important}")
        .replace("{!important}", "{}");
    let important = important.replace("}!important}", "}}");
    assert_eq!(author(&important), "1");
    assert_eq!(
        author("@layer a, b; @layer b{p{z-index:2}} @layer a{#a{z-index:1}}"),
        "2"
    );
    // Not from an `@media` that does not match, nor from a rule that is not valid.
    let css = "@media (width<1px){@layer b, a;} @layer a, 1; @layer c, a, b; \
               @layer b{p{z-index:2}} @layer a{p{z-index:1}}";
    assert_eq!(author(css), "2");
    let css = "@layer a{p{z-index:1}} @layer b{p{z-index:2; z-index:revert-layer}}";
    assert_eq!(author(css), "1");
    // The same name in each origin is not the same layer.
    let sheets = [
        (Origin::UserAgent, "@layer b, a;"),
        (
            Origin::Author,
            "@layer a{p{z-index:1}} @layer b{p{z-index:2}}",
        ),
    ];
    assert_eq!(z_index(&sheets, ""), "2");
}

#[test]
fn all_is_for_all_but_two() {
    let html = "<p id=a style='color:red;direction:rtl;--x:1;all:initial;width:1px'>";
    let styles = styles(html, &[], 800.0, 10_000).expect("within the budget");
    let get = |name| show(&styles[0], name);
    assert_eq!(get("color"), "rgb(0, 0, 0)");
    assert_eq!(get("direction"), "rtl");
    assert_eq!(get("width"), "1px");
    assert!(styles[0].custom.contains_key("--x"));
}

#[test]
fn media_and_supports() {
    let css = "p{z-index:1} @media (width<500px){p{z-index:2} @media (width<300px){p{z-index:3}}}";
    for (width, expected) in [(800.0, "1"), (400.0, "2"), (200.0, "3")] {
        let styles =
            styles("<p id=a>", &[(Origin::Author, css)], width, STYLE_WORK).expect("little");
        assert_eq!(show(&styles[0], "z-index"), expected);
    }
    for (condition, holds) in [
        ("(z-index: 1)", true),
        ("(no-such: 1)", false),
        ("not (no-such: 1)", true),
        ("not (something new)", true),
        ("(z-index: 1) and (selector(a > b))", true),
        ("selector(a, b)", false),
        ("selector(:no-such)", false),
        ("z-index: 1", false),
        ("(z-index: 1) and (color: red) or (color: red)", false),
    ] {
        let css = format!("p{{z-index:1}} @supports {condition} {{p{{z-index:2}}}}");
        assert_eq!(author(&css), if holds { "2" } else { "1" }, "{condition}");
    }
}

#[test]
fn pseudo_elements_take_variables_from_their_element() {
    let css = "p{--x:1} p::before{z-index:var(--x)} p::after{--x:2;z-index:var(--x)}";
    let styles = styles("<p id=a>", &[(Origin::Author, css)], 800.0, STYLE_WORK).expect("little");
    let parts = &styles[0].pseudo_elements;
    let found: Vec<String> = parts.iter().map(|(_, s)| show(s, "z-index")).collect();
    assert_eq!(found, ["1", "2"]);
    assert_eq!(show(&styles[0], "z-index"), "auto");
}

/// The rules are found by an ID, a class or a name. That must change nothing.
#[test]
fn as_when_every_selector_is_asked() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % limit
    };
    let mut html = String::new();
    for id in 0..60 {
        let name = ["p", "b", "svg"][usize::try_from(random(3)).unwrap()];
        let (a, b) = (random(5), random(5));
        let _ = write!(html, "<{name} id=i{id} class='c{a}  c{b}'>");
    }
    let mut css = String::new();
    let mut plain = String::new();
    for index in 0..400 {
        let last = match random(6) {
            0 => format!("#i{}", random(60)),
            1 => format!(".c{}", random(5)),
            2 => "P.c1".to_owned(),
            3 => "svg".to_owned(),
            4 => format!(":is(.c{})", random(5)),
            _ => format!("[class*='{}']", random(5)),
        };
        let first = ["", "p ", ".c1 > "][usize::try_from(random(3)).unwrap()];
        let _ = write!(css, "{first}{last}{{z-index:{index}}}");
        // Of two, no key is known. The other never matches, but is as specific.
        let _ = write!(
            plain,
            "{first}:is({last}, {last}:not(*)){{z-index:{index}}}"
        );
    }
    let run = |css: &str| -> Vec<String> {
        let styles = styles(&html, &[(Origin::Author, css)], 800.0, 10_000_000).unwrap();
        styles.iter().map(|style| show(style, "z-index")).collect()
    };
    let found = run(&css);
    assert_eq!(found, run(&plain));
    assert!(found.iter().filter(|value| *value != "auto").count() > 30);
}

#[test]
fn hostile_style_sheets_end_soon() {
    let many = 20_000;
    let chain: String = (0..many)
        .map(|n| format!("--v{n}:var(--v{});", n + 1))
        .collect();
    let doubled: String = (0..40)
        .map(|n| format!("--v{}:var(--v{n}) var(--v{n});", n + 1))
        .collect();
    let wide: String = (0..many).map(|n| format!("--v{n}:var(--w);")).collect();
    let mut layers = "@layer a{".repeat(many);
    layers += "p{z-index:1}";
    for css in [
        format!("p{{{chain}}}"),
        format!("p{{--v0:a a a a;{doubled}color:var(--v40)}}"),
        format!("p{{--w:{};{wide}}}", "a ".repeat(30_000)),
        format!("p{{{}}}", "all:unset;color:revert-rule;".repeat(many)),
        "p{color:revert-rule!important}".repeat(many),
        "p{color:revert-layer}".repeat(many),
        layers,
        "@media all{".repeat(many) + "p{z-index:1}",
        "p{".repeat(many) + "z-index:1",
        "@layer a.b.c;".repeat(many),
        (0..many).map(|n| format!("@layer l{n};")).collect(),
        "p,".repeat(many) + "p{z-index:1}",
        format!("p{{font-family:{}a}}", "a,".repeat(many)),
        format!(
            "p{{width:calc({}1px{})}}",
            "(".repeat(many),
            ")".repeat(many)
        ),
        format!("p{{width:calc(1px{})}}", " + 1%".repeat(many)),
        format!("p{{width:min(1px{})}}", ", 1%".repeat(many)),
        format!(
            "p{{--a:{};margin:var(--a);font:var(--a);border:var(--a)}}",
            "1px ".repeat(many)
        ),
        "p{border:0;font:0 a;margin:0;padding:0}".repeat(many),
        format!("p{{place-items:{}}}", "a ".repeat(many)),
    ] {
        let start = Instant::now();
        // It may end with an error, but it must end.
        let result = styles(
            "<p id=a><p id=b>",
            &[(Origin::Author, &css)],
            800.0,
            STYLE_WORK,
        );
        let time = start.elapsed();
        let start: String = css.chars().take(60).collect();
        assert!(time < Duration::from_secs(10), "{start} took {time:?}");
        drop(result);
    }
}
