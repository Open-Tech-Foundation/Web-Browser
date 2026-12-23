use crate::token::{Number, TokenKind};
use crate::values::{Value, Values};

/// The places `step × n + offset`, for each `n` from 0, as in `:nth-child(2n+1)`.
/// The first place is 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Nth {
    /// How far each is from the one before.
    pub step: i32,
    /// Where they begin.
    pub offset: i32,
}

impl Nth {
    /// Takes one from the start of some values, white space before it included. If
    /// there is none, what is left of them is of no use.
    pub fn take(values: &mut Values<'_>) -> Option<Self> {
        values.skip_whitespace();
        // Only here may there be no white space after the plus.
        let plus = values.eat(&TokenKind::Delim('+'));
        let (step, rest) = match token(values)? {
            TokenKind::Number(Number {
                integer: Some(offset),
                ..
            }) if !plus => {
                return Some(Self {
                    step: 0,
                    offset: *offset,
                });
            }
            TokenKind::Dimension(
                Number {
                    integer: Some(step),
                    ..
                },
                unit,
            ) if !plus => (*step, strip_n(unit)?),
            TokenKind::Ident(name) if !plus && name.eq_ignore_ascii_case("odd") => {
                return Some(Self { step: 2, offset: 1 });
            }
            TokenKind::Ident(name) if !plus && name.eq_ignore_ascii_case("even") => {
                return Some(Self { step: 2, offset: 0 });
            }
            TokenKind::Ident(name) => match name.strip_prefix('-') {
                Some(name) if !plus => (-1, strip_n(name)?),
                _ => (1, strip_n(name)?),
            },
            _ => return None,
        };
        let offset = match rest {
            "" => offset(values)?,
            // The minus became a part of the name: `n- 1`, `n-1`.
            "-" => {
                values.skip_whitespace();
                unsigned(values)?.checked_neg()?
            }
            _ if rest.get(1..)?.bytes().all(|b| b.is_ascii_digit()) => {
                rest.parse().unwrap_or(i32::MIN)
            }
            _ => return None,
        };
        Some(Self { step, offset })
    }

    /// Whether this place, from 1, is one of them.
    #[must_use]
    pub fn contains(self, place: i32) -> bool {
        let distance = i64::from(place).saturating_sub(i64::from(self.offset));
        match i64::from(self.step) {
            0 => distance == 0,
            step => {
                distance == 0
                    || distance.signum() == step.signum() && distance.checked_rem(step) == Some(0)
            }
        }
    }
}

/// What comes after the `n`, if there is one: nothing, or a minus and perhaps more.
fn strip_n(name: &str) -> Option<&str> {
    let rest = name.strip_prefix(['n', 'N'])?;
    (rest.is_empty() || rest.starts_with('-')).then_some(rest)
}

/// What is added after `n`, if anything is.
fn offset(values: &mut Values<'_>) -> Option<i32> {
    let mut rest = values.clone();
    rest.skip_whitespace();
    let offset = match token(&mut rest) {
        Some(TokenKind::Number(Number {
            integer: Some(offset),
            signed: true,
            ..
        })) => *offset,
        Some(TokenKind::Delim(sign @ ('+' | '-'))) => {
            rest.skip_whitespace();
            let offset = unsigned(&mut rest)?;
            if *sign == '-' {
                offset.checked_neg()?
            } else {
                offset
            }
        }
        _ => return Some(0),
    };
    *values = rest;
    Some(offset)
}

fn unsigned(values: &mut Values<'_>) -> Option<i32> {
    match token(values)? {
        TokenKind::Number(Number {
            integer,
            signed: false,
            ..
        }) => *integer,
        _ => None,
    }
}

fn token<'a>(values: &mut Values<'a>) -> Option<&'a TokenKind> {
    match values.next()? {
        Value::Token(token) => Some(token),
        _ => None,
    }
}
