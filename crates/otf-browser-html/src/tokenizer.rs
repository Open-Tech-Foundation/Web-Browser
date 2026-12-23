use std::collections::HashSet;
use std::mem;

use crate::character_reference::{longest_name, replacement};
use crate::error::{At, ErrorCode, ParseError, Reporter, is_control, is_noncharacter};
use crate::input::{Input, Wait};
use crate::token::{Attribute, Doctype, Tag, Token};

/// Above this many attributes, a tag's names are looked up in a set. Comparing
/// each with all the others would let one tag take minutes.
const COMPARED_ATTRIBUTES: usize = 16;

/// How to read what comes next. The tree builder sets it after some start tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Markup, as everywhere else.
    Data,
    /// Text with character references, up to the end tag: `<title>`, `<textarea>`.
    Rcdata,
    /// Text up to the end tag: `<style>` and others.
    Rawtext,
    /// Text up to the end tag, with the exceptions of `<script>`.
    ScriptData,
    /// Text up to the end of the input: `<plaintext>`.
    Plaintext,
    /// Text up to `]]>`. Entered from markup, if
    /// [allowed](Tokenizer::allow_cdata).
    CdataSection,
}

/// The states of the standard's state machine. States that differ only in the
/// text around them are one here, with a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Data,
    Raw(Raw),
    Plaintext,
    TagOpen,
    EndTagOpen,
    TagName,
    RawLessThan(Raw),
    RawEndTagOpen(Raw),
    RawEndTagName(Raw),
    ScriptEscapeStart,
    ScriptEscapeStartDash,
    ScriptEscapedDash,
    ScriptEscapedDashDash,
    ScriptDoubleEscapeStart,
    ScriptDoubleEscaped,
    ScriptDoubleEscapedDash,
    ScriptDoubleEscapedDashDash,
    ScriptDoubleEscapedLessThan,
    ScriptDoubleEscapeEnd,
    BeforeAttributeName,
    AttributeName,
    AfterAttributeName,
    BeforeAttributeValue,
    AttributeValue(Quote),
    AttributeValueUnquoted,
    AfterAttributeValue,
    SelfClosingStartTag,
    BogusComment,
    MarkupDeclarationOpen,
    CommentStart,
    CommentStartDash,
    Comment,
    CommentLessThan,
    CommentLessThanBang,
    CommentLessThanBangDash,
    CommentLessThanBangDashDash,
    CommentEndDash,
    CommentEnd,
    CommentEndBang,
    Doctype,
    BeforeDoctypeName,
    DoctypeName,
    AfterDoctypeName,
    AfterDoctypeKeyword(Identifier),
    BeforeDoctypeIdentifier(Identifier),
    DoctypeIdentifier(Identifier, Quote),
    AfterDoctypePublicIdentifier,
    BetweenDoctypeIdentifiers,
    AfterDoctypeSystemIdentifier,
    BogusDoctype,
    CdataSection,
    CdataSectionBracket,
    CdataSectionEnd,
    ProcessingInstructionOpen,
    ProcessingInstructionTarget,
    AfterProcessingInstructionTarget,
    ProcessingInstructionData,
    ProcessingInstructionQuestionable,
    CharacterReference,
    NamedCharacterReference,
    AmbiguousAmpersand,
    NumericCharacterReference,
    HexadecimalCharacterReferenceStart,
    HexadecimalCharacterReference,
    DecimalCharacterReference,
}

/// Text that only its own end tag ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Raw {
    Rcdata,
    Rawtext,
    Script,
    /// A script, after `<!--`.
    ScriptEscaped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quote {
    Single,
    Double,
}

impl Quote {
    const fn char(self) -> char {
        match self {
            Self::Single => '\'',
            Self::Double => '"',
        }
    }

    const fn byte(self) -> u8 {
        match self {
            Self::Single => b'\'',
            Self::Double => b'"',
        }
    }
}

/// The two identifiers of a DOCTYPE.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Identifier {
    Public,
    System,
}

impl Identifier {
    /// Picks the error about this identifier.
    const fn pick(self, public: ErrorCode, system: ErrorCode) -> ErrorCode {
        match self {
            Self::Public => public,
            Self::System => system,
        }
    }

    const fn missing(self) -> ErrorCode {
        self.pick(
            ErrorCode::MissingDoctypePublicIdentifier,
            ErrorCode::MissingDoctypeSystemIdentifier,
        )
    }

    const fn missing_quote(self) -> ErrorCode {
        self.pick(
            ErrorCode::MissingQuoteBeforeDoctypePublicIdentifier,
            ErrorCode::MissingQuoteBeforeDoctypeSystemIdentifier,
        )
    }
}

/// Turns HTML text into [`Token`]s.
///
/// [Push](Self::push) text as it arrives, and take tokens until there are none.
/// Between two tokens, whoever builds the tree says how to read on, with
/// [`set_mode`](Self::set_mode) and [`allow_cdata`](Self::allow_cdata); the
/// tokeniser never reads past a token that could change that.
#[derive(Debug)]
pub struct Tokenizer {
    input: Input,
    reporter: Reporter,
    state: State,
    /// Where a character reference goes back to.
    return_state: State,
    cdata_allowed: bool,

    /// Text to hand over before any other token.
    text: String,
    ready: Option<Token>,
    ended: bool,

    tag: Tag,
    tag_is_end: bool,
    attribute: Option<Attribute>,
    attribute_is_duplicate: bool,
    /// The names in `tag`, once there are many.
    attribute_names: HashSet<String>,
    last_start_tag: String,
    comment: String,
    doctype: Doctype,
    instruction_target: String,
    instruction_data: String,
    /// The standard's temporary buffer.
    buffer: String,
    /// The number of a numeric character reference.
    number: u32,
}

