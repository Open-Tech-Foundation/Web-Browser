//! What keys type. `scripts/check-keymaps.py` compares real layouts with libxkbcommon.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, reason = "a test may panic")]

use std::fmt::Write;
use std::time::{Duration, Instant};

use otf_browser_os::keyboard::{
    Key, KeyChange, KeyError, Keyboard, Keymap, KeymapError, MAX_BYTES, State, Symbol, Typed,
    UnknownSymbol,
};

const SMALL: &str = include_str!("small.xkb");
const ONE: u32 = 2;
const E: u32 = 18;
const S: u32 = 31;
const SEVEN: u32 = 71;
const SHIFT: u32 = 1;
const LOCK: u32 = 2;
const CONTROL: u32 = 4;
const NUM: u32 = 1 << 4;
const LEVEL_THREE: u32 = 1 << 7;

fn text(code: u32, depressed: u32, group: u32) -> String {
    let keymap = Keymap::parse(SMALL.as_bytes()).unwrap();
    let state = State {
        depressed,
        group,
        ..State::default()
    };
    keymap.typed(code, state).unwrap().text
}

#[test]
fn modifiers_choose_the_letter() {
    assert_eq!(text(ONE, 0, 0), "1");
    assert_eq!(text(ONE, SHIFT, 0), "!");
    // Caps Lock is not Shift.
    assert_eq!(text(ONE, LOCK, 0), "1");
    assert_eq!(text(E, 0, 0), "e");
    assert_eq!(text(E, LOCK, 0), "E");
    assert_eq!(text(E, LEVEL_THREE, 0), "€");
    assert_eq!(text(E, LEVEL_THREE | SHIFT, 0), "₽");
    // This type keeps Caps Lock on its third level, where it makes a capital.
    assert_eq!(text(S, LEVEL_THREE, 0), "ſ");
    assert_eq!(text(S, LEVEL_THREE | LOCK, 0), "S");
    assert_eq!(text(S, LEVEL_THREE | SHIFT, 0), "");
}

#[test]
fn all_three_kinds_of_modifiers_count() {
    let keymap = Keymap::parse(SMALL.as_bytes()).unwrap();
    let state = State {
        depressed: SHIFT,
        latched: LEVEL_THREE,
        locked: 0,
        group: 0,
    };
    assert_eq!(keymap.typed(E, state).unwrap().text, "₽");
    let state = State {
        locked: SHIFT,
        ..State::default()
    };
    assert_eq!(keymap.typed(E, state).unwrap().text, "E");
}

#[test]
fn layouts_switch() {
    assert_eq!(text(E, 0, 1), "у");
    assert_eq!(text(E, SHIFT, 1), "У");
    // A key with one layout is the same in both, and layouts go round.
    assert_eq!(text(ONE, 0, 1), "1");
    assert_eq!(text(E, 0, 2), "e");
}

#[test]
fn control_is_the_same_in_every_layout() {
    assert_eq!(text(E, CONTROL, 0), "\u{5}");
    assert_eq!(text(E, CONTROL, 1), "\u{5}");
    let keymap = Keymap::parse(SMALL.as_bytes()).unwrap();
    let state = State {
        depressed: CONTROL,
        group: 1,
        ..State::default()
    };
    let wanted = Symbol::named("Cyrillic_u").unwrap();
    assert_eq!(keymap.typed(E, state).unwrap().symbols, [wanted]);
}

#[test]
fn a_modifier_without_a_key_does_nothing() {
    // No key is for Num Lock in this keymap, so its level is never chosen.
    assert_eq!(text(SEVEN, NUM, 0), "");
    assert_eq!(text(SEVEN, SHIFT, 0), "7");
}

#[test]
fn a_key_can_type_several_letters() {
    assert_eq!(text(100, 0, 0), "ஸ்");
}

#[test]
fn a_symbol_that_we_do_not_know_harms_only_its_key() {
    let keymap = Keymap::parse(SMALL.as_bytes()).unwrap();
    assert_eq!(keymap.typed(112, State::default()), Err(UnknownSymbol));
    assert_eq!(keymap.typed(5, State::default()), Ok(Typed::default()));
    assert_eq!(
        keymap.typed(u32::MAX, State::default()),
        Ok(Typed::default())
    );
}

