//! Any text as HTML, whole and in pieces: both must give the same tokens and
//! errors. The first byte is the mode, the second the size of a piece.
//!
//! An input counts as one that reaches this if it has more than text.
#![no_main]

use libfuzzer_sys::fuzz_target;
use otf_browser_fuzz::record;
use otf_browser_html::{Mode, ParseError, Token, Tokenizer};

fuzz_target!(|bytes: &[u8]| {
    let [mode, size, html @ ..] = bytes else {
        return record(false);
    };
    let mode = match mode % 6 {
        0 => Mode::Data,
        1 => Mode::Rcdata,
        2 => Mode::Rawtext,
        3 => Mode::ScriptData,
        4 => Mode::Plaintext,
        _ => Mode::CdataSection,
    };
    let html = String::from_utf8_lossy(html);
    let whole = read(mode, [&*html].into_iter());
    let characters: Vec<char> = html.chars().collect();
    let pieces: Vec<String> = characters
        .chunks(usize::from(size % 8) + 1)
        .map(|c| c.iter().collect())
        .collect();
    assert_eq!(whole, read(mode, pieces.iter().map(String::as_str)));
    assert_eq!(whole.0.last(), Some(&Token::EndOfFile));
    let is_text = |token: &Token| matches!(token, Token::Text(_) | Token::EndOfFile);
    record(!whole.0.iter().all(is_text));
});

fn read<'a>(mode: Mode, pieces: impl Iterator<Item = &'a str>) -> (Vec<Token>, Vec<ParseError>) {
    let mut tokenizer = Tokenizer::new();
    tokenizer.report_errors();
    tokenizer.set_mode(mode);
    tokenizer.set_last_start_tag("a");
    let mut tokens = Vec::new();
    for piece in pieces {
        tokenizer.push(piece);
        take(&mut tokenizer, &mut tokens);
    }
    tokenizer.finish();
    take(&mut tokenizer, &mut tokens);
    (tokens, tokenizer.take_errors())
}

fn take(tokenizer: &mut Tokenizer, tokens: &mut Vec<Token>) {
    while let Some(token) = tokenizer.next_token() {
        match (token, tokens.last_mut()) {
            (Token::Text(text), Some(Token::Text(last))) => {
                assert!(!text.is_empty());
                last.push_str(&text);
            }
            (token, _) => tokens.push(token),
        }
    }
}
