//! From the text of a keymap to what its keys mean.

use std::collections::BTreeMap;

use super::read::{Reader, Token, unknown};
use super::{
    Group, Keymap, KeymapError, MAX_BYTES, MAX_CODE, MAX_GROUPS, MAX_INTERPRETS, MAX_LEVELS,
    MAX_NAMES, MAX_RULES, MAX_SYMBOLS, MAX_TYPES, Meanings, Outside, REAL, Rule, Symbol, Type, bit,
    bits,
};

type Result<T> = std::result::Result<T, KeymapError>;

const NAMES: [&str; 8] = [
    "Shift", "Lock", "Control", "Mod1", "Mod2", "Mod3", "Mod4", "Mod5",
];

struct Parser<'a> {
    reader: Reader<'a>,
    codes: BTreeMap<&'a [u8], u32>,
    modifiers: Vec<Modifier<'a>>,
    types: Vec<RawType<'a>>,
    interprets: Vec<Interpret>,
    keys: BTreeMap<u32, RawKey<'a>>,
    /// The real modifiers that each key is for.
    real: BTreeMap<u32, u32>,
    unknown: BTreeMap<&'a str, Symbol>,
    symbols: usize,
}

struct Modifier<'a> {
    name: &'a str,
    /// The bits that the keymap says it stands for, or that its keys give it.
    bits: Option<u32>,
}

struct RawType<'a> {
    name: &'a [u8],
    levels: usize,
    modifiers: u32,
    rules: Vec<Rule>,
}

/// What a key does if it has some symbol.
#[derive(Clone, Copy)]
struct Interpret {
    /// Nothing if it is for any.
    symbol: Option<Symbol>,
    test: Test,
    modifiers: u32,
    /// The modifier that the key is for, by its bit.
    gives: u32,
    is_first_only: bool,
    repeats: bool,
}

/// In the order in which they are tried.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Test {
    Exactly,
    AllOf,
    NoneOf,
    AnyOf,
    AnyOfOrNone,
}

#[derive(Default)]
struct RawKey<'a> {
    line: u32,
    groups: Vec<RawGroup<'a>>,
    /// The type of those that do not say.
    kind: Option<&'a [u8]>,
    repeats: Option<bool>,
    /// Its modifiers, if it says so itself.
    gives: Option<u32>,
    has_actions: bool,
    outside: Option<Outside>,
}

#[derive(Default)]
struct RawGroup<'a> {
    kind: Option<&'a [u8]>,
    levels: Vec<Vec<Symbol>>,
}

pub(super) fn keymap(text: &[u8]) -> Result<Keymap> {
    if text.len() > MAX_BYTES {
        return Err(KeymapError::TooLarge);
    }
    // The desktop sends the zero at the end too.
    let end = text.iter().rposition(|b| *b != 0);
    let text = end.and_then(|end| text.get(..=end)).unwrap_or_default();
    let mut parser = Parser {
        reader: Reader::new(text)?,
        codes: BTreeMap::new(),
        modifiers: NAMES
            .iter()
            .zip(0..)
            .map(|(name, index)| Modifier {
                name,
                bits: Some(bit(index)),
            })
            .collect(),
        types: Vec::new(),
        interprets: Vec::new(),
        keys: BTreeMap::new(),
        real: BTreeMap::new(),
        unknown: BTreeMap::new(),
        symbols: 0,
    };
    parser.sections()?;
    parser.finish()
}

fn is(word: &str, other: &str) -> bool {
    word.eq_ignore_ascii_case(other)
}

fn limit(count: usize, most: usize, what: &'static str) -> Result<()> {
    if count > most {
        Err(KeymapError::TooMany { what })
    } else {
        Ok(())
    }
}

impl<'a> Parser<'a> {
    fn sections(&mut self) -> Result<()> {
        self.open(&["xkb_keymap"])?;
        self.open(&["xkb_keycodes"])?;
        self.all(Self::keycode)?;
        self.open(&["xkb_types"])?;
        self.all(Self::kind)?;
        self.open(&["xkb_compatibility", "xkb_compat"])?;
        let mut usual = Interpret {
            symbol: None,
            test: Test::AnyOfOrNone,
            modifiers: REAL,
            gives: 0,
            is_first_only: false,
            repeats: false,
        };
        self.all(|parser| parser.compat(&mut usual))?;
        self.open(&["xkb_symbols"])?;
        self.all(Self::symbols)?;
        self.reader.sign(b'}')?;
        self.reader.end()?;
        match self.reader.next {
            Token::End => Ok(()),
            _ => self.reader.syntax(),
        }
    }

