//! The map inside a folder of notes: which note links to which, and the
//! part of that to show.
//!
//! A notes folder can hold thousands of notes, and a picture of all of them
//! is neither drawable nor readable. So the map is local: it opens on the
//! notes that are linked the most, and pressing a note shows that note with
//! the notes it links to and the ones that link to it.
//!
//! The links are read from the notes' own files when the map is opened;
//! nothing about them is stored.

use serde::Serialize;
use std::collections::{BTreeSet, HashMap};

/// One note, as the map needs it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Note {
    pub id: String,
    /// The name it is shown by.
    pub name: String,
    /// The names a link may call it by, lowercased: its file's name without
    /// the ending, and its title when it has one.
    pub keys: Vec<String>,
    /// The pages it links to, lowercased.
    pub targets: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MapNote {
    pub id: String,
    pub name: String,
    /// How many notes it is linked with, in the whole folder.
    pub links: usize,
    pub center: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MapNoteLink {
    pub a: String,
    pub b: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FolderMap {
    /// The notes shown.
    pub notes: Vec<MapNote>,
    pub links: Vec<MapNoteLink>,
    /// Notes in the folder, and how many of them are linked with another.
    pub total: usize,
    pub linked: usize,
}

/// The part of a folder's notes to show, at most `limit`: with no center,
/// the notes linked with the most others (by name when none links to any);
/// with a center, that note and the notes it is linked with, the most
/// linked first.
pub(crate) fn folder_map(notes: &[Note], center: Option<&str>, limit: usize) -> FolderMap {
    let mut by_key: HashMap<&str, usize> = HashMap::new();
    for (i, n) in notes.iter().enumerate() {
        for k in &n.keys {
            by_key.entry(k.as_str()).or_insert(i);
        }
    }
    // A link joins two notes whichever of them wrote it.
    let mut joined: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (i, n) in notes.iter().enumerate() {
        for t in &n.targets {
            if let Some(&j) = by_key.get(t.as_str()) {
                if i != j {
                    joined.insert((i.min(j), i.max(j)));
                }
            }
        }
    }
    let mut degree = vec![0usize; notes.len()];
    for (a, b) in &joined {
        degree[*a] += 1;
        degree[*b] += 1;
    }
    let by_weight = |a: &usize, b: &usize| degree[*b].cmp(&degree[*a]).then_with(|| notes[*a].name.to_lowercase().cmp(&notes[*b].name.to_lowercase()));
    let middle = center.and_then(|id| notes.iter().position(|n| n.id == id));
    let mut shown: Vec<usize> = match middle {
        Some(c) => {
            let mut near: Vec<usize> = joined.iter().filter_map(|(a, b)| if *a == c { Some(*b) } else if *b == c { Some(*a) } else { None }).collect();
            near.sort_by(by_weight);
            near.truncate(limit.saturating_sub(1));
            let mut all = vec![c];
            all.extend(near);
            all
        }
        None => {
            let mut all: Vec<usize> = (0..notes.len()).collect();
            all.sort_by(by_weight);
            all.truncate(limit);
            all
        }
    };
    shown.dedup();
    let on: BTreeSet<usize> = shown.iter().copied().collect();
    FolderMap {
        notes: shown.iter().map(|&i| MapNote { id: notes[i].id.clone(), name: notes[i].name.clone(), links: degree[i], center: Some(i) == middle }).collect(),
        links: joined.iter().filter(|(a, b)| on.contains(a) && on.contains(b)).map(|(a, b)| MapNoteLink { a: notes[*a].id.clone(), b: notes[*b].id.clone() }).collect(),
        total: notes.len(),
        linked: degree.iter().filter(|d| **d > 0).count(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, name: &str, targets: &[&str]) -> Note {
        Note { id: id.into(), name: name.into(), keys: vec![name.to_lowercase()], targets: targets.iter().map(|t| t.to_lowercase()).collect() }
    }

    fn vault() -> Vec<Note> {
        vec![
            note("a", "Ovens", &["Bread", "Suppliers", "A page that does not exist"]),
            note("b", "Bread", &["Ovens", "Flour"]),
            note("c", "Flour", &["Suppliers"]),
            note("d", "Suppliers", &[]),
            note("e", "Holiday hours", &[]),
            note("f", "Mixers", &["Mixers"]),
        ]
    }

    #[test]
    fn the_map_opens_on_the_notes_linked_with_the_most_others() {
        let map = folder_map(&vault(), None, 3);
        // Ovens, Bread, Flour and Suppliers each join two others; the name settles it.
        assert_eq!(map.notes.iter().map(|n| (n.name.as_str(), n.links)).collect::<Vec<_>>(), vec![("Bread", 2), ("Flour", 2), ("Ovens", 2)]);
        // Only the lines between notes that are shown; a link each way is one line.
        assert_eq!(map.links, vec![MapNoteLink { a: "a".into(), b: "b".into() }, MapNoteLink { a: "b".into(), b: "c".into() }]);
        assert_eq!((map.total, map.linked), (6, 4));
        assert!(map.notes.iter().all(|n| !n.center));
    }

    #[test]
    fn pressing_a_note_shows_it_with_what_it_links_to_and_what_links_to_it() {
        let map = folder_map(&vault(), Some("d"), 60);
        // Suppliers wrote no link itself: Ovens and Flour link to it.
        assert_eq!(map.notes.iter().map(|n| (n.name.as_str(), n.center)).collect::<Vec<_>>(), vec![("Suppliers", true), ("Flour", false), ("Ovens", false)]);
        assert_eq!(map.links.len(), 2);
        // A note with no links is shown alone.
        let alone = folder_map(&vault(), Some("e"), 60);
        assert_eq!(alone.notes.len(), 1);
        assert!(alone.links.is_empty());
    }

    #[test]
    fn a_link_to_itself_or_to_no_note_joins_nothing_and_a_folder_with_no_links_shows_notes_by_name() {
        let plain = vec![note("x", "Zebra", &[]), note("y", "apple", &["apple"]), note("z", "Mango", &["nowhere"])];
        let map = folder_map(&plain, None, 2);
        assert_eq!(map.notes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), vec!["apple", "Mango"]);
        assert_eq!((map.links.len(), map.linked), (0, 0));
        assert_eq!(folder_map(&[], None, 60), FolderMap::default());
    }
}
