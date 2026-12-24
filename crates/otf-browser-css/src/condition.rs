use crate::token::{Bracket, TokenKind};
use crate::values::{Value, Values};

/// How deep conditions may be inside each other. What is deeper is not understood.
const MAX_DEPTH: u8 = 32;

/// Yes, no, or `None` for what is not known.
pub(crate) type Answer = Option<bool>;

/// What does not follow the syntax.
pub(crate) struct Invalid;

/// Tells whether what is in brackets, or a function, is so. `None` if it is not
/// known.
pub(crate) type Test<'t> = dyn Fn(&Value<'_>) -> Answer + 't;

impl Values<'_> {
    /// Whether a condition with `not`, `and` and `or` holds, such as that of
    /// `@supports`. The test is asked of each pair of brackets that is not a
    /// condition itself, and of each function. It gives `None` for what is not
    /// known, and then this may too, as it does for what is not a condition.
    #[must_use]
    pub fn condition(&self, test: &dyn Fn(&Value<'_>) -> Option<bool>) -> Option<bool> {
        condition(self.clone(), true, 0, test).unwrap_or(None)
    }
}

pub(crate) fn condition(
    mut values: Values<'_>,
    has_or: bool,
    depth: u8,
    test: &Test<'_>,
) -> Result<Answer, Invalid> {
    values.skip_whitespace();
    let mut rest = values.clone();
    if rest
        .take_ident()
        .is_some_and(|word| word.eq_ignore_ascii_case("not"))
    {
        let answer = in_brackets(&mut rest, depth, test)?;
        rest.skip_whitespace();
        return if rest.is_empty() {
            Ok(not(answer))
        } else {
            Err(Invalid)
        };
    }
    let mut answer = in_brackets(&mut values, depth, test)?;
    // Which of the two it is, once there is one.
    let mut is_or = None;
    loop {
        values.skip_whitespace();
        if values.is_empty() {
            return Ok(answer);
        }
        let word = values.take_ident().ok_or(Invalid)?;
        let next_is_or = word.eq_ignore_ascii_case("or");
        if !next_is_or && !word.eq_ignore_ascii_case("and")
            || next_is_or && !has_or
            || is_or.is_some_and(|is_or| is_or != next_is_or)
        {
            return Err(Invalid);
        }
        is_or = Some(next_is_or);
        let next = in_brackets(&mut values, depth, test)?;
        answer = if next_is_or {
            not(and(not(answer), not(next)))
        } else {
            and(answer, next)
        };
    }
}

fn in_brackets(values: &mut Values<'_>, depth: u8, test: &Test<'_>) -> Result<Answer, Invalid> {
    values.skip_whitespace();
    let value = values.next().ok_or(Invalid)?;
    let inside = match &value {
        Value::Block(Bracket::Round, inside) => {
            let depth = depth.saturating_add(1);
            if depth < MAX_DEPTH
                && let Ok(answer) = condition(inside.clone(), true, depth, test)
            {
                return Ok(answer);
            }
            inside
        }
        Value::Function(_, inside) => inside,
        _ => return Err(Invalid),
    };
    match test(&value) {
        Some(answer) => Ok(Some(answer)),
        // This may come to mean something, but does not yet.
        None if inside.is_any_value() => Ok(None),
        None => Err(Invalid),
    }
}

pub(crate) fn not(answer: Answer) -> Answer {
    answer.map(|answer| !answer)
}

/// No if either is, whatever the other may be.
pub(crate) fn and(a: Answer, b: Answer) -> Answer {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

impl<'a> Values<'a> {
    /// Takes a name, if one comes next.
    pub(crate) fn take_ident(&mut self) -> Option<&'a str> {
        let mut next = self.clone();
        let Some(Value::Token(TokenKind::Ident(name))) = next.next() else {
            return None;
        };
        *self = next;
        Some(name)
    }
}
