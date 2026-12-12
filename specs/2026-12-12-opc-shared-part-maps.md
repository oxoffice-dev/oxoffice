---
date: 2026-12-12
status: accepted
scope: opc, pptx, perf
---

# Package maps shared fragment by fragment

## Context

Package clones have shared their maps since #1004 (`oxoffice_opc::Shared`), and
since #1024 each owner's relationships are shared on their own. The first write
after a clone still copied a whole map: the part map (keys and pointers), the
content type overrides (keys and values) and the pointers of the relationship
map. An allocation profile of the PowerPoint scaling calls (decks of 5 and 20
slides) gave, in bytes for each slide added:

| Copied at the first write | `Slide.reply_to_comment` | `HeaderFooter.date` |
| --- | ---: | ---: |
| part map: table and keys | 141 + 278 | 282 + 155 |
| content type overrides | 209 | - |
| relationship map pointers | - | 211 |

Sharing each entry does not reach flat: the values are already pointers or
short strings, and the tables alone cost about 400 bytes a slide.

## Decision

`OpcPackage::parts`, `OpcPackage::part_rels` and `ContentTypes::overrides` are
`oxoffice_opc::SharedMap<V>`: a map keyed by part names, split into 32
fragments by a fixed hash (FNV-1a) of the key, each one an `Arc` that a write
copies first if another clone still holds it. Cloning costs 32 pointers
whatever the size of the map. The first write after a clone copies one
fragment, about one entry in 32. It reads and writes like a
`HashMap<String, V>` (`get`, `get_mut`, `insert`, `remove`, `entry`, `iter`,
`keys`, `values`, `values_mut`, indexing). A lookup of a missing key copies
nothing. Iteration order is unspecified, as it is for a `HashMap`.

No persistent-map crate. `imbl` (MPL-2.0) would make the write O(log n). It
would also bring five new crates into the core crate (`archery`,
`imbl-sized-chunks`, `rand_xoshiro`, `wide`, `safe_arch`) and a second
`rand_core`. At the sizes of real decks and documents (up to a few thousand
parts), one fragment is a few dozen entries. Measured, the fragments bring
the targeted calls under the bound of 256 bytes a slide.

In the same pass, the other copies that each PowerPoint edit made of
deck-sized state, found in the same profile:
- the binding's carried parts: slide identifiers checked unique through a
  sorted vector rather than a set; `unchanged_slides_since` matches a slide at
  its own index before indexing every earlier slide; the "walk every part"
  answer is built only when it is the answer;
- the media store carried across a commit keeps its namers, whose occupied
  numbers clones share, rather than scanning every part name again;
- counting the relationships that reach a part (charts, fonts, pictures)
  resolves only the targets whose last segment names that part's file.

## Left

The PowerPoint calls still over the bound after this (33, listed in
`GROWING_BANDS`) pay costs outside the package maps:
- a commit that writes the presentation part again writes its slide list;
- a reread forgets, on a copy of the presentation relationships, the source
  bytes their items left, on every call, because the live package keeps them;
- an edit that adds a slide or a relationship to the presentation copies that
  owner's relationships, which list every slide.

## Follow-up: what the three costs come from

Traced after this landed: the three costs above have one cause. `add_slide`,
`add_slide_at`, `duplicate_slide` and `move_slide` change the slide list in
place and publish without a commit, so the package keeps the presentation part
and relationships of before, and a later call that stages or rereads writes
the slide list again and settles the relationships on a copy. Committing
those four calls removes it, but makes a loop that builds a deck quadratic
(1000 `add_slide` calls 5.8 times slower, review of #1038), so they stay in
place and the calls it costs form the "unwritten slide list" band.

Done here: adding a notes slide no longer serializes the presentation twice to
learn whether its notes master is listed (`CT_Presentation::notes_master_listed`),
and removing a layout skips the relationships whose last segment names another
file (`shared_parts::may_name`). Bands left in `GROWING_BANDS`, each with its
reason: slide list and slide removal, presentation part (inherent), unwritten
slide list, media store (`MediaStore` copied whole on an insert, built again
after a commit that adds or removes media) and import (the presentation
relationships written and read whole).