#[test]
fn letters_repeat_and_modifiers_do_not() {
    let keymap = Keymap::parse(SMALL.as_bytes()).unwrap();
    assert!(keymap.repeats(E) && keymap.repeats(ONE));
    assert!(!keymap.repeats(42) && !keymap.repeats(58) && !keymap.repeats(112));
}

/// The line of the keymap that has this first.
fn line(text: &str) -> u32 {
    let lines = SMALL.split(text).next().unwrap_or_default().lines();
    u32::try_from(lines.count()).unwrap_or(0)
}

/// What is wrong with the keymap after a change.
fn error(from: &str, to: &str) -> KeymapError {
    assert!(SMALL.contains(from), "{from}");
    Keymap::parse(SMALL.replacen(from, to, 1).as_bytes()).unwrap_err()
}

#[test]
fn what_we_do_not_support_is_an_error() {
    let changes = [
        ("xkb_types \"complete\" {", "include \"complete\" {"),
        ("minimum = 8;", "include \"evdev\""),
        ("\tkey <AE01> {", "\toverride key <AE01> {"),
        ("interpret.repeat", "interpret.locking"),
        ("AnyOf(all)", "SomeOf(all)"),
        ("repeat= No,", "radioGroup= 1,"),
        ("{ <LFSH> }", "{ Shift_L }"),
        ("alias <ALGR>", "alias <CAPS>"),
        ("[ 1, exclam ]", "[ 1, 2, 3, 4, 5 ]"),
    ];
    for (from, to) in changes {
        let KeymapError::Unsupported { line: at } = error(from, to) else {
            panic!("{to}");
        };
        // The reader is one word ahead, which can be in the next line.
        assert!((line(from)..=line(from) + 1).contains(&at), "{to}: {at}");
    }
    let after = SMALL.replace("\n};\n};\n", "\n};\nxkb_geometry { };\n};\n");
    assert!(Keymap::parse(after.as_bytes()).is_err());
}

#[test]
fn what_is_not_a_keymap_is_an_error() {
    for text in [
        "",
        "\0",
        "xkb_keymap",
        "xkb_keymap {",
        "{",
        "<",
        "\"",
        "é",
        "xkb_keymap { };",
    ] {
        assert!(Keymap::parse(text.as_bytes()).is_err(), "{text:?}");
    }
    // It ends where it should not.
    let whole = SMALL.trim_end().len();
    for end in 0..whole {
        assert!(Keymap::parse(&SMALL.as_bytes()[..end]).is_err(), "{end}");
    }
    let unknown = |from, name: &str| KeymapError::Unknown {
        line: line(from),
        name: name.into(),
    };
    assert_eq!(
        error("key <AE01>", "key <AE99>"),
        unknown("key <AE01>", "AE99")
    );
    assert_eq!(
        error("map[LevelThree]", "map[LevelFour]"),
        unknown("map[LevelThree]", "LevelFour")
    );
    assert_eq!(
        error("type[Group1]= \"ONE", "type[Group1]= \"NO"),
        unknown("type[Group1]", "NO_LEVEL")
    );
    assert_eq!(
        error("<AE01> = 10", "<AE01> = 99999999999"),
        KeymapError::Syntax {
            line: line("<AE01>")
        }
    );
}

