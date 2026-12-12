//! A map from part names that clones share fragment by fragment.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
use std::ops::Index;
use std::sync::Arc;

/// The number of fragments: a write after a clone copies one of them, about
/// one entry in this many.
const FRAGMENTS: usize = 32;

/// A map keyed by part names whose entries sit in fragments that clones
/// share and that a write copies first, if another clone still holds it.
///
/// Cloning the map costs a pointer per fragment whatever the number of
/// entries, and the first write after a clone copies the one fragment it
/// writes, so its cost follows the map's size divided by the number of
/// fragments, not the map's size: in a package of a few thousand parts, a
/// write copies a few dozen entries. A fragment is chosen by a fixed hash of
/// the key, so the same keys fall in the same fragments in every clone and
/// every run. It reads and writes like a `HashMap<String, V>`; its order of
/// iteration is unspecified, like that of a `HashMap`.
pub struct SharedMap<V> {
    fragments: [Option<Arc<HashMap<String, V>>>; FRAGMENTS],
}

/// The fragment of `key`: FNV-1a over its bytes, the same in every run.
fn fragment_of(key: &str) -> usize {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in key.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    (hash ^ (hash >> 16)) as usize % FRAGMENTS
}

impl<V> SharedMap<V> {
    /// An empty map, which allocates nothing.
    pub fn new() -> Self {
        Self {
            fragments: std::array::from_fn(|_| None),
        }
    }

    pub fn len(&self) -> usize {
        self.fragments.iter().flatten().map(|map| map.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.fragments.iter().flatten().all(|map| map.is_empty())
    }

    pub fn get(&self, key: &str) -> Option<&V> {
        self.fragments[fragment_of(key)].as_ref()?.get(key)
    }

    pub fn get_key_value(&self, key: &str) -> Option<(&String, &V)> {
        self.fragments[fragment_of(key)]
            .as_ref()?
            .get_key_value(key)
    }

    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &V)> + Clone + '_ {
        self.fragments.iter().flatten().flat_map(|map| map.iter())
    }

    pub fn keys(&self) -> impl Iterator<Item = &String> + Clone + '_ {
        self.iter().map(|(key, _)| key)
    }

    pub fn values(&self) -> impl Iterator<Item = &V> + Clone + '_ {
        self.iter().map(|(_, value)| value)
    }

    /// Whether `self` and `other` share every fragment: then they are equal
    /// without comparing their entries.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        self.fragments
            .iter()
            .zip(&other.fragments)
            .all(|pair| match pair {
                (Some(left), Some(right)) => Arc::ptr_eq(left, right),
                (None, None) => true,
                _ => false,
            })
    }
}

impl<V: Clone> SharedMap<V> {
    /// The fragment of `key`, copied first if another clone still holds it.
    fn fragment_mut(&mut self, key: &str) -> &mut HashMap<String, V> {
        Arc::make_mut(self.fragments[fragment_of(key)].get_or_insert_default())
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        // A read first, so that a missing key copies no fragment.
        if !self.contains_key(key) {
            return None;
        }
        self.fragment_mut(key).get_mut(key)
    }

    pub fn insert(&mut self, key: String, value: V) -> Option<V> {
        self.fragment_mut(&key).insert(key, value)
    }

    pub fn remove(&mut self, key: &str) -> Option<V> {
        if !self.contains_key(key) {
            return None;
        }
        self.fragment_mut(key).remove(key)
    }

    pub fn entry(&mut self, key: String) -> Entry<'_, String, V> {
        self.fragment_mut(&key).entry(key)
    }

    /// Every value for a write: this copies every fragment another clone
    /// still holds.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> + '_ {
        self.iter_mut().map(|(_, value)| value)
    }

    /// Every entry for a write: this copies every fragment another clone
    /// still holds.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&String, &mut V)> + '_ {
        self.fragments
            .iter_mut()
            .flatten()
            .flat_map(|map| Arc::make_mut(map).iter_mut())
    }
}

impl<V> Default for SharedMap<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> Clone for SharedMap<V> {
    fn clone(&self) -> Self {
        Self {
            fragments: self.fragments.clone(),
        }
    }
}

