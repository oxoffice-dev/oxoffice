//! The by-value size of the facade type stays small.

/// A debug build (the CI `scaling` profile runs the workspace crates at
/// opt-level 0) gives every by-value temporary of the type its own stack
/// slot, and a Windows main thread has about 1 to 2 MB of stack: an inline
/// layout engine or undo record made one function's frame exceed 340 KB and
/// overflowed it. Box a large field rather than raising this bound.
#[test]
fn presentation_stays_small_on_the_stack() {
    let size = std::mem::size_of::<oxoffice_pptx::Presentation>();
    assert!(
        size <= 6144,
        "oxoffice_pptx::Presentation is {size} bytes (measured 2856): box the large field, \
         because stack frames at opt-level 0 and on Windows hold one copy per temporary"
    );
}
