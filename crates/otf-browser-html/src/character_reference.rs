use crate::entities::ENTITIES;
use crate::input::Wait;

/// The longest name of a character reference that `rest`, the text after an `&`,
/// starts with: its length, and what it stands for. Waits if more text could make
/// it longer.
pub(crate) fn longest_name(
    rest: &str,
    finished: bool,
) -> Result<Option<(usize, &'static str)>, Wait> {
    // The names that start with what has been read so far. They are sorted, so
    // they are next to each other, and a complete one is first.
    let mut names: &[(&str, &str)] = &ENTITIES;
    let mut longest = None;
    for (index, byte) in rest.bytes().enumerate() {
        let at = |name: &str| name.as_bytes().get(index).copied();
        let start = names.partition_point(|(name, _)| at(name) < Some(byte));
        let end = names.partition_point(|(name, _)| at(name) <= Some(byte));
        names = names.get(start..end).unwrap_or_default();
        let Some((name, value)) = names.first() else {
            return Ok(longest);
        };
        let size = index.saturating_add(1);
        if name.len() == size {
            longest = Some((size, *value));
            if byte == b';' {
                return Ok(longest);
            }
        }
    }
    if finished { Ok(longest) } else { Err(Wait) }
}

/// The character that a number stands for when it is not its own: the standard
/// reads these as Windows-1252.
pub(crate) fn replacement(number: u32) -> Option<char> {
    Some(match number {
        0x80 => '\u{20AC}',
        0x82 => '\u{201A}',
        0x83 => '\u{0192}',
        0x84 => '\u{201E}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02C6}',
        0x89 => '\u{2030}',
        0x8A => '\u{0160}',
        0x8B => '\u{2039}',
        0x8C => '\u{0152}',
        0x8E => '\u{017D}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02DC}',
        0x99 => '\u{2122}',
        0x9A => '\u{0161}',
        0x9B => '\u{203A}',
        0x9C => '\u{0153}',
        0x9E => '\u{017E}',
        0x9F => '\u{0178}',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_sorted() {
        assert!(ENTITIES.is_sorted_by(|a, b| a.0 < b.0));
    }

    #[test]
    fn the_longest_name_wins() {
        let find = |text| longest_name(text, true).unwrap();
        assert_eq!(find("notin;"), Some((6, "\u{2209}")));
        assert_eq!(find("notit;"), Some((3, "\u{ac}")));
        assert_eq!(find("no"), None);
        assert_eq!(find(""), None);
        assert_eq!(find("\u{e9}"), None);
    }

    #[test]
    fn waits_only_while_a_longer_name_is_possible() {
        assert!(longest_name("noti", false).is_err());
        assert!(longest_name("", false).is_err());
        assert_eq!(longest_name("amp;", false).unwrap(), Some((4, "&")));
        assert_eq!(longest_name("notit", false).unwrap(), Some((3, "\u{ac}")));
    }
}