impl<V: fmt::Debug> fmt::Debug for SharedMap<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<V: PartialEq> PartialEq for SharedMap<V> {
    fn eq(&self, other: &Self) -> bool {
        self.fragments
            .iter()
            .zip(&other.fragments)
            .all(|pair| match pair {
                (Some(left), Some(right)) => Arc::ptr_eq(left, right) || left == right,
                (Some(map), None) | (None, Some(map)) => map.is_empty(),
                (None, None) => true,
            })
    }
}

impl<V: Eq> Eq for SharedMap<V> {}

impl<V> Index<&str> for SharedMap<V> {
    type Output = V;
    fn index(&self, key: &str) -> &V {
        self.get(key).expect("no entry for this key")
    }
}

impl<V> Index<&String> for SharedMap<V> {
    type Output = V;
    fn index(&self, key: &String) -> &V {
        &self[key.as_str()]
    }
}

impl<V: Clone> FromIterator<(String, V)> for SharedMap<V> {
    fn from_iter<I: IntoIterator<Item = (String, V)>>(entries: I) -> Self {
        let mut map = Self::new();
        map.extend(entries);
        map
    }
}

impl<V: Clone> Extend<(String, V)> for SharedMap<V> {
    fn extend<I: IntoIterator<Item = (String, V)>>(&mut self, entries: I) {
        for (key, value) in entries {
            self.insert(key, value);
        }
    }
}

impl<V: Clone> From<HashMap<String, V>> for SharedMap<V> {
    fn from(map: HashMap<String, V>) -> Self {
        map.into_iter().collect()
    }
}

impl<'a, V> IntoIterator for &'a SharedMap<V> {
    type Item = (&'a String, &'a V);
    type IntoIter = Box<dyn Iterator<Item = (&'a String, &'a V)> + 'a>;
    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.iter())
    }
}

impl<V: Clone> IntoIterator for SharedMap<V> {
    type Item = (String, V);
    type IntoIter = std::iter::FlatMap<
        std::iter::Flatten<std::array::IntoIter<Option<Arc<HashMap<String, V>>>, FRAGMENTS>>,
        std::collections::hash_map::IntoIter<String, V>,
        fn(Arc<HashMap<String, V>>) -> std::collections::hash_map::IntoIter<String, V>,
    >;
    fn into_iter(self) -> Self::IntoIter {
        self.fragments
            .into_iter()
            .flatten()
            .flat_map(|map| Arc::unwrap_or_clone(map).into_iter())
    }
}

#[cfg(test)]
mod tests {
    use super::SharedMap;

    #[test]
    fn a_write_after_a_clone_copies_one_fragment_and_leaves_the_clone_unchanged() {
        let mut map = (0..200)
            .map(|index| (format!("/part{index}.xml"), index))
            .collect::<SharedMap<_>>();
        let clone = map.clone();
        assert!(map.ptr_eq(&clone));
        *map.get_mut("/part7.xml").unwrap() = -1;
        map.insert("/new.xml".to_owned(), 1000);
        map.remove("/part9.xml");
        let shared = map
            .fragments
            .iter()
            .zip(&clone.fragments)
            .filter(|(left, right)| match (left, right) {
                (Some(left), Some(right)) => std::sync::Arc::ptr_eq(left, right),
                _ => false,
            })
            .count();
        assert!(shared >= super::FRAGMENTS - 3, "{shared} fragments shared");
        assert_eq!((map.len(), clone.len()), (200, 200));
        assert_eq!((map["/part7.xml"], clone["/part7.xml"]), (-1, 7));
        assert_eq!(
            (map.get("/part9.xml"), clone.get("/part9.xml")),
            (None, Some(&9))
        );
        assert!(!clone.contains_key("/new.xml"));
        assert_ne!(map, clone);
    }

    #[test]
    fn a_missing_key_copies_nothing_and_equal_maps_compare_equal() {
        let mut map = SharedMap::from(std::collections::HashMap::from([("/a".to_owned(), 1)]));
        let clone = map.clone();
        assert_eq!(map.get_mut("/b"), None);
        assert_eq!(map.remove("/b"), None);
        assert!(map.ptr_eq(&clone));
        map.insert("/b".to_owned(), 2);
        map.remove("/b");
        assert_eq!(map, clone);
        assert_eq!(SharedMap::<i32>::new(), SharedMap::default());
    }
}