    /// The beginning of a section. They always come in the same order.
    fn open(&mut self, names: &[&str]) -> Result<()> {
        let word = self.reader.word()?;
        if !names.contains(&word) {
            return self.reader.unsupported();
        }
        if matches!(self.reader.next, Token::Text(_)) {
            self.reader.step()?;
        }
        self.reader.sign(b'{')
    }

    /// Everything up to the end of a section.
    fn all(&mut self, mut one: impl FnMut(&mut Self) -> Result<()>) -> Result<()> {
        while !self.reader.skip(b'}')? {
            one(self)?;
        }
        self.reader.end()
    }

    /// One of `<AE01> = 10;`, `alias <A> = <B>;`, `minimum = 8;` and `indicator 1 = "Caps";`.
    fn keycode(&mut self) -> Result<()> {
        if let Token::Key(name) = self.reader.next {
            self.reader.step()?;
            self.reader.is()?;
            let code = self.reader.number()?;
            self.reader.end()?;
            if code > MAX_CODE {
                return Err(KeymapError::TooMany { what: "keycodes" });
            }
            return self.name(name, code);
        }
        match self.reader.word()? {
            "minimum" | "maximum" => {
                self.reader.is()?;
                self.reader.number()?;
            }
            word @ ("indicator" | "virtual") => {
                if word == "virtual" && self.reader.word()? != "indicator" {
                    return self.reader.syntax();
                }
                self.reader.number()?;
                self.reader.is()?;
                self.reader.text()?;
            }
            "alias" => {
                let name = self.reader.key()?;
                self.reader.is()?;
                let code = self.code()?;
                self.name(name, code)?;
            }
            _ => return self.reader.unsupported(),
        }
        self.reader.end()
    }

    fn name(&mut self, name: &'a [u8], code: u32) -> Result<()> {
        if self.codes.insert(name, code).is_some() {
            return self.reader.unsupported();
        }
        limit(self.codes.len(), MAX_NAMES, "names of keys")
    }

    /// The name of a key, as its number.
    fn code(&mut self) -> Result<u32> {
        let name = self.reader.key()?;
        match self.codes.get(name) {
            Some(code) => Ok(*code),
            None => Err(self.reader.unknown(name)),
        }
    }

    /// `virtual_modifiers Alt,Hyper=0x4000;`, after its first word.
    fn declare(&mut self) -> Result<()> {
        loop {
            let name = self.reader.word()?;
            let value = if self.reader.skip(b'=')? {
                Some(self.set()?)
            } else {
                None
            };
            match self.modifiers.iter().position(|one| one.name == name) {
                None => {
                    self.modifiers.push(Modifier { name, bits: value });
                    limit(self.modifiers.len(), 32, "modifiers")?;
                }
                // Each section repeats what the first one says.
                Some(at) => {
                    let known = self.modifiers.get(at).and_then(|one| one.bits);
                    if at < NAMES.len() || known != value {
                        return self.reader.unsupported();
                    }
                }
            }
            if !self.reader.skip(b',')? {
                return self.reader.end();
            }
        }
    }

    /// A set of modifiers, as in `Shift+LevelThree`, by their numbers.
    fn set(&mut self) -> Result<u32> {
        let mut set = 0;
        loop {
            set |= match self.reader.next {
                Token::Number(number) => number,
                Token::Word(word) if is(word, "none") => 0,
                Token::Word(word) if is(word, "all") => REAL,
                Token::Word(word) => self.modifier(word)?,
                _ => return self.reader.syntax(),
            };
            self.reader.step()?;
            if !self.reader.skip(b'+')? {
                return Ok(set);
            }
        }
    }

