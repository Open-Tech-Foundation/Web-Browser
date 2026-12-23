use otf_browser_css::{Element, State};

use crate::element::ElementRef;

/// The kinds of `<input>` that text is written in, or something like it.
const TEXT_INPUTS: &[&str] = &[
    "date",
    "datetime-local",
    "email",
    "month",
    "number",
    "password",
    "search",
    "tel",
    "text",
    "time",
    "url",
    "week",
];

/// All kinds of `<input>` but those above.
const OTHER_INPUTS: &[&str] = &[
    "button", "checkbox", "color", "file", "hidden", "image", "radio", "range", "reset", "submit",
];

/// Of those, the ones that cannot be required.
const NEVER_REQUIRED: &[&str] = &[
    "button", "color", "hidden", "image", "range", "reset", "submit",
];

impl<'a> ElementRef<'a> {
    /// Whether it is in a state. For form controls, this is how the page made them:
    /// what the user has done comes with forms.
    pub(crate) fn is_in_state(self, state: State) -> bool {
        let page = self.page.state;
        let contains = |inner: Option<_>| {
            inner
                .and_then(|node| self.page.element(node))
                .is_some_and(|inner| inner.ancestors().any(|outer| outer == self))
        };
        match state {
            State::Hover => return contains(page.hovered),
            State::Active => return contains(page.active),
            State::Focus => return page.focused == Some(self.node),
            State::FocusVisible => return page.is_focus_visible && page.focused == Some(self.node),
            State::FocusWithin => return contains(page.focused),
            State::Target => return page.target == Some(self.node),
            _ => {}
        }
        if !self.is_html() {
            return state == State::Defined;
        }
        let name = self.name();
        let has = |attribute| self.attribute(attribute).is_some();
        match state {
            State::Link => matches!(name, "a" | "area") && has("href"),
            State::Open => matches!(name, "details" | "dialog") && has("open"),
            State::Defined => !name.contains('-'),
            State::Enabled => self.can_be_disabled() && !self.is_disabled(),
            State::Disabled => self.is_disabled(),
            State::Checked | State::Default => self.is_checked() == Some(true),
            State::Unchecked => self.is_checked() == Some(false),
            State::Indeterminate => name == "progress" && !has("value"),
            State::Required => self.can_be_required() && has("required"),
            State::Optional => self.can_be_required() && !has("required"),
            State::ReadWrite => self.is_writable(),
            State::ReadOnly => !self.is_writable(),
            State::PlaceholderShown => {
                self.takes_text()
                    && has("placeholder")
                    && match name {
                        "input" => self.attribute("value").is_none_or(str::is_empty),
                        _ => self.page.document.children(self.node).next().is_none(),
                    }
            }
            _ => false,
        }
    }

    /// The kind of an `<input>`. One that is not known is a text field.
    fn input_type(self) -> Option<&'static str> {
        if self.name() != "input" {
            return None;
        }
        let kind = self.attribute("type").unwrap_or("text");
        let known = TEXT_INPUTS.iter().chain(OTHER_INPUTS);
        Some(
            known
                .copied()
                .find(|known| kind.eq_ignore_ascii_case(known))
                .unwrap_or("text"),
        )
    }

    fn takes_text(self) -> bool {
        self.name() == "textarea" || self.input_type().is_some_and(|t| TEXT_INPUTS.contains(&t))
    }

    fn is_writable(self) -> bool {
        self.takes_text() && self.attribute("readonly").is_none() && !self.is_disabled()
    }

    fn can_be_required(self) -> bool {
        matches!(self.name(), "select" | "textarea")
            || self
                .input_type()
                .is_some_and(|kind| !NEVER_REQUIRED.contains(&kind))
    }

    fn is_checked(self) -> Option<bool> {
        match (self.name(), self.input_type()) {
            ("option", _) => Some(self.attribute("selected").is_some()),
            (_, Some("checkbox" | "radio")) => Some(self.attribute("checked").is_some()),
            _ => None,
        }
    }

    fn can_be_disabled(self) -> bool {
        matches!(
            self.name(),
            "button" | "input" | "select" | "textarea" | "optgroup" | "option" | "fieldset"
        )
    }

    fn is_disabled(self) -> bool {
        if !self.can_be_disabled() {
            return false;
        }
        if self.attribute("disabled").is_some() {
            return true;
        }
        let disables = |outer: Self, name| {
            outer.is_html() && outer.name() == name && outer.attribute("disabled").is_some()
        };
        match self.name() {
            "optgroup" => false,
            "option" => self
                .parent()
                .is_some_and(|parent| disables(parent, "optgroup")),
            _ => {
                // A fieldset disables all in it, except in its first legend.
                let mut inner = self;
                self.ancestors().skip(1).any(|outer| {
                    let in_legend = inner.name() == "legend"
                        && std::iter::successors(inner.previous(), Element::previous)
                            .all(|before| before.name() != "legend");
                    inner = outer;
                    disables(outer, "fieldset") && !in_legend
                })
            }
        }
    }
}
