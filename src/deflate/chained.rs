// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Andrew C.E. Dent <https://github.com/ace-dent>

//! Entries chained by a 64-bit fingerprint, for the plan caches.

use std::collections::HashMap;

/// Entries chained by fingerprint: each fingerprint maps to its newest entry,
/// which links to the next older entry with the same fingerprint. The
/// fingerprint only selects a chain; callers compare their full key, so a
/// collision cannot cause a false hit.
pub(crate) struct ChainedTable<T> {
    first_by_hash: HashMap<u64, usize>,
    links: Vec<Link<T>>,
}

struct Link<T> {
    next_same_hash: Option<usize>,
    entry: T,
}

impl<T> ChainedTable<T> {
    pub(crate) fn new() -> Self {
        Self {
            first_by_hash: HashMap::new(),
            links: Vec::new(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.links.len()
    }

    /// The entries with `fingerprint`, newest first.
    pub(crate) fn chain(&self, fingerprint: u64) -> impl Iterator<Item = &T> {
        let mut next = self.first_by_hash.get(&fingerprint).copied();
        std::iter::from_fn(move || {
            let link = self.links.get(next?)?;
            next = link.next_same_hash;
            Some(&link.entry)
        })
    }

    /// Reserve room for one more entry; `false` when memory is short.
    pub(crate) fn try_reserve_one(&mut self) -> bool {
        self.links.try_reserve(1).is_ok() && self.first_by_hash.try_reserve(1).is_ok()
    }

    /// Add `entry` as the newest with `fingerprint`, after
    /// [`Self::try_reserve_one`].
    pub(crate) fn push(&mut self, fingerprint: u64, entry: T) {
        let next_same_hash = self.first_by_hash.get(&fingerprint).copied();
        let index = self.links.len();
        self.links.push(Link {
            next_same_hash,
            entry,
        });
        self.first_by_hash.insert(fingerprint, index);
    }

    /// Chain the first entry, alone, under `fingerprint`, as a hash collision
    /// would.
    #[cfg(test)]
    pub(crate) fn chain_first_under(&mut self, fingerprint: u64) {
        self.first_by_hash.clear();
        self.first_by_hash.insert(fingerprint, 0);
    }

    /// The next older entry in entry `index`'s chain.
    #[cfg(test)]
    pub(crate) fn next_same_hash(&self, index: usize) -> Option<usize> {
        self.links.get(index)?.next_same_hash
    }
}