    fn modifier(&self, name: &str) -> Result<u32> {
        let found = self.modifiers.iter().zip(0..);
        let mut found = found.filter(|(one, _)| one.name == name);
        match found.next() {
            Some((_, index)) => Ok(bit(index)),
            None => Err(self.reader.unknown(name.as_bytes())),
        }
    }

    /// `type "ALPHABETIC" { … };`
    fn kind(&mut self) -> Result<()> {
        match self.reader.word()? {
            "virtual_modifiers" => return self.declare(),
            "type" => {}
            _ => return self.reader.unsupported(),
        }
        let mut kind = RawType {
            name: self.reader.text()?,
            levels: 1,
            modifiers: 0,
            rules: Vec::new(),
        };
        self.reader.sign(b'{')?;
        while !self.reader.skip(b'}')? {
            self.rule(&mut kind)?;
        }
        self.reader.end()?;
        if self.types.iter().any(|known| known.name == kind.name) {
            return self.reader.unsupported();
        }
        self.types.push(kind);
        limit(self.types.len(), MAX_TYPES, "types")
    }

    fn rule(&mut self, kind: &mut RawType<'a>) -> Result<()> {
        let word = self.reader.word()?;
        if is(word, "modifiers") {
            self.reader.is()?;
            kind.modifiers = self.set()?;
            return self.reader.end();
        }
        if is(word, "level_name") {
            let level = self.reader.index("Level")?;
            limit(level.saturating_add(1), MAX_LEVELS, "levels")?;
            kind.levels = kind.levels.max(level.saturating_add(1));
            self.reader.is()?;
            self.reader.text()?;
            return self.reader.end();
        }
        let is_map = is(word, "map");
        if !is_map && !is(word, "preserve") {
            return self.reader.unsupported();
        }
        self.reader.sign(b'[')?;
        let modifiers = self.set()?;
        self.reader.sign(b']')?;
        self.reader.is()?;
        let is_known = kind.rules.iter().any(|rule| rule.modifiers == modifiers);
        if is_map {
            let level = self.reader.place("Level")?;
            limit(level.saturating_add(1), MAX_LEVELS, "levels")?;
            kind.levels = kind.levels.max(level.saturating_add(1));
            if is_known {
                return self.reader.unsupported();
            }
            kind.rules.push(Rule {
                modifiers,
                level,
                kept: 0,
            });
        } else {
            let kept = self.set()?;
            // It can come alone, for the first level.
            match kind
                .rules
                .iter_mut()
                .find(|rule| rule.modifiers == modifiers)
            {
                Some(rule) => rule.kept = kept,
                None => kind.rules.push(Rule {
                    modifiers,
                    level: 0,
                    kept,
                }),
            }
        }
        limit(kind.rules.len(), MAX_RULES, "rules in a type")?;
        self.reader.end()
    }

    /// `interpret Alt_L+AnyOf(all) { … };`, what holds for all of them, and the lights.
    fn compat(&mut self, usual: &mut Interpret) -> Result<()> {
        match self.reader.word()? {
            "virtual_modifiers" => return self.declare(),
            "indicator" => {
                self.reader.text()?;
                self.reader.pass(b'{', b'}')?;
                return self.reader.end();
            }
            "interpret" => {}
            _ => return self.reader.unsupported(),
        }
        if self.reader.skip(b'.')? {
            return self.interpret(usual);
        }
        let mut one = *usual;
        one.symbol = match self.reader.next {
            Token::Word(word) if is(word, "any") => {
                self.reader.step()?;
                None
            }
            _ => Some(self.symbol()?),
        };
        if self.reader.skip(b'+')? {
            let test = self.reader.word()?;
            one.test = match test {
                _ if is(test, "Exactly") => Test::Exactly,
                _ if is(test, "AllOf") => Test::AllOf,
                _ if is(test, "NoneOf") => Test::NoneOf,
                _ if is(test, "AnyOf") => Test::AnyOf,
                _ if is(test, "AnyOfOrNone") => Test::AnyOfOrNone,
                _ => return self.reader.unsupported(),
            };
            self.reader.sign(b'(')?;
            one.modifiers = self.set()? & REAL;
            self.reader.sign(b')')?;
        }
        self.reader.sign(b'{')?;
        while !self.reader.skip(b'}')? {
            self.interpret(&mut one)?;
        }
        self.interprets.push(one);
        limit(self.interprets.len(), MAX_INTERPRETS, "interprets")?;
        self.reader.end()
    }