impl Default for Tokenizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Tokenizer {
    /// A tokeniser with no input, in [`Mode::Data`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            input: Input::default(),
            reporter: Reporter::new(),
            state: State::Data,
            return_state: State::Data,
            cdata_allowed: false,
            text: String::new(),
            ready: None,
            ended: false,
            tag: Tag::default(),
            tag_is_end: false,
            attribute: None,
            attribute_is_duplicate: false,
            attribute_names: HashSet::new(),
            last_start_tag: String::new(),
            comment: String::new(),
            doctype: Doctype::default(),
            instruction_target: String::new(),
            instruction_data: String::new(),
            buffer: String::new(),
            number: 0,
        }
    }

    /// Adds text to the end of the input. Does nothing after
    /// [`finish`](Self::finish).
    pub fn push(&mut self, text: &str) {
        self.reporter.catch_up(&self.input);
        self.reporter.drop_front(self.input.push(text));
    }

    /// Says that no more input will come.
    pub fn finish(&mut self) {
        self.input.finish();
    }

    /// The next token. `None` means that more input is needed, or, after
    /// [`Token::EndOfFile`], that there is no more.
    pub fn next_token(&mut self) -> Option<Token> {
        loop {
            if self.ready.is_some() {
                return self.take_text().or_else(|| self.ready.take());
            }
            if self.ended {
                return None;
            }
            if self.step().is_err() {
                return self.take_text();
            }
        }
    }

    /// Changes how the input after the last token is read.
    pub fn set_mode(&mut self, mode: Mode) {
        self.state = match mode {
            Mode::Data => State::Data,
            Mode::Rcdata => State::Raw(Raw::Rcdata),
            Mode::Rawtext => State::Raw(Raw::Rawtext),
            Mode::ScriptData => State::Raw(Raw::Script),
            Mode::Plaintext => State::Plaintext,
            Mode::CdataSection => State::CdataSection,
        };
    }

    /// Says whether `<![CDATA[` starts a CDATA section, as it does inside SVG and
    /// MathML. Otherwise it starts a comment.
    pub fn allow_cdata(&mut self, allowed: bool) {
        self.cdata_allowed = allowed;
    }

    /// Names the element whose end tag ends [`Mode::Rcdata`], [`Mode::Rawtext`] and
    /// [`Mode::ScriptData`]. Only for parsing a fragment, where no start tag did.
    pub fn set_last_start_tag(&mut self, name: &str) {
        name.clone_into(&mut self.last_start_tag);
    }

    /// Collects parse errors from now on, for [`take_errors`](Self::take_errors).
    pub fn report_errors(&mut self) {
        self.reporter.enable();
    }

    /// The errors since the last call. After a thousand, more are dropped.
    pub fn take_errors(&mut self) -> Vec<ParseError> {
        self.reporter.catch_up(&self.input);
        self.reporter.take()
    }

    fn take_text(&mut self) -> Option<Token> {
        (!self.text.is_empty()).then(|| Token::Text(mem::take(&mut self.text)))
    }

    /// Runs one state of the state machine.
    ///
    /// It may be run again with more input after [`Wait`], so a state changes
    /// nothing before it has all the input it needs.
    fn step(&mut self) -> Result<(), Wait> {
        match self.state {
            State::Data => self.data(),
            State::Raw(raw) => self.raw(raw),
            State::Plaintext => self.plaintext(),
            State::TagOpen => self.tag_open(),
            State::EndTagOpen => self.end_tag_open(),
            State::TagName => self.tag_name(),
            State::RawLessThan(raw) => self.raw_less_than(raw),
            State::RawEndTagOpen(raw) => self.raw_end_tag_open(raw),
            State::RawEndTagName(raw) => self.raw_end_tag_name(raw),
            State::ScriptEscapeStart => self.script_escape_start(State::ScriptEscapeStartDash),
            State::ScriptEscapeStartDash => self.script_escape_start(State::ScriptEscapedDashDash),
            State::ScriptEscapedDash => self.script_escaped_dash(false),
            State::ScriptEscapedDashDash => self.script_escaped_dash(true),
            State::ScriptDoubleEscapeStart => self
                .script_double_escape(State::ScriptDoubleEscaped, State::Raw(Raw::ScriptEscaped)),
            State::ScriptDoubleEscaped => self.script_double_escaped(),
            State::ScriptDoubleEscapedDash => self.script_double_escaped_dash(false),
            State::ScriptDoubleEscapedDashDash => self.script_double_escaped_dash(true),
            State::ScriptDoubleEscapedLessThan => self.script_double_escaped_less_than(),
            State::ScriptDoubleEscapeEnd => self
                .script_double_escape(State::Raw(Raw::ScriptEscaped), State::ScriptDoubleEscaped),
            State::BeforeAttributeName => self.before_attribute_name(),
            State::AttributeName => self.attribute_name(),
            State::AfterAttributeName => self.after_attribute_name(),
            State::BeforeAttributeValue => self.before_attribute_value(),
            State::AttributeValue(quote) => self.attribute_value(quote),
            State::AttributeValueUnquoted => self.attribute_value_unquoted(),
            State::AfterAttributeValue => self.after_attribute_value(),
            State::SelfClosingStartTag => self.self_closing_start_tag(),
            State::BogusComment => self.bogus_comment(),
            State::MarkupDeclarationOpen => self.markup_declaration_open(),
            State::CommentStart => self.comment_start(),
            State::CommentStartDash => self.comment_start_dash(),
            State::Comment => self.comment(),
            State::CommentLessThan => self.comment_less_than(),
            State::CommentLessThanBang => self.comment_less_than_bang(),
            State::CommentLessThanBangDash => self.comment_less_than_bang_dash(),
            State::CommentLessThanBangDashDash => self.comment_less_than_bang_dash_dash(),
            State::CommentEndDash => self.comment_end_dash(),
            State::CommentEnd => self.comment_end(),
            State::CommentEndBang => self.comment_end_bang(),
            State::Doctype => self.doctype(),
            State::BeforeDoctypeName => self.before_doctype_name(),
            State::DoctypeName => self.doctype_name(),
            State::AfterDoctypeName => self.after_doctype_name(),
            State::AfterDoctypeKeyword(which) => self.after_doctype_keyword(which),
            State::BeforeDoctypeIdentifier(which) => self.before_doctype_identifier(which),
            State::DoctypeIdentifier(which, quote) => self.doctype_identifier(which, quote),
            State::AfterDoctypePublicIdentifier => self.after_doctype_public_identifier(),
            State::BetweenDoctypeIdentifiers => self.between_doctype_identifiers(),
            State::AfterDoctypeSystemIdentifier => self.after_doctype_system_identifier(),
            State::BogusDoctype => self.bogus_doctype(),
            State::CdataSection => self.cdata_section(),
            State::CdataSectionBracket => self.cdata_section_bracket(),
            State::CdataSectionEnd => self.cdata_section_end(),
            State::ProcessingInstructionOpen => self.processing_instruction_open(),
            State::ProcessingInstructionTarget => self.processing_instruction_target(),
            State::AfterProcessingInstructionTarget => self.after_processing_instruction_target(),
            State::ProcessingInstructionData => self.processing_instruction_data(),
            State::ProcessingInstructionQuestionable => self.processing_instruction_questionable(),
            State::CharacterReference => self.character_reference(),
            State::NamedCharacterReference => self.named_character_reference(),
            State::AmbiguousAmpersand => self.ambiguous_ampersand(),
            State::NumericCharacterReference => self.numeric_character_reference(),
            State::HexadecimalCharacterReferenceStart => {
                self.hexadecimal_character_reference_start()
            }
            State::HexadecimalCharacterReference => self.digits(16),
            State::DecimalCharacterReference => self.digits(10),
        }
    }

    // What the states are made of.

    fn error(&mut self, code: ErrorCode) {
        self.reporter.report(code, &self.input, At::Current);
    }

    /// An error at the end of the input, or at a character not read yet.
    fn error_next(&mut self, code: ErrorCode) {
        self.reporter.report(code, &self.input, At::Next);
    }

    fn reconsume(&mut self, c: Option<char>, state: State) {
        self.input.put_back(c);
        self.state = state;
    }

    fn emit(&mut self, token: Token) {
        self.ready = Some(token);
        self.state = State::Data;
    }

    fn emit_end(&mut self) {
        self.emit(Token::EndOfFile);
        self.ended = true;
    }

    fn emit_comment(&mut self) {
        let comment = mem::take(&mut self.comment);
        self.emit(Token::Comment(comment));
    }

    fn emit_doctype(&mut self) {
        let doctype = mem::take(&mut self.doctype);
        self.emit(Token::Doctype(doctype));
    }

    fn emit_instruction(&mut self) {
        let target = mem::take(&mut self.instruction_target);
        let data = mem::take(&mut self.instruction_data);
        self.emit(Token::ProcessingInstruction { target, data });
    }

    fn emit_tag(&mut self) {
        self.end_attribute();
        let tag = mem::take(&mut self.tag);
        if self.tag_is_end {
            if !tag.attributes.is_empty() {
                self.error(ErrorCode::EndTagWithAttributes);
            }
            if tag.self_closing {
                self.error(ErrorCode::EndTagWithTrailingSolidus);
            }
            self.emit(Token::EndTag(tag.name));
        } else {
            self.last_start_tag.clone_from(&tag.name);
            self.emit(Token::StartTag(tag));
        }
    }

    // Text.

    fn data(&mut self) -> Result<(), Wait> {
        self.text
            .push_str(self.input.run(|b| matches!(b, b'&' | b'<' | 0)));
        match self.input.consume()? {
            Some('&') => self.start_character_reference(),
            Some('<') => self.state = State::TagOpen,
            Some(c) => {
                self.error(ErrorCode::UnexpectedNullCharacter);
                self.text.push(c);
            }
            None => self.emit_end(),
        }
        Ok(())
    }

    /// The RCDATA, RAWTEXT, script data and script data escaped states.
    fn raw(&mut self, raw: Raw) -> Result<(), Wait> {
        self.text.push_str(self.input.run(|b| match b {
            b'<' | 0 => true,
            b'&' => raw == Raw::Rcdata,
            b'-' => raw == Raw::ScriptEscaped,
            _ => false,
        }));
        match self.input.consume()? {
            Some('&') => self.start_character_reference(),
            Some('<') => self.state = State::RawLessThan(raw),
            Some('-') => {
                self.text.push('-');
                self.state = State::ScriptEscapedDash;
            }
            Some(_) => self.null_in_text(),
            None if raw == Raw::ScriptEscaped => self.end_in_script_comment(),
            None => self.emit_end(),
        }
        Ok(())
    }

    fn plaintext(&mut self) -> Result<(), Wait> {
        self.text.push_str(self.input.run(|b| b == 0));
        match self.input.consume()? {
            Some(_) => self.null_in_text(),
            None => self.emit_end(),
        }
        Ok(())
    }

    fn null_in_text(&mut self) {
        self.error(ErrorCode::UnexpectedNullCharacter);
        self.text.push(char::REPLACEMENT_CHARACTER);
    }

    fn raw_less_than(&mut self, raw: Raw) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('/') => {
                self.buffer.clear();
                self.state = State::RawEndTagOpen(raw);
            }
            Some('!') if raw == Raw::Script => {
                self.text.push_str("<!");
                self.state = State::ScriptEscapeStart;
            }
            c @ Some('a'..='z' | 'A'..='Z') if raw == Raw::ScriptEscaped => {
                self.buffer.clear();
                self.text.push('<');
                self.reconsume(c, State::ScriptDoubleEscapeStart);
            }
            c => {
                self.text.push('<');
                self.reconsume(c, State::Raw(raw));
            }
        }
        Ok(())
    }

    fn raw_end_tag_open(&mut self, raw: Raw) -> Result<(), Wait> {
        let c = self.input.consume()?;
        if c.is_some_and(|c| c.is_ascii_alphabetic()) {
            self.start_tag(true);
            self.reconsume(c, State::RawEndTagName(raw));
        } else {
            self.text.push_str("</");
            self.reconsume(c, State::Raw(raw));
        }
        Ok(())
    }

    fn raw_end_tag_name(&mut self, raw: Raw) -> Result<(), Wait> {
        let c = self.input.consume()?;
        // Only the end tag of the element that the text is in ends the text.
        let ends = !self.last_start_tag.is_empty() && self.tag.name == self.last_start_tag;
        match c {
            Some(' ' | '\t' | '\n' | '\x0C') if ends => self.state = State::BeforeAttributeName,
            Some('/') if ends => self.state = State::SelfClosingStartTag,
            Some('>') if ends => self.emit_tag(),
            Some(c) if c.is_ascii_alphabetic() => {
                self.tag.name.push(c.to_ascii_lowercase());
                self.buffer.push(c);
            }
            c => {
                self.text.push_str("</");
                self.text.push_str(&self.buffer);
                self.reconsume(c, State::Raw(raw));
            }
        }
        Ok(())
    }

    // Scripts that contain what looks like a comment.

    fn end_in_script_comment(&mut self) {
        self.error_next(ErrorCode::EofInScriptHtmlCommentLikeText);
        self.emit_end();
    }

    /// The script data escape start and escape start dash states.
    fn script_escape_start(&mut self, after_dash: State) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('-') => {
                self.text.push('-');
                self.state = after_dash;
            }
            c => self.reconsume(c, State::Raw(Raw::Script)),
        }
        Ok(())
    }

    /// The script data escaped dash and dash dash states.
    fn script_escaped_dash(&mut self, second: bool) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('-') => {
                self.text.push('-');
                self.state = State::ScriptEscapedDashDash;
            }
            Some('<') => self.state = State::RawLessThan(Raw::ScriptEscaped),
            Some('>') if second => {
                self.text.push('>');
                self.state = State::Raw(Raw::Script);
            }
            None => self.end_in_script_comment(),
            c => self.reconsume(c, State::Raw(Raw::ScriptEscaped)),
        }
        Ok(())
    }

    /// The script data double escape start and end states.
    fn script_double_escape(&mut self, script: State, other: State) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(c @ (' ' | '\t' | '\n' | '\x0C' | '/' | '>')) => {
                self.text.push(c);
                self.state = if self.buffer == "script" {
                    script
                } else {
                    other
                };
            }
            Some(c) if c.is_ascii_alphabetic() => {
                self.buffer.push(c.to_ascii_lowercase());
                self.text.push(c);
            }
            // Where a double escape starts, this leaves it; where one ends, this
            // stays in it. `other` is that state in both.
            c => self.reconsume(c, other),
        }
        Ok(())
    }

    fn script_double_escaped(&mut self) -> Result<(), Wait> {
        self.text
            .push_str(self.input.run(|b| matches!(b, b'-' | b'<' | 0)));
        match self.input.consume()? {
            Some('-') => {
                self.text.push('-');
                self.state = State::ScriptDoubleEscapedDash;
            }
            Some('<') => {
                self.text.push('<');
                self.state = State::ScriptDoubleEscapedLessThan;
            }
            Some(_) => self.null_in_text(),
            None => self.end_in_script_comment(),
        }
        Ok(())
    }

    /// The script data double escaped dash and dash dash states.
    fn script_double_escaped_dash(&mut self, second: bool) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('-') => {
                self.text.push('-');
                self.state = State::ScriptDoubleEscapedDashDash;
            }
            Some('>') if second => {
                self.text.push('>');
                self.state = State::Raw(Raw::Script);
            }
            None => self.end_in_script_comment(),
            c => self.reconsume(c, State::ScriptDoubleEscaped),
        }
        Ok(())
    }

    fn script_double_escaped_less_than(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('/') => {
                self.buffer.clear();
                self.text.push('/');
                self.state = State::ScriptDoubleEscapeEnd;
            }
            c => self.reconsume(c, State::ScriptDoubleEscaped),
        }
        Ok(())
    }

    // Tags.

    fn start_tag(&mut self, is_end: bool) {
        self.tag = Tag::default();
        self.tag_is_end = is_end;
        self.attribute = None;
        self.attribute_names.clear();
    }

    fn tag_open(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('!') => self.state = State::MarkupDeclarationOpen,
            Some('/') => self.state = State::EndTagOpen,
            Some('?') => {
                self.buffer.clear();
                self.state = State::ProcessingInstructionOpen;
            }
            c @ Some('a'..='z' | 'A'..='Z') => {
                self.start_tag(false);
                self.reconsume(c, State::TagName);
            }
            None => {
                self.error_next(ErrorCode::EofBeforeTagName);
                self.text.push('<');
                self.emit_end();
            }
            c => {
                self.error(ErrorCode::InvalidFirstCharacterOfTagName);
                self.text.push('<');
                self.reconsume(c, State::Data);
            }
        }
        Ok(())
    }

    fn end_tag_open(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            c @ Some('a'..='z' | 'A'..='Z') => {
                self.start_tag(true);
                self.reconsume(c, State::TagName);
            }
            Some('>') => {
                self.error(ErrorCode::MissingEndTagName);
                self.state = State::Data;
            }
            None => {
                self.error_next(ErrorCode::EofBeforeTagName);
                self.text.push_str("</");
                self.emit_end();
            }
            c => {
                self.error(ErrorCode::InvalidFirstCharacterOfTagName);
                self.comment.clear();
                self.reconsume(c, State::BogusComment);
            }
        }
        Ok(())
    }

    fn tag_name(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => self.state = State::BeforeAttributeName,
            Some('/') => self.state = State::SelfClosingStartTag,
            Some('>') => self.emit_tag(),
            Some('\0') => {
                self.error(ErrorCode::UnexpectedNullCharacter);
                self.tag.name.push(char::REPLACEMENT_CHARACTER);
            }
            Some(c) => self.tag.name.push(c.to_ascii_lowercase()),
            None => self.end_in_tag(),
        }
        Ok(())
    }

    /// A tag that the input ends in is dropped.
    fn end_in_tag(&mut self) {
        self.error_next(ErrorCode::EofInTag);
        self.emit_end();
    }

    fn start_attribute(&mut self) {
        self.end_attribute();
        self.attribute = Some(Attribute::default());
        self.attribute_is_duplicate = false;
    }

    /// Checks a complete name against the tag's other attributes.
    fn end_attribute_name(&mut self) {
        let Some(attribute) = &self.attribute else {
            return;
        };
        let name = &attribute.name;
        self.attribute_is_duplicate = if self.tag.attributes.len() < COMPARED_ATTRIBUTES {
            self.tag.attributes.iter().any(|other| other.name == *name)
        } else {
            if self.attribute_names.is_empty() {
                let names = self.tag.attributes.iter().map(|other| other.name.clone());
                self.attribute_names.extend(names);
            }
            !self.attribute_names.insert(name.clone())
        };
        if self.attribute_is_duplicate {
            self.error(ErrorCode::DuplicateAttribute);
        }
    }

    /// Adds the current attribute to the tag, unless its name is there already.
    fn end_attribute(&mut self) {
        if let Some(attribute) = self.attribute.take()
            && !self.attribute_is_duplicate
        {
            self.tag.attributes.push(attribute);
        }
    }

    fn push_to_name(&mut self, c: char) {
        if let Some(attribute) = &mut self.attribute {
            attribute.name.push(c);
        }
    }

    fn push_to_value(&mut self, c: char) {
        if let Some(attribute) = &mut self.attribute {
            attribute.value.push(c);
        }
    }

    fn before_attribute_name(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => {}
            c @ (Some('/' | '>') | None) => self.reconsume(c, State::AfterAttributeName),
            Some('=') => {
                self.error(ErrorCode::UnexpectedEqualsSignBeforeAttributeName);
                self.start_attribute();
                self.push_to_name('=');
                self.state = State::AttributeName;
            }
            c => {
                self.start_attribute();
                self.reconsume(c, State::AttributeName);
            }
        }
        Ok(())
    }

    fn attribute_name(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            c @ (Some(' ' | '\t' | '\n' | '\x0C' | '/' | '>') | None) => {
                self.end_attribute_name();
                self.reconsume(c, State::AfterAttributeName);
            }
            Some('=') => {
                self.end_attribute_name();
                self.state = State::BeforeAttributeValue;
            }
            Some('\0') => {
                self.error(ErrorCode::UnexpectedNullCharacter);
                self.push_to_name(char::REPLACEMENT_CHARACTER);
            }
            Some(c) => {
                if matches!(c, '"' | '\'' | '<') {
                    self.error(ErrorCode::UnexpectedCharacterInAttributeName);
                }
                self.push_to_name(c.to_ascii_lowercase());
            }
        }
        Ok(())
    }

    fn after_attribute_name(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => {}
            Some('/') => self.state = State::SelfClosingStartTag,
            Some('=') => self.state = State::BeforeAttributeValue,
            Some('>') => self.emit_tag(),
            None => self.end_in_tag(),
            c => {
                self.start_attribute();
                self.reconsume(c, State::AttributeName);
            }
        }
        Ok(())
    }

    fn before_attribute_value(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => {}
            Some('"') => self.state = State::AttributeValue(Quote::Double),
            Some('\'') => self.state = State::AttributeValue(Quote::Single),
            Some('>') => {
                self.error(ErrorCode::MissingAttributeValue);
                self.emit_tag();
            }
            c => self.reconsume(c, State::AttributeValueUnquoted),
        }
        Ok(())
    }

    /// The two quoted attribute value states.
    fn attribute_value(&mut self, quote: Quote) -> Result<(), Wait> {
        let run = self
            .input
            .run(|b| b == quote.byte() || matches!(b, b'&' | 0));
        if let Some(attribute) = &mut self.attribute {
            attribute.value.push_str(run);
        }
        match self.input.consume()? {
            Some('&') => self.start_character_reference(),
            Some('\0') => {
                self.error(ErrorCode::UnexpectedNullCharacter);
                self.push_to_value(char::REPLACEMENT_CHARACTER);
            }
            Some(_) => self.state = State::AfterAttributeValue,
            None => self.end_in_tag(),
        }
        Ok(())
    }

    fn attribute_value_unquoted(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => self.state = State::BeforeAttributeName,
            Some('&') => self.start_character_reference(),
            Some('>') => self.emit_tag(),
            Some('\0') => {
                self.error(ErrorCode::UnexpectedNullCharacter);
                self.push_to_value(char::REPLACEMENT_CHARACTER);
            }
            Some(c) => {
                if matches!(c, '"' | '\'' | '<' | '=' | '`') {
                    self.error(ErrorCode::UnexpectedCharacterInUnquotedAttributeValue);
                }
                self.push_to_value(c);
            }
            None => self.end_in_tag(),
        }
        Ok(())
    }

    fn after_attribute_value(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => self.state = State::BeforeAttributeName,
            Some('/') => self.state = State::SelfClosingStartTag,
            Some('>') => self.emit_tag(),
            None => self.end_in_tag(),
            c => {
                self.error(ErrorCode::MissingWhitespaceBetweenAttributes);
                self.reconsume(c, State::BeforeAttributeName);
            }
        }
        Ok(())
    }

    fn self_closing_start_tag(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('>') => {
                self.tag.self_closing = true;
                self.emit_tag();
            }
            None => self.end_in_tag(),
            c => {
                self.error(ErrorCode::UnexpectedSolidusInTag);
                self.reconsume(c, State::BeforeAttributeName);
            }
        }
        Ok(())
    }

    // Comments.

    fn markup_declaration_open(&mut self) -> Result<(), Wait> {
        if self.input.consume_word("--", false)? {
            self.comment.clear();
            self.state = State::CommentStart;
        } else if self.input.consume_word("doctype", true)? {
            self.state = State::Doctype;
        } else if self.input.rest().starts_with("[CDATA[") && !self.text.is_empty() {
            // What this means depends on where the text before it leads the tree
            // builder, so that goes first.
            return Err(Wait);
        } else if self.input.consume_word("[CDATA[", false)? {
            if self.cdata_allowed {
                self.state = State::CdataSection;
            } else {
                self.error(ErrorCode::CdataInHtmlContent);
                "[CDATA[".clone_into(&mut self.comment);
                self.state = State::BogusComment;
            }
        } else {
            self.error_next(ErrorCode::IncorrectlyOpenedComment);
            self.comment.clear();
            self.state = State::BogusComment;
        }
        Ok(())
    }

    fn null_in_comment(&mut self) {
        self.error(ErrorCode::UnexpectedNullCharacter);
        self.comment.push(char::REPLACEMENT_CHARACTER);
    }

    /// A comment that the input ends in is complete.
    fn end_in_comment(&mut self) {
        self.error_next(ErrorCode::EofInComment);
        self.emit_comment();
    }

    fn bogus_comment(&mut self) -> Result<(), Wait> {
        self.comment
            .push_str(self.input.run(|b| matches!(b, b'>' | 0)));
        match self.input.consume()? {
            Some('\0') => self.null_in_comment(),
            _ => self.emit_comment(),
        }
        Ok(())
    }

    fn comment_start(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('-') => self.state = State::CommentStartDash,
            Some('>') => {
                self.error(ErrorCode::AbruptClosingOfEmptyComment);
                self.emit_comment();
            }
            c => self.reconsume(c, State::Comment),
        }
        Ok(())
    }

    fn comment_start_dash(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('-') => self.state = State::CommentEnd,
            Some('>') => {
                self.error(ErrorCode::AbruptClosingOfEmptyComment);
                self.emit_comment();
            }
            None => self.end_in_comment(),
            c => {
                self.comment.push('-');
                self.reconsume(c, State::Comment);
            }
        }
        Ok(())
    }

    fn comment(&mut self) -> Result<(), Wait> {
        self.comment
            .push_str(self.input.run(|b| matches!(b, b'<' | b'-' | 0)));
        match self.input.consume()? {
            Some('<') => {
                self.comment.push('<');
                self.state = State::CommentLessThan;
            }
            Some('-') => self.state = State::CommentEndDash,
            Some(_) => self.null_in_comment(),
            None => self.end_in_comment(),
        }
        Ok(())
    }

    fn comment_less_than(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('!') => {
                self.comment.push('!');
                self.state = State::CommentLessThanBang;
            }
            Some('<') => self.comment.push('<'),
            c => self.reconsume(c, State::Comment),
        }
        Ok(())
    }

    fn comment_less_than_bang(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('-') => self.state = State::CommentLessThanBangDash,
            c => self.reconsume(c, State::Comment),
        }
        Ok(())
    }

    fn comment_less_than_bang_dash(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('-') => self.state = State::CommentLessThanBangDashDash,
            c => self.reconsume(c, State::CommentEndDash),
        }
        Ok(())
    }

    fn comment_less_than_bang_dash_dash(&mut self) -> Result<(), Wait> {
        let c = self.input.consume()?;
        if !matches!(c, Some('>') | None) {
            self.error(ErrorCode::NestedComment);
        }
        self.reconsume(c, State::CommentEnd);
        Ok(())
    }

    fn comment_end_dash(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('-') => self.state = State::CommentEnd,
            None => self.end_in_comment(),
            c => {
                self.comment.push('-');
                self.reconsume(c, State::Comment);
            }
        }
        Ok(())
    }

    fn comment_end(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('>') => self.emit_comment(),
            Some('!') => self.state = State::CommentEndBang,
            Some('-') => self.comment.push('-'),
            None => self.end_in_comment(),
            c => {
                self.comment.push_str("--");
                self.reconsume(c, State::Comment);
            }
        }
        Ok(())
    }

    fn comment_end_bang(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('-') => {
                self.comment.push_str("--!");
                self.state = State::CommentEndDash;
            }
            Some('>') => {
                self.error(ErrorCode::IncorrectlyClosedComment);
                self.emit_comment();
            }
            None => self.end_in_comment(),
            c => {
                self.comment.push_str("--!");
                self.reconsume(c, State::Comment);
            }
        }
        Ok(())
    }

    // DOCTYPE.

    /// A DOCTYPE that the input ends in is complete, but malformed.
    fn end_in_doctype(&mut self) {
        self.error_next(ErrorCode::EofInDoctype);
        self.doctype.force_quirks = true;
        self.emit_doctype();
    }

    fn malformed_doctype(&mut self, code: ErrorCode, c: Option<char>) {
        self.error(code);
        self.doctype.force_quirks = true;
        self.reconsume(c, State::BogusDoctype);
    }

    fn start_identifier(&mut self, which: Identifier, quote: Quote) {
        *self.identifier(which) = Some(String::new());
        self.state = State::DoctypeIdentifier(which, quote);
    }

    fn identifier(&mut self, which: Identifier) -> &mut Option<String> {
        match which {
            Identifier::Public => &mut self.doctype.public_id,
            Identifier::System => &mut self.doctype.system_id,
        }
    }

    fn doctype(&mut self) -> Result<(), Wait> {
        let c = self.input.consume()?;
        self.doctype = Doctype::default();
        match c {
            Some(' ' | '\t' | '\n' | '\x0C') => self.state = State::BeforeDoctypeName,
            Some('>') => self.reconsume(c, State::BeforeDoctypeName),
            None => self.end_in_doctype(),
            c => {
                self.error(ErrorCode::MissingWhitespaceBeforeDoctypeName);
                self.reconsume(c, State::BeforeDoctypeName);
            }
        }
        Ok(())
    }

    fn before_doctype_name(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => {}
            Some('>') => {
                self.error(ErrorCode::MissingDoctypeName);
                self.doctype.force_quirks = true;
                self.emit_doctype();
            }
            None => self.end_in_doctype(),
            c => {
                self.doctype.name = Some(String::new());
                self.reconsume(c, State::DoctypeName);
            }
        }
        Ok(())
    }

    fn doctype_name(&mut self) -> Result<(), Wait> {
        let mut c = match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => {
                self.state = State::AfterDoctypeName;
                return Ok(());
            }
            Some('>') => {
                self.emit_doctype();
                return Ok(());
            }
            None => {
                self.end_in_doctype();
                return Ok(());
            }
            Some(c) => c.to_ascii_lowercase(),
        };
        if c == '\0' {
            self.error(ErrorCode::UnexpectedNullCharacter);
            c = char::REPLACEMENT_CHARACTER;
        }
        if let Some(name) = &mut self.doctype.name {
            name.push(c);
        }
        Ok(())
    }

    fn after_doctype_name(&mut self) -> Result<(), Wait> {
        if self.input.consume_word("public", true)? {
            self.state = State::AfterDoctypeKeyword(Identifier::Public);
            return Ok(());
        }
        if self.input.consume_word("system", true)? {
            self.state = State::AfterDoctypeKeyword(Identifier::System);
            return Ok(());
        }
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => {}
            Some('>') => self.emit_doctype(),
            None => self.end_in_doctype(),
            c => self.malformed_doctype(ErrorCode::InvalidCharacterSequenceAfterDoctypeName, c),
        }
        Ok(())
    }

    fn after_doctype_keyword(&mut self, which: Identifier) -> Result<(), Wait> {
        let c = self.input.consume()?;
        if matches!(c, Some('"' | '\'')) {
            self.error(which.pick(
                ErrorCode::MissingWhitespaceAfterDoctypePublicKeyword,
                ErrorCode::MissingWhitespaceAfterDoctypeSystemKeyword,
            ));
        }
        // From here the two states agree.
        self.reconsume(c, State::BeforeDoctypeIdentifier(which));
        Ok(())
    }

    fn before_doctype_identifier(&mut self, which: Identifier) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => {}
            Some('"') => self.start_identifier(which, Quote::Double),
            Some('\'') => self.start_identifier(which, Quote::Single),
            Some('>') => {
                self.error(which.missing());
                self.doctype.force_quirks = true;
                self.emit_doctype();
            }
            None => self.end_in_doctype(),
            c => self.malformed_doctype(which.missing_quote(), c),
        }
        Ok(())
    }

    fn doctype_identifier(&mut self, which: Identifier, quote: Quote) -> Result<(), Wait> {
        let mut c = match self.input.consume()? {
            Some(c) if c == quote.char() => {
                self.state = match which {
                    Identifier::Public => State::AfterDoctypePublicIdentifier,
                    Identifier::System => State::AfterDoctypeSystemIdentifier,
                };
                return Ok(());
            }
            Some('>') => {
                self.error(which.pick(
                    ErrorCode::AbruptDoctypePublicIdentifier,
                    ErrorCode::AbruptDoctypeSystemIdentifier,
                ));
                self.doctype.force_quirks = true;
                self.emit_doctype();
                return Ok(());
            }
            None => {
                self.end_in_doctype();
                return Ok(());
            }
            Some(c) => c,
        };
        if c == '\0' {
            self.error(ErrorCode::UnexpectedNullCharacter);
            c = char::REPLACEMENT_CHARACTER;
        }
        if let Some(identifier) = self.identifier(which) {
            identifier.push(c);
        }
        Ok(())
    }

    fn after_doctype_public_identifier(&mut self) -> Result<(), Wait> {
        let c = self.input.consume()?;
        if matches!(c, Some('"' | '\'')) {
            self.error(ErrorCode::MissingWhitespaceBetweenDoctypePublicAndSystemIdentifiers);
        }
        // From here the two states agree.
        self.reconsume(c, State::BetweenDoctypeIdentifiers);
        Ok(())
    }

    fn between_doctype_identifiers(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => {}
            Some('>') => self.emit_doctype(),
            Some('"') => self.start_identifier(Identifier::System, Quote::Double),
            Some('\'') => self.start_identifier(Identifier::System, Quote::Single),
            None => self.end_in_doctype(),
            c => self.malformed_doctype(Identifier::System.missing_quote(), c),
        }
        Ok(())
    }

    fn after_doctype_system_identifier(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => {}
            Some('>') => self.emit_doctype(),
            None => self.end_in_doctype(),
            c => {
                // Not malformed enough to matter, says the standard.
                self.error(ErrorCode::UnexpectedCharacterAfterDoctypeSystemIdentifier);
                self.reconsume(c, State::BogusDoctype);
            }
        }
        Ok(())
    }

    fn bogus_doctype(&mut self) -> Result<(), Wait> {
        self.input.run(|b| matches!(b, b'>' | 0));
        match self.input.consume()? {
            Some('\0') => self.error(ErrorCode::UnexpectedNullCharacter),
            _ => self.emit_doctype(),
        }
        Ok(())
    }

    // CDATA sections.

    fn cdata_section(&mut self) -> Result<(), Wait> {
        self.text.push_str(self.input.run(|b| b == b']'));
        match self.input.consume()? {
            Some(_) => self.state = State::CdataSectionBracket,
            None => {
                self.error_next(ErrorCode::EofInCdata);
                self.emit_end();
            }
        }
        Ok(())
    }

    fn cdata_section_bracket(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(']') => self.state = State::CdataSectionEnd,
            c => {
                self.text.push(']');
                self.reconsume(c, State::CdataSection);
            }
        }
        Ok(())
    }

    fn cdata_section_end(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(']') => self.text.push(']'),
            Some('>') => self.state = State::Data,
            c => {
                self.text.push_str("]]");
                self.reconsume(c, State::CdataSection);
            }
        }
        Ok(())
    }

    // Processing instructions.

    /// One that the input ends in is dropped.
    fn end_in_instruction(&mut self) {
        self.error_next(ErrorCode::EofInProcessingInstruction);
        self.emit_end();
    }

    /// One whose target is not allowed is a comment.
    fn instruction_to_comment(&mut self, code: ErrorCode, c: Option<char>) {
        self.error(code);
        "?".clone_into(&mut self.comment);
        self.comment.push_str(&self.buffer);
        self.reconsume(c, State::BogusComment);
    }

    fn processing_instruction_open(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            c @ Some('a'..='z' | 'A'..='Z' | '_') => {
                self.reconsume(c, State::ProcessingInstructionTarget);
            }
            None => self.end_in_instruction(),
            c => self.instruction_to_comment(
                ErrorCode::InvalidFirstCharacterOfProcessingInstructionTarget,
                c,
            ),
        }
        Ok(())
    }

    fn processing_instruction_target(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            c @ Some(' ' | '\t' | '\n' | '\x0C' | '?' | '>') => {
                let xml = ["xml", "xml-stylesheet"];
                if xml
                    .iter()
                    .any(|name| self.buffer.eq_ignore_ascii_case(name))
                {
                    self.instruction_to_comment(
                        ErrorCode::DisallowedProcessingInstructionTarget,
                        c,
                    );
                } else {
                    self.instruction_target.clone_from(&self.buffer);
                    self.instruction_data.clear();
                    self.reconsume(c, State::AfterProcessingInstructionTarget);
                }
            }
            Some(c) if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') => self.buffer.push(c),
            None => self.end_in_instruction(),
            c => self.instruction_to_comment(ErrorCode::InvalidProcessingInstructionTarget, c),
        }
        Ok(())
    }

    fn after_processing_instruction_target(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(' ' | '\t' | '\n' | '\x0C') => {}
            c => self.reconsume(c, State::ProcessingInstructionData),
        }
        Ok(())
    }

    fn processing_instruction_data(&mut self) -> Result<(), Wait> {
        self.instruction_data
            .push_str(self.input.run(|b| matches!(b, b'?' | b'>')));
        match self.input.consume()? {
            Some('?') => self.state = State::ProcessingInstructionQuestionable,
            Some(_) => self.emit_instruction(),
            None => self.end_in_instruction(),
        }
        Ok(())
    }

    fn processing_instruction_questionable(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some('>') => self.emit_instruction(),
            None => self.end_in_instruction(),
            c => {
                self.instruction_data.push('?');
                self.reconsume(c, State::ProcessingInstructionData);
            }
        }
        Ok(())
    }

    // Character references.

    /// After an `&`, in the state to return to.
    fn start_character_reference(&mut self) {
        self.return_state = self.state;
        self.state = State::CharacterReference;
    }

    fn is_in_attribute(&self) -> bool {
        matches!(
            self.return_state,
            State::AttributeValue(_) | State::AttributeValueUnquoted
        )
    }

    /// Adds to the attribute's value or the text, wherever the reference is.
    fn push_reference(&mut self, text: &str) {
        if !self.is_in_attribute() {
            self.text.push_str(text);
        } else if let Some(attribute) = &mut self.attribute {
            attribute.value.push_str(text);
        }
    }

    fn character_reference(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            c @ Some('a'..='z' | 'A'..='Z' | '0'..='9') => {
                self.reconsume(c, State::NamedCharacterReference);
            }
            Some('#') => {
                self.number = 0;
                self.state = State::NumericCharacterReference;
            }
            c => {
                self.push_reference("&");
                self.reconsume(c, self.return_state);
            }
        }
        Ok(())
    }

    fn named_character_reference(&mut self) -> Result<(), Wait> {
        let rest = self.input.rest();
        let Some((size, value)) = longest_name(rest, self.input.is_finished())? else {
            self.push_reference("&");
            self.state = State::AmbiguousAmpersand;
            return Ok(());
        };
        let (name, after) = rest.split_at_checked(size).unwrap_or_default();
        let complete = name.ends_with(';');
        // `?a=1&copy=2` in an attribute is an address, not a copyright sign. The
        // next character is known: without a semicolon, a longer name is possible
        // until it is read.
        let next = after.bytes().next();
        if self.is_in_attribute()
            && !complete
            && next.is_some_and(|b| b == b'=' || b.is_ascii_alphanumeric())
        {
            let name = name.to_owned();
            self.push_reference("&");
            self.push_reference(&name);
            self.input.skip(size);
        } else {
            self.input.skip(size);
            if !complete {
                self.error_next(ErrorCode::MissingSemicolonAfterCharacterReference);
            }
            self.push_reference(value);
        }
        self.state = self.return_state;
        Ok(())
    }

    fn ambiguous_ampersand(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(c) if c.is_ascii_alphanumeric() => {
                self.push_reference(c.encode_utf8(&mut [0; 4]));
            }
            c => {
                if c == Some(';') {
                    self.error(ErrorCode::UnknownNamedCharacterReference);
                }
                self.reconsume(c, self.return_state);
            }
        }
        Ok(())
    }

    fn numeric_character_reference(&mut self) -> Result<(), Wait> {
        match self.input.consume()? {
            Some(c @ ('x' | 'X')) => {
                self.buffer.clear();
                self.buffer.push(c);
                self.state = State::HexadecimalCharacterReferenceStart;
            }
            c @ Some('0'..='9') => self.reconsume(c, State::DecimalCharacterReference),
            c => {
                self.absence_of_digits(c);
                self.push_reference("&#");
            }
        }
        Ok(())
    }

    fn hexadecimal_character_reference_start(&mut self) -> Result<(), Wait> {
        let c = self.input.consume()?;
        if c.is_some_and(|c| c.is_ascii_hexdigit()) {
            self.reconsume(c, State::HexadecimalCharacterReference);
        } else {
            self.absence_of_digits(c);
            self.push_reference("&#");
            let x = mem::take(&mut self.buffer);
            self.push_reference(&x);
        }
        Ok(())
    }

    fn absence_of_digits(&mut self, c: Option<char>) {
        self.error_at(ErrorCode::AbsenceOfDigitsInNumericCharacterReference, c);
        self.reconsume(c, self.return_state);
    }

    /// An error at `c`, just read, or at the end.
    fn error_at(&mut self, code: ErrorCode, c: Option<char>) {
        match c {
            Some(_) => self.error(code),
            None => self.error_next(code),
        }
    }

    /// The decimal and hexadecimal character reference states.
    fn digits(&mut self, base: u32) -> Result<(), Wait> {
        let c = self.input.consume()?;
        if let Some(digit) = c.and_then(|c| c.to_digit(base)) {
            self.number = self.number.saturating_mul(base).saturating_add(digit);
            return Ok(());
        }
        if c != Some(';') {
            self.error_at(ErrorCode::MissingSemicolonAfterCharacterReference, c);
            self.input.put_back(c);
        }
        // The place of an error in the number is the character after it.
        let after = if matches!(c, Some(';') | None) {
            At::Next
        } else {
            At::Current
        };
        self.end_number(after);
        self.state = self.return_state;
        Ok(())
    }

    /// The numeric character reference end state.
    fn end_number(&mut self, after: At) {
        let number = self.number;
        let c = match char::from_u32(number) {
            Some('\0') => {
                self.reporter
                    .report(ErrorCode::NullCharacterReference, &self.input, after);
                char::REPLACEMENT_CHARACTER
            }
            Some(c) => {
                if is_noncharacter(c) {
                    self.reporter.report(
                        ErrorCode::NoncharacterCharacterReference,
                        &self.input,
                        after,
                    );
                } else if is_control(c) || c == '\r' {
                    self.reporter
                        .report(ErrorCode::ControlCharacterReference, &self.input, after);
                }
                replacement(number).unwrap_or(c)
            }
            None => {
                let code = if number > u32::from(char::MAX) {
                    ErrorCode::CharacterReferenceOutsideUnicodeRange
                } else {
                    ErrorCode::SurrogateCharacterReference
                };
                self.reporter.report(code, &self.input, after);
                char::REPLACEMENT_CHARACTER
            }
        };
        self.push_reference(c.encode_utf8(&mut [0; 4]));
    }
}
