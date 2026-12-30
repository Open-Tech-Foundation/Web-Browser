//! A keymap with some words changed or some text put in, or any text at all: reading it never panics or
//! hangs, and neither does asking what its keys mean.
//!
//! An input counts as one that reaches this if it is a keymap.
#![no_main]

use libfuzzer_sys::fuzz_target;
use otf_browser_os::keyboard::{Keymap, State};

const SMALL: &str = include_str!("../../crates/otf-browser-os/tests/small.xkb");
/// Words that can stand in each other's place.
const KINDS: [&[&str]; 4] = [
    &[
        "Shift",
        "Lock",
        "Control",
        "Mod1",
        "Mod2",
        "Mod5",
        "LevelThree",
        "NumLock",
        "Hyper",
    ],
    &[
        "0",
        "1",
        "2",
        "3",
        "4",
        "7",
        "33",
        "64",
        "0x4000",
        "0xffffffff",
    ],
    &[
        "a",
        "A",
        "s",
        "S",
        "e",
        "E",
        "NoSymbol",
        "ssharp",
        "U1F600",
        "U017F",
        "idotless",
        "exclam",
        "EuroSign",
        "Cyrillic_u",
        "Cyrillic_U",
        "KP_7",
        "KP_Home",
        "Escape",
        "Shift_L",
        "Control_L",
        "Caps_Lock",
        "Num_Lock",
        "ISO_Level3_Shift",
        "NotASymbol",
    ],
    &["Exactly", "NoneOf", "AllOf", "AnyOf", "AnyOfOrNone"],
];
const MOST_CHANGES: usize = 2;

/// The small keymap with a change for every three bytes: a line, a word in it, and what to do.
fn changed(changes: &[u8]) -> String {
    let marks = [' ', '\t', '+', '(', ')', '[', ']', '{', '}', '=', ',', ';'];
    let mut lines: Vec<Vec<&str>> = SMALL
        .lines()
        .map(|line| line.split_inclusive(marks).collect())
        .collect();
    for change in changes.chunks_exact(3).take(MOST_CHANGES) {
        let count = lines.len();
        let line = &mut lines[usize::from(change[0]) % count];
        if line.is_empty() {
            continue;
        }
        let at = usize::from(change[1]) % line.len();
        let what = usize::from(change[2]);
        match what {
            // Not numbers that the fuzzer likes, as these mostly end the keymap.
            97 => line.clear(),
            98 => line.extend_from_within(..),
            99 => drop(line.remove(at)),
            _ => {
                // The next word that has others of its kind, or any word.
                let found = (at..line.len()).chain(0..at).find_map(|at| {
                    let word = line[at].trim_end_matches(marks);
                    let kind = KINDS.iter().find(|kind| kind.contains(&word))?;
                    Some((at, *kind))
                });
                let (at, kind) = match found {
                    Some(found) if !(240..250).contains(&what) => found,
                    _ => (at, KINDS[what % KINDS.len()]),
                };
                let word = line[at];
                line[at] = kind[what % kind.len()];
                line.insert(at + 1, &word[word.trim_end_matches(marks).len()..]);
            }
        }
    }
    lines.iter().map(|line| line.concat() + "\n").collect()
}

fuzz_target!(|data: &[u8]| {
    let keymap = match data.split_first() {
        Some((255, [])) => Keymap::parse(SMALL.as_bytes()),
        Some((255, [line, text @ ..])) => {
            let before: usize = SMALL
                .split_inclusive('\n')
                .take((*line).into())
                .map(str::len)
                .sum();
            let (start, end) = SMALL.as_bytes().split_at(before);
            Keymap::parse(&[start, text, end].concat())
        }
        Some((254, text)) => Keymap::parse(text),
        Some((_, changes)) => Keymap::parse(changed(changes).as_bytes()),
        None => Keymap::parse(data),
    };
    otf_browser_fuzz::record(keymap.is_ok());
    let Ok(keymap) = keymap else {
        return;
    };
    let mut count = 0_usize;
    for code in keymap.codes().take(64) {
        for group in [0, 1, 2, u32::MAX] {
            for bit in 0..8 {
                let state = State {
                    depressed: 1 << bit,
                    latched: u32::from(data[data.len() / 2]),
                    locked: 0,
                    group,
                };
                count += keymap
                    .typed(code, state)
                    .map_or(0, |typed| typed.text.len());
            }
        }
    }
    std::hint::black_box(count);
});