    fn interpret(&mut self, one: &mut Interpret) -> Result<()> {
        let word = self.reader.word()?;
        self.reader.is()?;
        if is(word, "action") {
            // The desktop does what it says.
            self.action()?;
        } else {
            let value = self.reader.word()?;
            if is(word, "virtualModifier") {
                one.gives = self.modifier(value)?;
            } else if is(word, "repeat") {
                one.repeats = self.is_yes(value)?;
            } else if is(word, "useModMapMods") {
                one.is_first_only = match value {
                    _ if is(value, "level1") || is(value, "levelone") => true,
                    _ if is(value, "anylevel") || is(value, "any") => false,
                    _ => return self.reader.unsupported(),
                };
            } else {
                return self.reader.unsupported();
            }
        }
        self.reader.end()
    }

    fn is_yes(&self, word: &str) -> Result<bool> {
        let is_one = |words: [&str; 3]| words.iter().any(|one| is(word, one));
        if is_one(["true", "yes", "on"]) {
            Ok(true)
        } else if is_one(["false", "no", "off"]) {
            Ok(false)
        } else {
            self.reader.unsupported()
        }
    }

    /// `SetMods(modifiers=Shift)`, or several in curly brackets.
    fn action(&mut self) -> Result<()> {
        if self.reader.next == Token::Sign(b'{') {
            return self.reader.pass(b'{', b'}');
        }
        self.reader.word()?;
        self.reader.pass(b'(', b')')
    }

    fn symbol(&mut self) -> Result<Symbol> {
        match self.reader.step()? {
            Token::Word(name) => {
                let count = self.unknown.len();
                Ok(Symbol::named(name).unwrap_or_else(|| {
                    let new = || Symbol::unknown(count);
                    *self.unknown.entry(name).or_insert_with(new)
                }))
            }
            // These are the keys with the digits.
            Token::Number(number @ 0..=9) => Ok(Symbol(number | 0x30)),
            Token::Number(number) if number <= 0x1fff_ffff => Ok(Symbol(number)),
            _ => self.reader.syntax(),
        }
    }

    /// `key <AE01> { … };`, `modifier_map Shift { … };` and `name[Group1]="…";`
    fn symbols(&mut self) -> Result<()> {
        match self.reader.word()? {
            "virtual_modifiers" => return self.declare(),
            "name" => {
                let group = self.reader.index("Group")?;
                limit(group.saturating_add(1), MAX_GROUPS, "layouts")?;
                self.reader.is()?;
                self.reader.text()?;
                return self.reader.end();
            }
            "modifier_map" => return self.modifier_map(),
            "key" => {}
            _ => return self.reader.unsupported(),
        }
        let code = self.code()?;
        self.reader.sign(b'{')?;
        let mut key = RawKey {
            line: self.reader.line,
            ..RawKey::default()
        };
        while !self.reader.skip(b'}')? {
            self.part(&mut key)?;
            if !self.reader.skip(b',')? {
                self.reader.sign(b'}')?;
                break;
            }
        }
        if self.keys.insert(code, key).is_some() {
            return self.reader.unsupported();
        }
        self.reader.end()
    }

    fn modifier_map(&mut self) -> Result<()> {
        let name = self.reader.word()?;
        let set = if is(name, "none") {
            0
        } else {
            self.modifier(name)? & REAL
        };
        self.reader.sign(b'{')?;
        while !self.reader.skip(b'}')? {
            if !matches!(self.reader.next, Token::Key(_)) {
                return self.reader.unsupported();
            }
            let code = self.code()?;
            *self.real.entry(code).or_default() |= set;
            if !self.reader.skip(b',')? {
                self.reader.sign(b'}')?;
                break;
            }
        }
        self.reader.end()
    }

