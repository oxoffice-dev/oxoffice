//! The report of `validate --fix`, shared by the formats: what a closed list
//! of rewrites fixed in a stored package, and what `validate` still reports
//! on the file it wrote.

use std::fmt;

/// What `validate --fix` did: the faults it rewrote, then every issue
/// `validate` reports on the written file, each with why it was left.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FixReport {
    /// The faults fixed, in the order of the parts and of the places in them.
    pub fixed: Vec<FixedIssue>,
    /// Exactly the issues `validate` reports on the written file, in its
    /// order.
    pub left: Vec<LeftIssue>,
}

impl FixReport {
    /// Whether nothing is left: `validate` passes the written file.
    pub fn valid(&self) -> bool {
        self.left.is_empty()
    }
}

/// One fault a rewrite of the closed list fixed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FixedIssue {
    /// The kind `validate` gives the fault, such as `repeated_xml_child`.
    pub kind: String,
    /// The rewrite that fixed it, such as `drop_identical_copy`.
    pub rewrite: &'static str,
    /// The part the fault was in, such as `/ppt/slides/slide1.xml`.
    pub part: String,
    /// The place `validate` printed for the fault, in the input.
    pub path: String,
    /// What the rewrite did, one sentence.
    pub message: String,
}

/// One issue `validate` reports on the written file, and why no rewrite of
/// the closed list fixed it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeftIssue {
    /// The kind `validate` gives the issue.
    pub kind: String,
    /// The line `validate` prints for it on the written file.
    pub message: String,
    /// Why it was left, one clause.
    pub reason: String,
}

/// `Fixed <part> <path>: <message>`.
impl fmt::Display for FixedIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fixed {} {}: {}", self.part, self.path, self.message)
    }
}

/// `Left <validate line> (<reason>)`.
impl fmt::Display for LeftIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Left {} ({})", self.message, self.reason)
    }
}

/// One line per fixed issue, then one per left issue.
impl fmt::Display for FixReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lines = self
            .fixed
            .iter()
            .map(ToString::to_string)
            .chain(self.left.iter().map(ToString::to_string))
            .collect::<Vec<_>>();
        f.write_str(&lines.join("\n"))
    }
}
