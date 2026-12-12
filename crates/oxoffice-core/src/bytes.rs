//! Searches in byte slices that stay fast on a part of many megabytes:
//! `haystack.windows(n).any(..)` compares every position one by one, and an
//! XML part is searched for a name before almost every read of it.

/// The position of the first `needle` in `haystack`.
#[must_use]
pub fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    memchr::memmem::find(haystack, needle)
}

/// Whether `haystack` holds `needle`.
#[must_use]
pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    find(haystack, needle).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_a_window_scan_finds() {
        let haystack = b"<w:p><w:fldChar/></w:p> fldSimple";
        for needle in [
            &b"fldChar"[..],
            b"fldSimple",
            b"<w:p>",
            b"",
            b"absent",
            b"p> fldSimpleX",
        ] {
            assert_eq!(
                find(haystack, needle),
                if needle.is_empty() {
                    Some(0)
                } else {
                    haystack
                        .windows(needle.len())
                        .position(|window| window == needle)
                },
                "{needle:?}"
            );
            assert_eq!(contains(haystack, needle), find(haystack, needle).is_some());
        }
        assert!(!contains(b"", b"x"));
    }
}
