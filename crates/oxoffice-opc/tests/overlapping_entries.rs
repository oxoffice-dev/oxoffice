//! A ZIP whose entries share stored bytes (a ZIP bomb reads one small kernel
//! as many large entries) is refused from the central directory, before any
//! entry is inflated.

use std::io::{Cursor, Write};

use oxoffice_opc::{OpcError, OpcPackage, PackageReadLimits};

const TYPES: &[u8] = br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="bin" ContentType="application/octet-stream"/></Types>"#;

/// A package of the types part and three stored entries, `c.bin` (small),
/// `a.bin` and `b.bin`.
fn package_bytes() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::DEFAULT.compression_method(zip::CompressionMethod::Stored);
    for (name, data) in [
        ("[Content_Types].xml", TYPES),
        ("c.bin", &[3_u8; 10][..]),
        ("a.bin", &[1_u8; 200][..]),
        ("b.bin", &[2_u8; 200][..]),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// The package with the local header offset of `b.bin`, in the central
/// directory, moved to `offset` (into the data of `a.bin`).
fn with_b_starting_inside_a(mut bytes: Vec<u8>) -> Vec<u8> {
    let name_at = bytes
        .windows(5)
        .rposition(|window| window == b"b.bin")
        .unwrap();
    // The central directory header is 46 bytes before its name; the local
    // header offset is its last four fixed bytes (offset 42).
    let offset_at = name_at - 46 + 42;
    let a_header = bytes
        .windows(5)
        .position(|window| window == b"a.bin")
        .unwrap()
        - 30;
    let inside = (a_header + 40) as u32;
    bytes[offset_at..offset_at + 4].copy_from_slice(&inside.to_le_bytes());
    bytes
}

#[test]
fn entries_that_overlap_are_refused_before_inflating() {
    let honest = package_bytes();
    OpcPackage::from_reader(Cursor::new(&honest)).expect("the honest package opens");
    let error = OpcPackage::from_reader(Cursor::new(with_b_starting_inside_a(honest)))
        .expect_err("overlapping entries are refused");
    assert!(error.to_string().contains("ZIP entries overlap"), "{error}");
}

/// The package with the bytes of `c.bin`, the first entry a reader inflates
/// after the types part, damaged: reading it fails its checksum.
fn with_c_damaged(mut bytes: Vec<u8>) -> Vec<u8> {
    let at = bytes
        .windows(10)
        .position(|window| window == [3_u8; 10])
        .unwrap();
    bytes[at] = 4;
    bytes
}

/// A refusal that comes from the central directory is reached before `c.bin`
/// is read: were the entries inflated first, the damaged one would fail with
/// a checksum error instead.
fn refused_with(limits: PackageReadLimits) -> OpcError {
    OpcPackage::from_reader_with_limits(Cursor::new(with_c_damaged(package_bytes())), limits)
        .expect_err("the declared sizes pass a limit")
}

#[test]
fn declared_sizes_over_the_total_limit_are_refused_before_inflating() {
    let error = refused_with(PackageReadLimits {
        max_total_uncompressed_bytes: 300,
        ..PackageReadLimits::UNBOUNDED
    });
    assert!(
        matches!(
            error,
            OpcError::PackageLimitExceeded {
                kind: "total uncompressed size",
                limit: 300
            }
        ),
        "{error}"
    );
}

#[test]
fn a_declared_part_size_over_the_limit_is_refused_before_inflating() {
    let error = refused_with(PackageReadLimits {
        max_part_uncompressed_bytes: 190,
        ..PackageReadLimits::UNBOUNDED
    });
    assert!(
        matches!(
            error,
            OpcError::PackageLimitExceeded {
                kind: "part size",
                limit: 190
            }
        ),
        "{error}"
    );
}