    /// Something that a key says of itself.
    fn part(&mut self, key: &mut RawKey<'a>) -> Result<()> {
        if self.reader.next == Token::Sign(b'[') {
            return self.levels(group(key, 0)?);
        }
        let word = self.reader.word()?;
        if is(word, "groupsWrap") {
            key.outside = Some(Outside::Wrap);
            return Ok(());
        }
        if is(word, "groupsClamp") {
            key.outside = Some(Outside::Clamp);
            return Ok(());
        }
        let index = if self.reader.next == Token::Sign(b'[') {
            Some(self.reader.index("Group")?)
        } else {
            None
        };
        self.reader.is()?;
        match (word, index) {
            _ if is(word, "symbols") => self.levels(group(key, index.unwrap_or(0))?)?,
            _ if is(word, "actions") => {
                group(key, index.unwrap_or(0))?;
                key.has_actions = true;
                self.reader.pass(b'[', b']')?;
            }
            (_, Some(index)) if is(word, "type") => {
                group(key, index)?.kind = Some(self.reader.text()?);
            }
            (_, None) if is(word, "type") => key.kind = Some(self.reader.text()?),
            (_, None) if is(word, "repeat") => {
                let value = self.reader.word()?;
                key.repeats = Some(self.is_yes(value)?);
            }
            (_, None) if is(word, "virtualMods") || is(word, "vmods") => {
                key.gives = Some(self.set()?);
            }
            (_, None) if is(word, "groupsRedirect") => {
                key.outside = Some(Outside::To(self.reader.place("Group")?));
            }
            _ => return self.reader.unsupported(),
        }
        Ok(())
    }

    /// `[ a, A, { b, c }, NoSymbol ]`
    fn levels(&mut self, group: &mut RawGroup<'a>) -> Result<()> {
        if !group.levels.is_empty() {
            return self.reader.unsupported();
        }
        self.reader.sign(b'[')?;
        while !self.reader.skip(b']')? {
            let mut level = Vec::new();
            if self.reader.skip(b'{')? {
                while !self.reader.skip(b'}')? {
                    level.push(self.counted()?);
                    if !self.reader.skip(b',')? {
                        self.reader.sign(b'}')?;
                        break;
                    }
                }
            } else {
                level.push(self.counted()?);
            }
            level.retain(|symbol| symbol.0 != 0);
            group.levels.push(level);
            limit(group.levels.len(), MAX_LEVELS, "levels")?;
            if !self.reader.skip(b',')? {
                return self.reader.sign(b']');
            }
        }
        Ok(())
    }

    fn counted(&mut self) -> Result<Symbol> {
        self.symbols = self.symbols.saturating_add(1);
        limit(self.symbols, MAX_SYMBOLS, "symbols")?;
        self.symbol()
    }

    /// Puts together what the sections say.
    fn finish(mut self) -> Result<Keymap> {
        // Those for one symbol come before those for any.
        let order = |one: &Interpret| (one.symbol.is_none(), one.test);
        self.interprets.sort_by_key(order);
        let mut keys = BTreeMap::new();
        let mut found = vec![0; self.modifiers.len()];
        for (code, raw) in std::mem::take(&mut self.keys) {
            let real = self.real.get(&code).copied().unwrap_or(0);
            let (gives, repeats) = self.behaviour(&raw, real);
            for (bits, index) in found.iter_mut().zip(0..) {
                if gives & bit(index) != 0 {
                    *bits |= real;
                }
            }
            let mut groups = Vec::new();
            for group in raw.groups {
                groups.push(self.group(group, raw.kind, raw.line)?);
            }
            let key = Meanings {
                groups,
                outside: raw.outside.unwrap_or(Outside::Wrap),
                repeats,
            };
            keys.insert(code, key);
        }
        for (one, bits) in self.modifiers.iter().zip(&mut found) {
            *bits |= one.bits.unwrap_or(0);
        }
        let types = self.types.iter().map(|kind| {
            // A rule for modifiers that no key gives is never used.
            let used = |rule: &&Rule| rule.modifiers == 0 || bits(&found, rule.modifiers) != 0;
            Type {
                modifiers: bits(&found, kind.modifiers),
                rules: kind
                    .rules
                    .iter()
                    .filter(used)
                    .map(|rule| Rule {
                        modifiers: bits(&found, rule.modifiers),
                        level: rule.level,
                        kept: bits(&found, rule.kept),
                    })
                    .collect(),
            }
        });
        Ok(Keymap {
            types: types.collect(),
            groups: keys.values().map(|key| key.groups.len()).max().unwrap_or(0),
            keys,
            modifiers: found,
        })
    }

