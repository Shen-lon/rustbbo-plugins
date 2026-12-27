//! Immutable public furniture hints. Product checks still use the hotel response.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};

// Build one index of borrowed slices per plugin instance. Keep the table in
// the original TSV so extending it does not require regenerating Rust code.
fn rows() -> &'static [(&'static str, &'static str)] {
    static TABLE: OnceLock<Vec<(&str, &str)>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut rows: Vec<_> = include_str!("../warehouse.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
        if !rows.is_sorted_by_key(|row| row.0) {
            rows.sort_unstable_by_key(|row| row.0);
        }
        rows
    })
}

// The SDK exposes a class code, but no numeric floor type. Take only the
// code, floor type and BC offer hint from public furnidata. A BC offer ID
// can belong to multiple classes. The live floor product disambiguates it.
#[derive(Default)]
pub(super) struct Lookup {
    pub(super) by_type: BTreeMap<i32, (&'static str, i32)>,
    pub(super) mapped: BTreeSet<&'static str>,
    pub(super) hints: BTreeSet<i32>,
}

impl Lookup {
    pub(super) fn for_classes(wanted: &BTreeSet<String>) -> Self {
        let mut table = Self::default();
        let rows = rows();
        for class in wanted {
            let Ok(index) = rows.binary_search_by_key(&class.as_str(), |row| row.0) else {
                continue;
            };
            let (code, numbers) = rows[index];
            let Some((kind, offer)) = numbers.split_once('\t') else {
                continue;
            };
            let (Ok(kind), Ok(offer)) = (kind.parse(), offer.parse()) else {
                continue;
            };
            table.by_type.insert(kind, (code, offer));
            table.mapped.insert(code);
            table.hints.insert(offer);
        }
        table
    }
}
