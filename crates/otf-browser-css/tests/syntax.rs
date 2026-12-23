//! CSS syntax: what css-parsing-tests do not cover.

#![forbid(unsafe_code)]

use otf_browser_css::{Content, Nth, Rule, Source, TokenKind, Values};

/// Rules and declarations in a short form.
fn outline(css: &str) -> Vec<String> {
    fn contents(values: &Values<'_>) -> Vec<String> {
        values.contents().map(content).collect()
    }
    fn content(content: Content<'_>) -> String {
        match content {
            Content::Declaration(d) => {
                format!(
                    "{}={}{}",
                    d.name,
                    d.value.text(),
                    if d.important { "!" } else { "" }
                )
            }
            Content::Rule(rule) => one(rule),
        }
    }
    fn one(rule: Rule<'_>) -> String {
        match rule {
            Rule::At(rule) => {
                let block = rule.block.map(|block| contents(&block));
                format!("@{}{}{block:?}", rule.name, rule.prelude.text())
            }
            Rule::Qualified(rule) => {
                format!("{}{:?}", rule.prelude.text().trim(), contents(&rule.block))
            }
        }
    }
    Source::new(css).values().rules().map(one).collect()
}

#[test]
fn declarations_and_rules_mix() {
    assert_eq!(
        outline("a{color:red;b:hover{x:y}&.c{}margin:0;@media print{top:1px;i{}}d:e}"),
        [r#"a["color=red", "b:hover[\"x=y\"]", "&.c[]", "margin=0", "@media print Some([\"top=1px\", \"i[]\"])", "d=e"]"#
            .replace("print Some", "printSome")]
    );
}

#[test]
fn a_block_is_a_whole_value_or_none_of_it() {
    // As trailing-braces.html of Web Platform Tests.
    assert_eq!(
        outline("a{color:green;color:red{};color:red {};x:{} !important;y:{}z}"),
        [r#"a["color=green", "color:red[]", "color:red[]", "x={}!", "y:[]"]"#]
    );
}

#[test]
fn what_looks_like_a_custom_property_is_no_rule() {
    // As custom-property-rule-ambiguity.html.
    assert_eq!(outline(".a{} --x:hover{} .b{}"), [".a[]", ".b[]"]);
    assert_eq!(outline(".a{} --x:hover{]} .b{}"), [".a[]", ".b[]"]);
    assert_eq!(
        outline("div{.a{} --x:hover{} .b{}; c:d}"),
        [r#"div[".a[]", "--x=hover{} .b{}", "c=d"]"#]
    );
    assert_eq!(
        outline("div{--x :a !important;--y:;}"),
        [r#"div["--x=a!", "--y="]"#]
    );
}

#[test]
fn the_end_of_the_text_closes_all() {
    assert_eq!(outline("a{b:c(d[e"), [r#"a["b=c(d[e"]"#]);
    // The end closes brackets, so this is not `!important`.
    assert_eq!(outline("a{b:(c !important"), [r#"a["b=(c !important"]"#]);
    assert_eq!(outline("a{b:c}/* d{e:f}"), [r#"a["b=c"]"#]);
}

#[test]
fn a_style_attribute_has_no_rules() {
    let source = Source::new("a:b; c{d:e} f:g; @h{} i:j }; k:l");
    let found: Vec<String> = source
        .values()
        .declarations()
        .map(|d| format!("{}={}", d.name, d.value.text()))
        .collect();
    assert_eq!(found, ["a=b", "i=j }", "k=l"]);
}

#[test]
fn text_is_as_it_was_written() {
    let source = Source::new("--a:  B /* c */ \\64  1E3 ;");
    let a = source
        .values()
        .declarations()
        .next()
        .expect("a declaration");
    assert_eq!(a.value.text(), "B /* c */ \\64  1E3");
    let parts = Source::new("a, b(c, d),, e,");
    let parts: Vec<&str> = parts
        .values()
        .split_commas()
        .map(|part| part.text())
        .collect();
    assert_eq!(parts, ["a", " b(c, d)", "", " e"]);
}

#[test]
fn numbers_have_an_end() {
    let number = |css: &str| match Source::new(css).values().next() {
        Some(otf_browser_css::Value::Token(TokenKind::Number(n))) => *n,
        other => panic!("{other:?}"),
    };
    assert_eq!(number("99999999999").integer, Some(i32::MAX));
    assert_eq!(number("-99999999999").integer, Some(i32::MIN));
    assert!(number("1e999").value.is_finite());
    assert!(number(&"9".repeat(1000)).value.is_finite());
    assert_eq!(number("1e-999").value.to_bits(), 0);
}

#[test]
fn places_of_nth_child() {
    let places = |css: &str| -> Vec<i32> {
        let nth = Nth::take(&mut Source::new(css).values()).expect("An+B");
        (1..=9).filter(|place| nth.contains(*place)).collect()
    };
    assert_eq!(places("odd"), [1, 3, 5, 7, 9]);
    assert_eq!(places("3n"), [3, 6, 9]);
    assert_eq!(places("3n - 1"), [2, 5, 8]);
    assert_eq!(places("-2n+5"), [1, 3, 5]);
    assert_eq!(places("4"), [4]);
    assert_eq!(places("n"), [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(places("-n"), []);
    assert_eq!(places("0n"), []);
    assert_eq!(places("99999999999n+2"), [2]);
}

/// What is quadratic somewhere takes minutes here.
#[test]
fn hostile_style_sheets_end_soon() {
    let many = 100_000;
    for part in [
        "{",
        "a{",
        "(",
        "a(",
        "[}",
        "}",
        "a:b{}",
        "a:{}b",
        "a:b ",
        "--a:b{}",
        "a{b:c;",
        "/*",
        "@a",
        "@a{",
        "url(",
        "\\",
        "\"\n",
        "!",
        "a:{}!",
        ",",
        "<!--",
        "a:{} /**/",
        "u+",
        "a{--b:{",
    ] {
        let css = part.repeat(many);
        for source in [Source::new(&css), Source::new(&format!("a{{{css}"))] {
            let mut waiting = vec![source.values()];
            let mut seen = 0_usize;
            while let Some(values) = waiting.pop() {
                for item in values.contents() {
                    seen = seen.saturating_add(1);
                    match item {
                        Content::Rule(Rule::At(rule)) => waiting.extend(rule.block),
                        Content::Rule(Rule::Qualified(rule)) => waiting.push(rule.block),
                        Content::Declaration(_) => {}
                    }
                }
            }
            seen = seen.saturating_add(source.values().rules().count());
            seen = seen.saturating_add(source.values().declarations().count());
            assert!(seen <= css.len().saturating_mul(4), "{part}");
        }
    }
}
