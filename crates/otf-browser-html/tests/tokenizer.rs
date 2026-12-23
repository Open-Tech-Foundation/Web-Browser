//! What the html5lib tests, run by `tsr test:html5lib`, do not cover.

#![forbid(unsafe_code)]

use otf_browser_html::{Attribute, ErrorCode, Mode, Tag, Token, Tokenizer};

fn text(text: &str) -> Token {
    Token::Text(text.to_owned())
}

fn comment(text: &str) -> Token {
    Token::Comment(text.to_owned())
}

fn instruction(target: &str, data: &str) -> Token {
    Token::ProcessingInstruction {
        target: target.to_owned(),
        data: data.to_owned(),
    }
}

fn start(name: &str) -> Token {
    Token::StartTag(Tag {
        name: name.to_owned(),
        ..Tag::default()
    })
}

fn take(tokenizer: &mut Tokenizer) -> Vec<Token> {
    std::iter::from_fn(|| tokenizer.next_token()).collect()
}

/// All tokens but the last, which must be the end, and the errors.
fn tokens(html: &str) -> (Vec<Token>, Vec<ErrorCode>) {
    let mut tokenizer = Tokenizer::new();
    tokenizer.report_errors();
    tokenizer.push(html);
    tokenizer.finish();
    let mut tokens = take(&mut tokenizer);
    assert_eq!(tokens.pop(), Some(Token::EndOfFile));
    assert_eq!(tokenizer.next_token(), None);
    (
        tokens,
        tokenizer.take_errors().iter().map(|e| e.code).collect(),
    )
}

