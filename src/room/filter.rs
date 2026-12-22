use super::Room;
use crate::model::{Entity, World};
use std::collections::{BTreeMap, HashSet};

pub(super) const PAGE: usize = 48;

pub(super) fn kind(e: &Entity) -> &str {
    e.data["kind"]
        .as_str()
        .filter(|k| !k.is_empty())
        .unwrap_or(&e.kind)
}

pub(super) fn kinds(world: &World) -> Vec<(String, usize)> {
    let mut counts = BTreeMap::new();
    for e in world.entities.values() {
        *counts.entry(kind(e)).or_default() += 1usize;
    }
    let mut ranked: Vec<(&str, usize)> = counts.into_iter().collect();
    ranked.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
    ranked
        .into_iter()
        .take(4)
        .map(|(k, count)| (k.to_owned(), count))
        .collect()
}

// Reuse the search across playback frames. Positions and playback times
// deliberately aren't search fields: they change on every frame.
#[derive(Default)]
pub(super) struct Matches {
    revision: u64,
    view: String,
    linked: bool,
    query: String,
    related: Option<String>,
    ids: Vec<String>,
}

fn contains(e: &Entity, id: &str, query: &str) -> bool {
    if let Some(value) = query.strip_prefix("type:") {
        return kind(e).to_lowercase() == value;
    }
    let fields = [id, &e.label, &e.kind, &e.status, &e.source];
    let extra = [
        &e.data["kind"],
        &e.data["name"],
        &e.data["mmsi"],
        &e.data["country"],
        &e.data["provenance"]["title"],
    ];
    fields
        .into_iter()
        .chain(extra.into_iter().filter_map(|v| v.as_str()))
        .any(|field| field.to_lowercase().contains(query))
}

impl Matches {
    fn current(&self, s: &Room, query: &str, related: Option<&String>) -> bool {
        self.revision == s.world.revision
            && self.view == s.world.view
            && self.linked == s.graph.is_some()
            && self.query == query
            && self.related.as_ref() == related
    }

    fn update(&mut self, s: &Room, query: &str, related: Option<&String>) {
        if self.current(s, query, related) {
            return;
        }
        self.revision = s.world.revision;
        self.linked = s.graph.is_some();
        self.view.clone_from(&s.world.view);
        self.query = query.into();
        self.related = related.cloned();
        self.ids.clear();
        let layout = s.graph.as_ref().map(|g| g.borrow());
        let links = &layout.as_deref().unwrap_or(&s.world).entities;
        let outgoing: HashSet<_> = related
            .and_then(|id| links.get(id))
            .into_iter()
            .flat_map(|e| &e.links)
            .collect();
        let query = query.to_lowercase();
        for (id, e) in &s.world.entities {
            if let Some(key) = related
                && !outgoing.contains(id)
                && !links.get(id).is_some_and(|other| other.links.contains(key))
            {
                continue;
            }
            if query.is_empty() || contains(e, id, &query) {
                self.ids.push(id.clone());
            }
        }
    }
}

pub(super) struct Page<'a> {
    pub count: usize,
    pub index: usize,
    pub last: usize,
    pub rows: Vec<(&'a String, &'a Entity)>,
}

impl Room {
    pub(super) fn results(&self) -> Page<'_> {
        let query = self.search.text.trim();
        let related = self.world.selected.as_ref().filter(|_| self.related);
        let filtered = !query.is_empty() || related.is_some();
        let mut matches = self.matches.borrow_mut();
        let entities = &self.world.entities;
        let count = if filtered {
            matches.update(self, query, related);
            matches.ids.len()
        } else {
            entities.len()
        };
        let last = count.saturating_sub(1) / PAGE;
        let index = self.page.min(last);
        let rows = if filtered {
            matches
                .ids
                .iter()
                .skip(index * PAGE)
                .take(PAGE)
                .filter_map(|id| entities.get_key_value(id))
                .collect()
        } else {
            entities.iter().skip(index * PAGE).take(PAGE).collect()
        };
        Page {
            count,
            index,
            last,
            rows,
        }
    }
}
