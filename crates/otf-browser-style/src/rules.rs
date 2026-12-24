use std::collections::HashMap;

use otf_browser_css::{Device, Key, Selector};

use crate::declaration::Declared;
use crate::element::ElementRef;
use crate::sheet::{Origin, StyleSheet};

/// The rules that count on a device, ready to be asked for each element.
#[derive(Debug)]
pub struct Rules<'s> {
    pub(crate) device: Device,
    pub(crate) rules: Vec<ActiveRule<'s>>,
    /// The selectors that may match an element with this ID, and so on.
    by_id: HashMap<&'s str, Vec<Entry<'s>>>,
    by_class: HashMap<&'s str, Vec<Entry<'s>>>,
    by_name: HashMap<&'s str, Vec<Entry<'s>>>,
    others: Vec<Entry<'s>>,
}

/// A rule, whose place among the others is the order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ActiveRule<'s> {
    pub(crate) sheet: &'s StyleSheet,
    pub(crate) declarations: &'s [Declared],
    /// The place of its layer among those of the origin. The last is no layer.
    pub(crate) layer: usize,
}

/// One selector of a rule.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry<'s> {
    pub(crate) rule: usize,
    pub(crate) selector: &'s Selector,
}

impl<'s> Rules<'s> {
    /// The rules of some style sheets, in their order.
    #[must_use]
    pub fn new(sheets: impl IntoIterator<Item = &'s StyleSheet>, device: &Device) -> Self {
        let mut rules = Self {
            device: *device,
            rules: Vec::new(),
            by_id: HashMap::new(),
            by_class: HashMap::new(),
            by_name: HashMap::new(),
            others: Vec::new(),
        };
        let mut layers: HashMap<Origin, Layers<'s>> = HashMap::new();
        for sheet in sheets {
            rules.add(sheet, device, layers.entry(sheet.origin).or_default());
        }
        let orders: HashMap<Origin, Vec<usize>> = layers
            .iter()
            .map(|(origin, layers)| (*origin, layers.order()))
            .collect();
        for rule in &mut rules.rules {
            let order = orders
                .get(&rule.sheet.origin)
                .and_then(|order| order.get(rule.layer));
            rule.layer = order.copied().unwrap_or(0);
        }
        rules
    }

    fn add(&mut self, sheet: &'s StyleSheet, device: &Device, layers: &mut Layers<'s>) {
        let mut is_active: Vec<bool> = Vec::with_capacity(sheet.groups.len());
        for group in &sheet.groups {
            let matches = group
                .media
                .is_none_or(|media| device.matches(&sheet.source.part(media)));
            // The first is in itself.
            let outer = is_active.get(group.parent).copied().unwrap_or(true);
            is_active.push(outer && matches);
        }
        // The layers of this sheet among all. A layer that only an `@media` names that
        // does not match is not there, and does not count for the order.
        let mut known: Vec<Option<usize>> = vec![None; sheet.layers.len()];
        for item in &sheet.items {
            if !is_active.get(item.group).copied().unwrap_or(false) {
                continue;
            }
            let layer = layers.find(sheet, item.layer, &mut known);
            let Some(rule) = &item.rule else {
                continue;
            };
            let index = self.rules.len();
            self.rules.push(ActiveRule {
                sheet,
                declarations: sheet
                    .declarations
                    .get(rule.declarations.clone())
                    .unwrap_or_default(),
                layer,
            });
            for selector in rule.selectors.iter() {
                let entry = Entry {
                    rule: index,
                    selector,
                };
                match selector.key() {
                    Key::Id(id) => self.by_id.entry(id).or_default().push(entry),
                    Key::Class(class) => self.by_class.entry(class).or_default().push(entry),
                    Key::Name { written, lower } => {
                        self.by_name.entry(lower).or_default().push(entry);
                        if written != lower {
                            self.by_name.entry(written).or_default().push(entry);
                        }
                    }
                    Key::Any => self.others.push(entry),
                }
            }
        }
    }

    /// The selectors that may match an element. One can be there twice.
    pub(crate) fn candidates(&self, element: ElementRef<'_>) -> impl Iterator<Item = Entry<'s>> {
        let id = element.attribute("id").and_then(|id| self.by_id.get(id));
        let classes = element
            .classes()
            .filter_map(|class| self.by_class.get(class));
        let name = self.by_name.get(element.element.name.as_str());
        id.into_iter()
            .chain(classes)
            .chain(name)
            .chain([&self.others])
            .flatten()
            .copied()
    }
}

/// The layers of an origin, from all of its style sheets.
#[derive(Debug, Default)]
struct Layers<'s> {
    /// What is in each, in order. The first is no layer.
    children: Vec<Vec<usize>>,
    named: HashMap<(usize, &'s str), usize>,
}

impl<'s> Layers<'s> {
    /// The place in here of a layer of a style sheet, which is added if it is new.
    fn find(&mut self, sheet: &'s StyleSheet, layer: usize, known: &mut [Option<usize>]) -> usize {
        if self.children.is_empty() {
            self.children.push(Vec::new());
        }
        // From the inside out to the first that is known, then back.
        let mut missing = Vec::new();
        let mut at = layer;
        let mut found = 0;
        while at != 0 {
            if let Some(Some(place)) = known.get(at) {
                found = *place;
                break;
            }
            missing.push(at);
            at = sheet.layers.get(at).map_or(0, |layer| layer.parent);
        }
        for layer in missing.into_iter().rev() {
            let name = sheet
                .layers
                .get(layer)
                .and_then(|layer| layer.name.as_deref());
            let new = self.children.len();
            let place = match name {
                Some(name) => *self.named.entry((found, name)).or_insert(new),
                None => new,
            };
            if place == new {
                self.children.push(Vec::new());
                if let Some(siblings) = self.children.get_mut(found) {
                    siblings.push(new);
                }
            }
            if let Some(known) = known.get_mut(layer) {
                *known = Some(place);
            }
            found = place;
        }
        found
    }

    /// For each layer its place in the order: after all that is in it.
    fn order(&self) -> Vec<usize> {
        let mut order = vec![0; self.children.len()];
        let mut next = self.children.len();
        // From the last to the first: each before what is in it.
        let mut waiting = vec![0];
        while let Some(layer) = waiting.pop() {
            next = next.saturating_sub(1);
            if let Some(place) = order.get_mut(layer) {
                *place = next;
            }
            waiting.extend(self.children.get(layer).into_iter().flatten());
        }
        order
    }
}