#[test]
fn processing_instructions() {
    assert_eq!(
        tokens("<?a-1 b?c >"),
        (vec![instruction("a-1", "b?c ")], vec![])
    );
    assert_eq!(tokens("<?_?>"), (vec![instruction("_", "")], vec![]));
    let disallowed = vec![ErrorCode::DisallowedProcessingInstructionTarget];
    assert_eq!(
        tokens(r#"<?XML version="1.0"?>"#),
        (vec![comment(r#"?XML version="1.0"?"#)], disallowed.clone())
    );
    assert_eq!(
        tokens("<?xml-stylesheet>"),
        (vec![comment("?xml-stylesheet")], disallowed)
    );
    assert_eq!(tokens("<?xmls>"), (vec![instruction("xmls", "")], vec![]));
    assert_eq!(
        tokens("<?a:b c>"),
        (
            vec![comment("?a:b c")],
            vec![ErrorCode::InvalidProcessingInstructionTarget]
        )
    );
}

#[test]
fn gives_what_it_can_and_waits_for_the_rest() {
    let mut tokenizer = Tokenizer::new();
    assert_eq!(tokenizer.next_token(), None);
    tokenizer.push("one <b");
    assert_eq!(take(&mut tokenizer), [text("one ")]);
    tokenizer.push(">two &am");
    assert_eq!(take(&mut tokenizer), [start("b"), text("two ")]);
    tokenizer.push("p; three");
    assert_eq!(take(&mut tokenizer), [text("& three")]);
    tokenizer.finish();
    tokenizer.push("ignored");
    assert_eq!(take(&mut tokenizer), [Token::EndOfFile]);
    assert_eq!(tokenizer.next_token(), None);
}

#[test]
fn line_endings_are_one_line_feed_however_they_are_cut() {
    for pieces in [
        &["a\r\nb\rc\r\r\nd\r"][..],
        &["a\r", "\nb\r", "c\r", "", "\r", "", "\nd\r"],
    ] {
        let mut tokenizer = Tokenizer::new();
        pieces.iter().for_each(|piece| tokenizer.push(piece));
        tokenizer.finish();
        assert_eq!(
            take(&mut tokenizer),
            [text("a\nb\nc\n\nd\n"), Token::EndOfFile]
        );
    }
}

#[test]
fn the_tree_builder_decides_before_the_next_token_is_read() {
    let mut tokenizer = Tokenizer::new();
    tokenizer.push("<title><b>&lt;</b></title><b>");
    assert_eq!(tokenizer.next_token(), Some(start("title")));
    tokenizer.set_mode(Mode::Rcdata);
    assert_eq!(
        take(&mut tokenizer),
        [
            text("<b><</b>"),
            Token::EndTag("title".to_owned()),
            start("b")
        ]
    );
}

#[test]
fn text_is_handed_over_before_cdata_is_decided() {
    let mut tokenizer = Tokenizer::new();
    tokenizer.push("a<![CDATA[<b>]]>");
    assert_eq!(tokenizer.next_token(), Some(text("a")));
    tokenizer.allow_cdata(true);
    assert_eq!(tokenizer.next_token(), Some(text("<b>")));
    tokenizer.allow_cdata(false);
    tokenizer.push("<![CDATA[<b>]]>");
    assert_eq!(tokenizer.next_token(), Some(comment("[CDATA[<b")));
}

#[test]
fn the_first_of_two_attributes_wins_however_many_there_are() {
    for count in [1, 15, 16, 17, 40] {
        let names: Vec<String> = (0..count).map(|i| format!("a{i}")).collect();
        let first: String = names.iter().map(|name| format!(" {name}=1")).collect();
        let second: String = names
            .iter()
            .map(|name| format!(" {}=2", name.to_uppercase()))
            .collect();
        let attributes = names
            .into_iter()
            .map(|name| Attribute {
                name,
                value: "1".to_owned(),
                ..Attribute::default()
            })
            .collect();
        let tag = Tag {
            name: "p".to_owned(),
            attributes,
            self_closing: false,
        };
        assert_eq!(
            tokens(&format!("<p{first}{second}>")),
            (
                vec![Token::StartTag(tag)],
                vec![ErrorCode::DuplicateAttribute; count]
            )
        );
    }
}

/// Each would take minutes or more if the time grew with the square of the size.
#[test]
fn hostile_pages_take_time_in_proportion() {
    const MANY: usize = 200_000;
    let attributes: String = (0..MANY).map(|i| format!(" a{i}")).collect();
    let (many, _) = tokens(&format!("<p{attributes}>"));
    assert!(matches!(&many[..], [Token::StartTag(tag)] if tag.attributes.len() == MANY));

    for piece in [
        "<", "&", "&#", "&no", "\0", "<!", "<!--", "--!", "]]", "</", "<a ", "\r",
    ] {
        let page = piece.repeat(MANY);
        let (_, errors) = tokens(&page);
        assert!(
            errors.len() <= 1000,
            "{piece}: {} errors kept",
            errors.len()
        );
        let mut tokenizer = Tokenizer::new();
        for _ in 0..MANY {
            tokenizer.push(piece);
            take(&mut tokenizer);
        }
        tokenizer.finish();
        assert_eq!(take(&mut tokenizer).last(), Some(&Token::EndOfFile));
    }
}

/// Numbers that look random and are the same in every run: xorshift64.
struct Random(u64);

impl Random {
    #[allow(clippy::unwrap_used, reason = "no limit here is zero")]
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let below = self.0.checked_rem(limit as u64).unwrap();
        usize::try_from(below).unwrap()
    }
}

/// Reads as a tree builder would, setting the mode after some tags.
fn read(tokenizer: &mut Tokenizer, all: &mut Vec<Token>) {
    while let Some(token) = tokenizer.next_token() {
        if let Token::StartTag(tag) = &token {
            match tag.name.as_str() {
                "title" => tokenizer.set_mode(Mode::Rcdata),
                "style" => tokenizer.set_mode(Mode::Rawtext),
                "script" => tokenizer.set_mode(Mode::ScriptData),
                "plaintext" => tokenizer.set_mode(Mode::Plaintext),
                name => tokenizer.allow_cdata(name == "svg"),
            }
        }
        assert_ne!(token, text(""));
        match (&token, all.last_mut()) {
            (Token::Text(next), Some(Token::Text(last))) => last.push_str(next),
            _ => all.push(token),
        }
    }
}

/// How the input is cut must not matter, whatever it is.
#[test]
fn pieces_give_the_same_as_the_whole() {
    #[rustfmt::skip]
    const PARTS: &[&str] = &[
        "<", ">", "/", "!", "?", "-", "--", "=", "\"", "'", "`", "&", "#", ";", "x", "]", "[", " ",
        "\t", "\n", "\r", "\r\n", "\x0C", "\0", "\x01", "\u{FFFE}", "\u{1F600}", "é", "த", "a", "B",
        "0", "9", "F", "</", "<!--", "-->", "--!>", "<!-", "<?", "?>", "<!DOCTYPE", " html", "PUBLIC",
        "system", "<![CDATA[", "]]>", "<p", "<svg>", "<title>", "</title>", "<style>", "</style",
        "<script>", "</script>", "<script", "class", " id=", "&amp;", "&amp", "&not", "in;", "&#",
        "&#x", "&#128;", "&#xD800;", "&#1114112;", "&notit;", "&ZZ;",
    ];
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    for round in 0..20_000 {
        let html: String = (0..random.below(24))
            .map(|_| PARTS[random.below(PARTS.len())])
            .collect();

        let mut whole = Tokenizer::new();
        whole.report_errors();
        whole.push(&html);
        whole.finish();
        let mut expected = Vec::new();
        read(&mut whole, &mut expected);
        assert_eq!(expected.last(), Some(&Token::EndOfFile), "{html:?}");

        let mut pieces = Tokenizer::new();
        pieces.report_errors();
        let mut found = Vec::new();
        let mut piece = String::new();
        for c in html.chars() {
            piece.push(c);
            if random.below(3) == 0 {
                pieces.push(&piece);
                piece.clear();
                read(&mut pieces, &mut found);
            }
        }
        pieces.push(&piece);
        pieces.finish();
        read(&mut pieces, &mut found);

        assert_eq!(found, expected, "round {round}: {html:?}");
        assert_eq!(
            pieces.take_errors(),
            whole.take_errors(),
            "round {round}: {html:?}"
        );
    }
}