#[test]
fn limits_end_a_keymap_that_is_too_large() {
    let too_many = |what| KeymapError::TooMany { what };
    let long = vec![b' '; MAX_BYTES + 1];
    assert_eq!(Keymap::parse(&long).unwrap_err(), KeymapError::TooLarge);
    assert_eq!(error("<AE01> = 10", "<AE01> = 4096"), too_many("keycodes"));
    let many = |line: &dyn Fn(usize) -> String, count| {
        (0..count).fold(String::new(), |mut all, at| {
            writeln!(all, "{}", line(at)).unwrap();
            all
        })
    };
    let names = many(&|at| format!("<N{at}> = 9;"), 9000);
    assert_eq!(error("minimum = 8;", &names), too_many("names of keys"));
    let types = many(&|at| format!("type \"{at}\" {{ modifiers= none; }};"), 600);
    let start = "type \"ONE_LEVEL\"";
    assert_eq!(error(start, &format!("{types}{start}")), too_many("types"));
    let rules = many(&|at| format!("map[{at}]= 2;"), 300);
    assert_eq!(error("map[Shift]= 2;", &rules), too_many("rules in a type"));
    assert_eq!(
        error("map[Shift]= 2;", "map[Shift]= 65;"),
        too_many("levels")
    );
    let start = "interpret Num_Lock+AnyOf(all) {";
    let interprets = many(&|_| "interpret a+AnyOf(all) { };".into(), 1100);
    assert_eq!(
        error(start, &format!("{interprets}{start}")),
        too_many("interprets")
    );
    let keys = format!("[ {{ {} a }} ]", "a, ".repeat(17_000));
    assert_eq!(error("[ 1, exclam ]", &keys), too_many("symbols"));
    assert_eq!(error("symbols[1]", "symbols[33]"), too_many("layouts"));
    let names = format!("A{}", ",A".repeat(5));
    assert!(Keymap::parse(SMALL.replace("Hyper=0x4000", &names).as_bytes()).is_ok());
    let names = many(&|at| format!("M{at},"), 40);
    assert_eq!(error("NumLock,", &names), too_many("modifiers"));
}

#[test]
fn keys_repeat_while_they_are_down() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let typed = |key: Option<Key>| {
        let key = key.unwrap();
        (key.change, key.typed.unwrap().text)
    };
    let mut keyboard = Keyboard::default();
    assert_eq!(keyboard.press(E, start).typed, Err(KeyError::NoKeymap));
    keyboard.set_keymap(Ok(SMALL.as_bytes()));
    // Until the desktop says how fast, nothing repeats.
    keyboard.press(E, start);
    assert_eq!(keyboard.next(), None);
    keyboard.set_pace(20, 400);
    assert_eq!(
        typed(Some(keyboard.press(E, start))),
        (KeyChange::Down, "e".into())
    );
    assert_eq!(keyboard.next(), Some(at(400)));
    assert_eq!(keyboard.repeat(at(399)), None);
    assert_eq!(
        typed(keyboard.repeat(at(400))),
        (KeyChange::Repeated, "e".into())
    );
    assert_eq!(keyboard.next(), Some(at(450)));
    // Shift does not end it, but it changes the letter.
    keyboard.press(42, at(410));
    keyboard.set_state(State {
        depressed: SHIFT,
        ..State::default()
    });
    assert_eq!(
        typed(keyboard.repeat(at(450))),
        (KeyChange::Repeated, "E".into())
    );
    // After a pause it goes on, and does not catch up.
    assert!(keyboard.repeat(at(5000)).is_some());
    assert_eq!(keyboard.next(), Some(at(5000)));
    assert!(keyboard.repeat(at(5000)).is_some());
    assert_eq!(keyboard.repeat(at(5049)), None);
    // Another key takes over, and the first one no longer matters.
    keyboard.press(ONE, at(5050));
    keyboard.release(E);
    assert_eq!(keyboard.next(), Some(at(5450)));
    keyboard.release(ONE);
    assert_eq!(keyboard.next(), None);
    // Neither do keys of a window that has lost the keyboard.
    keyboard.press(E, at(6000));
    keyboard.leave();
    assert_eq!(keyboard.repeat(at(9000)), None);
    for rate in [0, -1] {
        keyboard.set_pace(rate, 400);
        keyboard.press(E, at(6000));
        assert_eq!(keyboard.next(), None);
    }
}

#[test]
fn a_keymap_that_cannot_be_read_is_told_with_each_key() {
    let mut keyboard = Keyboard::default();
    keyboard.set_keymap(Ok(b"xkb_keymap {"));
    let error = KeyError::Keymap(KeymapError::Syntax { line: 1 });
    assert_eq!(keyboard.press(E, Instant::now()).typed, Err(error));
}
