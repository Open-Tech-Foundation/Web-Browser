//! The tree, checked against a simple one.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use otf_browser_dom::{Document, Element, Error, NodeData, NodeId};

fn element(document: &mut Document) -> Result<NodeId, Error> {
    document.create(NodeData::Element(Element::html("p")))
}

#[test]
fn a_freed_node_never_comes_back() -> Result<(), Error> {
    let mut document = Document::new(10);
    let outer = element(&mut document)?;
    let inner = element(&mut document)?;
    let contents = document.create(NodeData::Fragment)?;
    if let Some(element) = document.element_mut(inner) {
        element.template_contents = Some(contents);
    }
    document.append(outer, document.root())?;
    document.append(inner, outer)?;
    document.insert_text("x", contents, None)?;
    assert_eq!(document.node_count(), 4);

    document.free(outer);
    assert_eq!(document.node_count(), 0);
    let new: Vec<NodeId> = (0..4)
        .map(|_| element(&mut document))
        .collect::<Result<_, _>>()?;
    for old in [outer, inner, contents] {
        assert!(!new.contains(&old));
        assert_eq!(document.data(old), None);
        assert_eq!(document.append(old, document.root()), Err(Error::Freed));
        assert_eq!(document.append(new[0], old), Err(Error::Freed));
        document.free(old);
    }
    assert_eq!(document.node_count(), 4);
    document.free(document.root());
    assert_eq!(document.data(document.root()), Some(&NodeData::Document));
    Ok(())
}

#[test]
fn refuses_what_would_break_the_tree() -> Result<(), Error> {
    let mut document = Document::new(4);
    let root = document.root();
    let (a, b) = (element(&mut document)?, element(&mut document)?);
    document.append(a, root)?;
    document.append(b, a)?;
    assert_eq!(document.append(a, a), Err(Error::Misplaced));
    assert_eq!(document.append(a, b), Err(Error::Misplaced));
    assert_eq!(document.append(root, b), Err(Error::Misplaced));
    assert_eq!(document.insert(b, root, Some(b)), Err(Error::NotAChild));
    assert_eq!(document.insert_text("x", root, None), Err(Error::Misplaced));
    assert_eq!(document.create(NodeData::Document), Err(Error::Misplaced));
    document.insert_text("x", b, None)?;
    let text = document.first_child(b).ok_or(Error::Freed)?;
    assert_eq!(document.append(a, text), Err(Error::Misplaced));
    element(&mut document)?;
    assert_eq!(document.node_count(), 4);
    assert_eq!(element(&mut document), Err(Error::Full));
    assert_eq!(document.insert_text("y", a, None), Err(Error::Full));
    // Text next to text needs no room.
    document.insert_text("y", b, None)?;
    assert_eq!(document.data(text), Some(&NodeData::Text("xy".to_owned())));
    Ok(())
}

#[test]
fn a_very_deep_tree_is_no_trouble() -> Result<(), Error> {
    const DEEP: usize = 1_000_000;
    let mut document = Document::new(DEEP);
    let mut parent = document.root();
    let mut top = parent;
    for depth in 0..DEEP {
        let node = element(&mut document)?;
        document.append(node, parent)?;
        parent = node;
        if depth == 0 {
            top = node;
        }
    }
    assert_eq!(
        document.descendants(document.root()).last(),
        Some((parent, DEEP))
    );
    document.free(top);
    assert_eq!(document.node_count(), 0);
    Ok(())
}

/// Random changes, also done to lists of children, which cannot be wrong in the
/// same way. After each, both must agree.
#[test]
fn random_changes_keep_the_tree_whole() -> Result<(), Error> {
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut below = |limit: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed.checked_rem(limit as u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0)
    };
    for _ in 0..200 {
        let mut document = Document::new(12);
        let mut model: HashMap<NodeId, Vec<NodeId>> = HashMap::from([(document.root(), vec![])]);
        let mut nodes = vec![document.root()];
        for _ in 0..12 {
            let node = element(&mut document)?;
            model.insert(node, vec![]);
            nodes.push(node);
        }
        for _ in 0..200 {
            let (node, parent) = (nodes[below(nodes.len())], nodes[below(nodes.len())]);
            let siblings = &model[&parent];
            let before = siblings
                .get(below(siblings.len().saturating_add(1)))
                .copied();
            match below(8) {
                0 => {
                    document.detach(node);
                    model
                        .values_mut()
                        .for_each(|children| children.retain(|c| *c != node));
                }
                1 => {
                    let moved = document.move_children(node, parent, None);
                    if moved.is_ok() {
                        let children = model.insert(node, vec![]).unwrap_or_default();
                        model.entry(parent).or_default().extend(children);
                    } else if node != parent {
                        // Some may have moved. Take the document's word for those,
                        // and check the rest of the tree below.
                        for id in [node, parent] {
                            model.insert(id, document.children(id).collect());
                        }
                    }
                }
                _ => {
                    if document.insert(node, parent, before).is_ok() && before != Some(node) {
                        model
                            .values_mut()
                            .for_each(|children| children.retain(|c| *c != node));
                        let children = model.entry(parent).or_default();
                        let place = before.and_then(|b| children.iter().position(|c| *c == b));
                        children.insert(place.unwrap_or(children.len()), node);
                    }
                }
            }
            for id in &nodes {
                let children: Vec<NodeId> = document.children(*id).collect();
                assert_eq!(children, model[id]);
                assert_eq!(document.last_child(*id), children.last().copied());
                let mut previous = None;
                for child in children {
                    assert_eq!(document.parent(child), Some(*id));
                    assert_eq!(document.previous(child), previous);
                    previous = Some(child);
                }
                // No node is its own ancestor: going up ends.
                let up = std::iter::successors(Some(*id), |id| document.parent(*id));
                assert!(up.take(20).count() < 20);
            }
        }
    }
    Ok(())
}