    /// The modifiers that a key gives, and whether it repeats.
    fn behaviour(&self, key: &RawKey<'_>, real: u32) -> (u32, bool) {
        let mut gives = 0;
        let mut repeats = false;
        if !key.has_actions {
            for (group, in_group) in key.groups.iter().zip(0_usize..) {
                for (level, in_level) in group.levels.iter().zip(0_usize..) {
                    let is_first = in_group == 0 && in_level == 0;
                    for symbol in level {
                        let one = self.interpret_of(*symbol, in_level == 0, real);
                        // A key that nothing is said of just types.
                        repeats |= is_first && one.is_none_or(|one| one.repeats);
                        if let Some(one) = one
                            && (is_first || !one.is_first_only)
                        {
                            gives |= one.gives;
                        }
                    }
                }
            }
        }
        (key.gives.unwrap_or(gives), key.repeats.unwrap_or(repeats))
    }

    fn interpret_of(&self, symbol: Symbol, is_first: bool, real: u32) -> Option<&Interpret> {
        self.interprets.iter().find(|one| {
            let real = if one.is_first_only && !is_first {
                0
            } else {
                real
            };
            let common = one.modifiers & real;
            one.symbol.is_none_or(|own| own == symbol)
                && match one.test {
                    Test::Exactly => one.modifiers == real,
                    Test::AllOf => common == one.modifiers,
                    Test::NoneOf => common == 0,
                    Test::AnyOf => common != 0,
                    Test::AnyOfOrNone => real == 0 || common != 0,
                }
        })
    }

    fn group(&self, group: RawGroup<'a>, usual: Option<&'a [u8]>, line: u32) -> Result<Group> {
        let name = match group.kind.or(usual) {
            Some(name) => name,
            None => match usual_type(&group.levels) {
                Some(name) => name.as_bytes(),
                None => return Err(KeymapError::Unsupported { line }),
            },
        };
        let mut found = self.types.iter().zip(0..);
        let Some((kind, index)) = found.find(|(kind, _)| kind.name == name) else {
            return Err(unknown(line, name));
        };
        limit(group.levels.len(), kind.levels, "levels for a type")?;
        Ok(Group {
            kind: index,
            levels: group.levels,
        })
    }
}

fn group<'k, 'a>(key: &'k mut RawKey<'a>, index: usize) -> Result<&'k mut RawGroup<'a>> {
    let too_many = KeymapError::TooMany { what: "layouts" };
    if index >= MAX_GROUPS {
        return Err(too_many);
    }
    if key.groups.len() <= index {
        key.groups
            .resize_with(index.saturating_add(1), RawGroup::default);
    }
    key.groups.get_mut(index).ok_or(too_many)
}

/// The type of a key that does not say, by its symbols.
fn usual_type(levels: &[Vec<Symbol>]) -> Option<&'static str> {
    let symbol = |level: usize| match levels.get(level).map(Vec::as_slice) {
        Some([symbol]) => *symbol,
        _ => Symbol(0),
    };
    let is_letter = |level: usize, next| symbol(level).is_lower() && symbol(next).is_upper();
    let is_keypad = symbol(0).is_keypad() || symbol(1).is_keypad();
    Some(match levels.len() {
        0 | 1 => "ONE_LEVEL",
        2 if is_letter(0, 1) => "ALPHABETIC",
        2 if is_keypad => "KEYPAD",
        2 => "TWO_LEVEL",
        3 | 4 if is_letter(0, 1) && is_letter(2, 3) => "FOUR_LEVEL_ALPHABETIC",
        3 | 4 if is_letter(0, 1) => "FOUR_LEVEL_SEMIALPHABETIC",
        3 | 4 if is_keypad => "FOUR_LEVEL_KEYPAD",
        3 | 4 => "FOUR_LEVEL",
        _ => return None,
    })
}
