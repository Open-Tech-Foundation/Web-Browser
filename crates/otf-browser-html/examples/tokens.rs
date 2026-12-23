//! Prints the tokens of HTML, for `scripts/check-html5lib.py`.
//!
//! Each line of the input is a case: the mode, the last start tag or `-`, how
//! many characters to push at a time or 0 for all, and the HTML in hexadecimal.
//! Each line of the output is its tokens and errors, as JSON.

#![forbid(unsafe_code)]

use std::error::Error;
use std::io::{BufWriter, Write, stdin, stdout};

use otf_browser_html::{Mode, Token, Tokenizer};

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = BufWriter::new(stdout().lock());
    for line in stdin().lines() {
        writeln!(out, "{}", run(&line?)?)?;
    }
    Ok(out.flush()?)
}

fn run(case: &str) -> Result<String, Box<dyn Error>> {
    let mut fields = case.split(' ');
    let mut field = || fields.next().ok_or("a field is missing");
    let mode = match field()? {
        "data" => Mode::Data,
        "rcdata" => Mode::Rcdata,
        "rawtext" => Mode::Rawtext,
        "script" => Mode::ScriptData,
        "plaintext" => Mode::Plaintext,
        "cdata" => Mode::CdataSection,
        _ => return Err("unknown mode".into()),
    };
    let last_start_tag = field()?;
    let size: usize = field()?.parse()?;
    let bytes: Result<Vec<u8>, _> = field()?
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(&String::from_utf8_lossy(pair), 16))
        .collect();
    let html = String::from_utf8(bytes?)?;

    let mut tokenizer = Tokenizer::new();
    tokenizer.report_errors();
    tokenizer.set_mode(mode);
    if last_start_tag != "-" {
        tokenizer.set_last_start_tag(last_start_tag);
    }
    let mut tokens = Vec::new();
    let mut take = |tokenizer: &mut Tokenizer| {
        while let Some(token) = tokenizer.next_token() {
            tokens.push(token);
        }
    };
    if size == 0 {
        tokenizer.push(&html);
    } else {
        let characters: Vec<char> = html.chars().collect();
        for piece in characters.chunks(size) {
            tokenizer.push(&piece.iter().collect::<String>());
            take(&mut tokenizer);
        }
    }
    tokenizer.finish();
    take(&mut tokenizer);

    let tokens: Vec<String> = tokens.iter().map(token).collect();
    let errors: Vec<String> = tokenizer
        .take_errors()
        .iter()
        .map(|e| format!("[{},{},{}]", string(e.code.as_str()), e.line, e.column))
        .collect();
    Ok(format!("[[{}],[{}]]", tokens.join(","), errors.join(",")))
}

/// In the notation of the html5lib tests.
fn token(token: &Token) -> String {
    let optional = |id: &Option<String>| id.as_deref().map_or("null".to_owned(), string);
    match token {
        Token::Doctype(d) => format!(
            r#"["DOCTYPE",{},{},{},{}]"#,
            optional(&d.name),
            optional(&d.public_id),
            optional(&d.system_id),
            !d.force_quirks
        ),
        Token::StartTag(tag) => {
            let attributes: Vec<String> = tag
                .attributes
                .iter()
                .map(|a| format!("{}:{}", string(&a.name), string(&a.value)))
                .collect();
            let closing = if tag.self_closing { ",true" } else { "" };
            format!(
                r#"["StartTag",{},{{{}}}{closing}]"#,
                string(&tag.name),
                attributes.join(",")
            )
        }
        Token::EndTag(name) => format!(r#"["EndTag",{}]"#, string(name)),
        Token::Comment(text) => format!(r#"["Comment",{}]"#, string(text)),
        Token::ProcessingInstruction { target, data } => {
            format!(
                r#"["ProcessingInstruction",{},{}]"#,
                string(target),
                string(data)
            )
        }
        Token::Text(text) => format!(r#"["Character",{}]"#, string(text)),
        Token::EndOfFile => r#"["EndOfFile"]"#.to_owned(),
    }
}

fn string(text: &str) -> String {
    let mut quoted = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => quoted.extend(['\\', c]),
            c if c.is_control() => quoted.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}
