//! Prints what CSS becomes, for `scripts/check-css.py`.
//!
//! Each line of the input is what to read it as and the CSS in hexadecimal. Each
//! line of the output is JSON, in the notation of css-parsing-tests.

#![forbid(unsafe_code)]

use std::error::Error;
use std::fmt::Write as _;
use std::io::{BufWriter, Write, stdin, stdout};

use otf_browser_css::{
    Bracket, Content, Declaration, Nth, Number, Rule, Source, TokenKind, Value, Values,
};

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(stdout().lock());
    for line in stdin().lines() {
        let line = line?;
        let (kind, hex) = line.split_once(' ').ok_or("no CSS")?;
        let bytes: Result<Vec<u8>, _> = hex
            .as_bytes()
            .chunks(2)
            .map(|pair| u8::from_str_radix(&String::from_utf8_lossy(pair), 16))
            .collect();
        writeln!(out, "{}", run(kind, &String::from_utf8(bytes?)?))?;
    }
    Ok(out.flush()?)
}

fn run(kind: &str, css: &str) -> String {
    let source = if kind == "ranges" {
        Source::with_unicode_ranges(css)
    } else {
        Source::new(css)
    };
    let mut values = source.values();
    let null = || "null".to_owned();
    match kind {
        "stylesheet" => array("", values.rules().map(rule)),
        "contents" => array("", values.contents().map(content)),
        "declarations" => array("", values.declarations().map(declaration)),
        "rule" => values.as_rule().map_or_else(null, rule),
        "declaration" => values.as_declaration().map_or_else(null, declaration),
        "nth" => {
            let nth = Nth::take(&mut values);
            values.skip_whitespace();
            nth.filter(|_| values.is_empty())
                .map_or_else(null, |nth| format!("[{},{}]", nth.step, nth.offset))
        }
        _ => array("", values.map(value)),
    }
}

fn content(content: Content<'_>) -> String {
    match content {
        Content::Declaration(d) => declaration(d),
        Content::Rule(r) => rule(r),
    }
}

fn rule(rule: Rule<'_>) -> String {
    match rule {
        Rule::At(rule) => format!(
            "[\"at-rule\",{},{},{}]",
            string(rule.name),
            list(rule.prelude),
            rule.block.map_or_else(|| "null".to_owned(), list)
        ),
        Rule::Qualified(rule) => {
            format!(
                "[\"qualified rule\",{},{}]",
                list(rule.prelude),
                list(rule.block)
            )
        }
    }
}

fn declaration(d: Declaration<'_>) -> String {
    format!(
        "[\"declaration\",{},{},{}]",
        string(d.name),
        list(d.value),
        d.important
    )
}

fn list(values: Values<'_>) -> String {
    array("", values.map(value))
}

fn array(first: &str, items: impl Iterator<Item = String>) -> String {
    let first = (!first.is_empty()).then(|| first.to_owned());
    format!(
        "[{}]",
        first.into_iter().chain(items).collect::<Vec<_>>().join(",")
    )
}

fn value(item: Value<'_>) -> String {
    match item {
        Value::Function(name, inside) => {
            array(&format!("\"function\",{}", string(name)), inside.map(value))
        }
        Value::Block(bracket, inside) => {
            let name = match bracket {
                Bracket::Round => "\"()\"",
                Bracket::Square => "\"[]\"",
                Bracket::Curly => "\"{}\"",
            };
            array(name, inside.map(value))
        }
        Value::Token(kind) => token(kind),
    }
}

fn token(kind: &TokenKind) -> String {
    let number = |n: &Number| {
        let kind = if n.integer.is_some() {
            "integer"
        } else {
            "number"
        };
        format!("{:?},\"{kind}\"", n.value)
    };
    match kind {
        TokenKind::Ident(name) => format!("[\"ident\",{}]", string(name)),
        TokenKind::AtKeyword(name) => format!("[\"at-keyword\",{}]", string(name)),
        TokenKind::Hash { name, is_id } => {
            let kind = if *is_id { "id" } else { "unrestricted" };
            format!("[\"hash\",{},\"{kind}\"]", string(name))
        }
        TokenKind::String(text) => format!("[\"string\",{}]", string(text)),
        TokenKind::Url(address) => format!("[\"url\",{}]", string(address)),
        TokenKind::BadString => "[\"error\",\"bad-string\"]".to_owned(),
        TokenKind::BadUrl => "[\"error\",\"bad-url\"]".to_owned(),
        TokenKind::Number(n) => format!("[\"number\",{}]", number(n)),
        TokenKind::Percentage(n) => format!("[\"percentage\",{}]", number(n)),
        TokenKind::Dimension(n, unit) => {
            format!("[\"dimension\",{},{}]", number(n), string(unit))
        }
        TokenKind::UnicodeRange { start, end } => format!("[\"unicode-range\",{start},{end}]"),
        TokenKind::Whitespace => "\" \"".to_owned(),
        TokenKind::Cdo => "\"<!--\"".to_owned(),
        TokenKind::Cdc => "\"-->\"".to_owned(),
        TokenKind::Colon => "\":\"".to_owned(),
        TokenKind::Semicolon => "\";\"".to_owned(),
        TokenKind::Comma => "\",\"".to_owned(),
        TokenKind::Close(Bracket::Round) => "[\"error\",\")\"]".to_owned(),
        TokenKind::Close(Bracket::Square) => "[\"error\",\"]\"]".to_owned(),
        TokenKind::Close(Bracket::Curly) => "[\"error\",\"}\"]".to_owned(),
        TokenKind::Delim(c) => string(&c.to_string()),
        TokenKind::Function(_) | TokenKind::Open(_) => "\"never on its own\"".to_owned(),
    }
}

fn string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\0'..='\x1F' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            _ => out.push(c),
        }
    }
    out + "\""
}
