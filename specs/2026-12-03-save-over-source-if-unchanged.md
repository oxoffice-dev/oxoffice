---
date: 2026-12-03
status: accepted
scope: docx, pptx, xlsx, python
---

# A save over the source refuses a file that changed since the open

## Context

A document opened from a file remembers it, and `save` refuses to write over
it unless `SaveOptions::overwrite_source` (Python `overwrite_source=True`)
says so. Agents edit workbooks kept in a synced Google Drive folder, where
Google Sheets re-saves the same file in place several times a day. An agent
opens a workbook, edits it and saves over the source with
`overwrite_source=True`: when someone else saved the file in between, that
change is lost without a word. Each agent wrapped its writes in a script that
fingerprints the file.

## Decision

- When a document opened from a file is saved over that same file with
  `overwrite_source`, the save first checks that the file at the path still
  holds the bytes the document was opened from. If not it writes nothing and
  fails with a new error: Rust `Error::SourceChanged { path }` in each of
  `oxoffice-docx`, `oxoffice-pptx` and `oxoffice-xlsx`; Python
  `PackageError`, the class `OverwritesSource` already maps to. The message
  says the file changed since it was opened, and to open it again and redo
  the edits.
- **On by default, no flag and no opt-out.** An opt-in flag is the one an
  agent forgets, and nobody wants a silent lost update. This is a behaviour
  change of 0.x minor scope: a save with `overwrite_source` that used to
  succeed over a file someone else had changed now fails. Rust callers that
  match `Error` exhaustively gain a variant (the enums are not
  `#[non_exhaustive]`).
- The fingerprint is the SHA-256 of the raw file bytes as read at open: the
  ZIP, or the encrypted container of a password-protected file. The check
  hashes the file at the path at save time. It is by content, not by
  modification time or inode: a sync client that touches the time, or
  rewrites the same bytes, or replaces the file by a rename that leaves the
  same bytes, saves; a file replaced with other content is refused.
- The check covers every save that honours `overwrite_source`:
  `save` / `save_with_options` and `save_encrypted` /
  `save_encrypted_with_options` of the three formats (Python `save` and
  `save_encrypted`). The docx Flat OPC opener records its source the same way.
- After a successful save to the source path the fingerprint becomes the
  bytes just written, so a second save over the source in the same session
  passes. The fingerprint sits behind a `Mutex` (`oxoffice_opc::OpenedSource`),
  as `save` takes `&self` in xlsx and pptx; the types stay `Send` and `Sync`.
  A clone of a document carries a copy of the fingerprint: once the clone has
  saved over the source, the original's next save over it is refused, as the
  file did change.
- The source deleted since the open: the path is no longer the source, the
  save writes as it does today, there is nothing to lose. The file written
  is the source again afterwards and its bytes become the fingerprint. A
  document opened from bytes or made new has no source and no check.
- The hash is computed once, over the bytes the parser reads: docx and pptx
  now read the file into memory once (as xlsx already did) instead of
  streaming it, so the digest is of the bytes parsed, not of a second read.
  A second read would also leave a window in which the parsed and the hashed
  bytes differ.

## Not covered

- **The window between the check and the rename.** The save hashes the file,
  then stages and renames over it; a writer that lands in between is still
  lost. Closing it needs a lock the synced-folder clients do not honour, so
  it is documented, not attempted.
- `save_as_package_class` / `save_as_show` (docx, pptx) do not honour
  `overwrite_source` and add no refusal: they write wherever they are told,
  the source included, as before. When they write the source, they record
  the bytes written, so a following checked save does not refuse a file this
  document wrote. The other exports (`save_odt`, `save_rtf`, ...) and PDF
  output are untouched and record nothing.
- The CLI never writes over its input (`-o` is never the input), so no
  command changes: Rule 3 asks for the CLI where it makes sense, and here it
  does not.

## Compatibility

Behaviour: see above. API: a new `Error` variant in three crates; a new
public type `oxoffice_opc::OpenedSource` and two constructors,
`OpcPackage::open_tracked` and `open_encrypted_tracked`, which return the
package and the source. `Document::source_path` and its siblings were private
fields; nothing outside the crates used them.

## Plan

One pull request: the type in `oxoffice-opc`, the check and the record in the
three facades, the Python mapping, docs and stubs, one table-driven Rust test
per format (unchanged, other content, same bytes, replaced by a rename,
deleted, then a second save), a check on the encrypted saves, and one
parametrised Python test over the three formats.

## Links

- The pull request that ships this spec.
