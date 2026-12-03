//! Editing commands shared by the editors: stacking order and groups.
use crate::LabelDocument;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Order {
    /// On top of everything.
    Front,
    /// One step up, past the next element that is not selected.
    Forward,
    Backward,
    /// Under everything.
    Back,
}

/// The ids with every element that shares a group with one of them, in drawing order.
pub fn with_groups(doc: &LabelDocument, ids: &[String]) -> Vec<String> {
    let groups: Vec<&str> = doc
        .elements
        .iter()
        .filter(|e| ids.contains(&e.id) && !e.group.is_empty())
        .map(|e| e.group.as_str())
        .collect();
    doc.elements
        .iter()
        .filter(|e| ids.contains(&e.id) || groups.contains(&e.group.as_str()))
        .map(|e| e.id.clone())
        .collect()
}

/// Moves the selected elements (and their groups) up or down the stack as one block, keeping their own order.
/// Returns false when nothing moved.
pub fn reorder(doc: &mut LabelDocument, ids: &[String], order: Order) -> bool {
    let chosen = with_groups(doc, ids);
    if chosen.is_empty() {
        return false;
    }
    let before: Vec<String> = doc.elements.iter().map(|e| e.id.clone()).collect();
    let (picked, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut doc.elements).into_iter().partition(|e| chosen.contains(&e.id));
    let first = before.iter().position(|id| chosen.contains(id)).unwrap_or(0);
    let last = before.iter().rposition(|id| chosen.contains(id)).unwrap_or(0);
    // Index in `rest` where the block goes.
    let below = before[..first].iter().filter(|id| !chosen.contains(id)).count();
    let above = before[..=last].iter().filter(|id| !chosen.contains(id)).count();
    let at = match order {
        Order::Front => rest.len(),
        Order::Back => 0,
        Order::Forward => (above + 1).min(rest.len()),
        Order::Backward => below.saturating_sub(1),
    };
    let tail = rest.split_off(at);
    rest.extend(picked);
    rest.extend(tail);
    doc.elements = rest;
    doc.elements.iter().map(|e| &e.id).ne(before.iter())
}

/// Puts the elements (and the groups they are in) into one new group; returns its id. Needs two elements.
pub fn group(doc: &mut LabelDocument, ids: &[String]) -> Option<String> {
    let chosen = with_groups(doc, ids);
    if chosen.len() < 2 {
        return None;
    }
    let mut n = 1;
    while doc.elements.iter().any(|e| e.group == format!("g{n}")) {
        n += 1;
    }
    let id = format!("g{n}");
    for e in doc.elements.iter_mut().filter(|e| chosen.contains(&e.id)) {
        e.group = id.clone();
    }
    Some(id)
}

/// Dissolves the groups the elements are in. Returns false when none was grouped.
pub fn ungroup(doc: &mut LabelDocument, ids: &[String]) -> bool {
    let chosen = with_groups(doc, ids);
    let mut changed = false;
    for e in doc.elements.iter_mut().filter(|e| chosen.contains(&e.id) && !e.group.is_empty()) {
        e.group.clear();
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(n: usize) -> LabelDocument {
        let mut d = LabelDocument::new(50.0, 30.0);
        for i in 1..=n {
            d.elements.push(crate::design::Element::new(&format!("e{i}"), 1.0, 1.0, 5.0, 5.0, crate::design::Kind::Line { stroke: 0.3 }));
        }
        d
    }
    fn order(d: &LabelDocument) -> Vec<&str> {
        d.elements.iter().map(|e| e.id.as_str()).collect()
    }
    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn stacking_moves_the_selection_as_a_block() {
        let mut d = doc(5);
        assert!(reorder(&mut d, &ids(&["e2"]), Order::Forward));
        assert_eq!(order(&d), ["e1", "e3", "e2", "e4", "e5"]);
        assert!(reorder(&mut d, &ids(&["e2"]), Order::Front));
        assert_eq!(order(&d), ["e1", "e3", "e4", "e5", "e2"]);
        assert!(!reorder(&mut d, &ids(&["e2"]), Order::Front));
        assert!(reorder(&mut d, &ids(&["e4", "e5"]), Order::Backward));
        assert_eq!(order(&d), ["e1", "e4", "e5", "e3", "e2"]);
        assert!(reorder(&mut d, &ids(&["e5"]), Order::Back));
        assert_eq!(order(&d), ["e5", "e1", "e4", "e3", "e2"]);
        assert!(!reorder(&mut d, &ids(&["e5"]), Order::Backward));
    }

    #[test]
    fn groups_travel_together() {
        let mut d = doc(4);
        assert_eq!(group(&mut d, &ids(&["e1"])), None);
        assert_eq!(group(&mut d, &ids(&["e1", "e3"])).as_deref(), Some("g1"));
        assert_eq!(with_groups(&d, &ids(&["e3"])), ids(&["e1", "e3"]));
        assert!(reorder(&mut d, &ids(&["e1"]), Order::Front));
        assert_eq!(order(&d), ["e2", "e4", "e1", "e3"]);
        assert_eq!(group(&mut d, &ids(&["e2", "e4"])).as_deref(), Some("g2"));
        assert!(ungroup(&mut d, &ids(&["e3"])));
        assert!(d.elements.iter().filter(|e| e.group == "g1").count() == 0);
        assert!(!ungroup(&mut d, &ids(&["e3"])));
    }
}
