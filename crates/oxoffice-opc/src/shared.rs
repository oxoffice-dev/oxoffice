//! A value shared between clones and copied on its first write.

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// A value that clones share and that a write copies first, if another
/// clone still holds it: cloning a package that holds its maps this way
/// costs a pointer per map whatever the number of parts, and an edit copies
/// only the maps it writes. Reads and writes go through `Deref` and
/// `DerefMut`, so the value is used as the map it holds.
pub struct Shared<T>(Arc<T>);

impl<T> Shared<T> {
    /// Holds `value`, shared by nothing yet.
    pub fn new(value: T) -> Self {
        Self(Arc::new(value))
    }

    /// Whether `self` and `other` share one value: then they are equal
    /// without comparing it.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<T: Clone> Shared<T> {
    /// The value, copied if another clone still holds it.
    pub fn into_inner(self) -> T {
        Arc::unwrap_or_clone(self.0)
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }
}

impl<T: Default> Default for Shared<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> From<T> for Shared<T> {
    fn from(value: T) -> Self {
        Self::new(value)
    }
}

impl<T: fmt::Debug> fmt::Debug for Shared<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl<T: PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        self.ptr_eq(other) || *self.0 == *other.0
    }
}

impl<T: Eq> Eq for Shared<T> {}

impl<T: Clone + IntoIterator> IntoIterator for Shared<T> {
    type Item = T::Item;
    type IntoIter = T::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        self.into_inner().into_iter()
    }
}

impl<'a, T> IntoIterator for &'a Shared<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        (&*self.0).into_iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut Shared<T>
where
    &'a mut T: IntoIterator,
{
    type Item = <&'a mut T as IntoIterator>::Item;
    type IntoIter = <&'a mut T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        Arc::make_mut(&mut self.0).into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::Shared;

    #[test]
    fn a_write_copies_a_shared_value_and_leaves_the_other_clone_unchanged() {
        let mut first = Shared::new(vec![1, 2]);
        let second = first.clone();
        assert!(first.ptr_eq(&second));
        first.push(3);
        assert!(!first.ptr_eq(&second));
        assert_eq!((&*first, &*second), (&vec![1, 2, 3], &vec![1, 2]));
    }

    #[test]
    fn a_relationship_write_after_a_clone_copies_only_the_owner_it_writes() {
        let mut package = crate::OpcPackage::new();
        for owner in ["/written.xml", "/kept.xml"] {
            package.set_part(owner, b"<a/>".to_vec());
            package
                .get_or_create_part_rels(owner)
                .add("http://example.com/rel", "target.xml");
        }
        let clone = package.clone();
        package
            .get_part_rels_mut("/written.xml")
            .unwrap()
            .add("http://example.com/rel", "other.xml");
        let shared = |owner: &str| package.part_rels[owner].ptr_eq(&clone.part_rels[owner]);
        assert!(shared("/kept.xml"));
        assert!(!shared("/written.xml"));
        assert_eq!(clone.get_part_rels("/written.xml").unwrap().items.len(), 1);
        assert_eq!(
            package.get_part_rels("/written.xml").unwrap().items.len(),
            2
        );
    }
}
