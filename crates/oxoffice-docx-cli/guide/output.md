# JSON output of oxoffice docx

The keys and types each Word command's `--json` prints, from a run on the sample files of this guide: a flat path (`items[].text`; `[]` is each element of a list), then its type. `{key}` stands for a key that is data (a story kind, a style), not a name of the record. `null` alone is a key that had no value in the run, and `list (empty on the sample files)` a list whose items the run did not show. `schema` is the version of the record. `oxoffice docx guide output text` prints one command.

## verify-signatures

`oxoffice docx verify-signatures report.docx --json`

- `schema`: integer
- `signatures`: list (empty on the sample files)
- `status`: string

## font list

`oxoffice docx font list report.docx --json`

- `fonts[].alternate_name`: null
- `fonts[].faces`: list (empty on the sample files)
- `fonts[].family`: string
- `fonts[].index`: integer
- `fonts[].name`: string
- `fonts[].pitch`: string
- `schema`: integer

## font embed

`oxoffice docx font embed report.docx --name Calibri --font Aileron-Regular.ttf --license-authorized --license-identity CC0-1.0 -o out.docx --json`

- `action`: string
- `index`: null
- `name`: string
- `output`: string
- `schema`: integer
- `scope`: string

## font remove

`oxoffice docx font embed report.docx --name Calibri --font Aileron-Regular.ttf --license-authorized --license-identity CC0-1.0 -o mid.docx && oxoffice docx font remove mid.docx --name Calibri -o out.docx --json`

- `action`: string
- `index`: null
- `kind`: null
- `name`: string
- `output`: string
- `removed`: boolean
- `schema`: integer
- `scope`: string

## font settings

`oxoffice docx font settings report.docx --json`

- `output`: null
- `schema`: integer
- `scope`: string
- `settings.embed_system_fonts`: null
- `settings.embed_true_type_fonts`: null
- `settings.save_subset_fonts`: null

## inspect

`oxoffice docx inspect report.docx --json`

- `character_count`: integer
- `character_include_spaces`: boolean
- `content_elements`: integer
- `count_scope`: string
- `diagnostics`: list of string
- `file`: string
- `metadata.author`: string
- `metadata.keywords`: null
- `metadata.subject`: null
- `metadata.title`: string
- `page_count`: integer
- `page_count_source`: string
- `paragraphs`: integer
- `pictures[].anchored`: boolean
- `pictures[].content_type`: string
- `pictures[].decorative`: boolean
- `pictures[].description`: string
- `pictures[].file`: null
- `pictures[].height_emu`: integer
- `pictures[].index_path`: list of integer
- `pictures[].media_part_name`: string
- `pictures[].name`: string
- `pictures[].ordinal`: integer
- `pictures[].relationship_id`: string
- `pictures[].status`: string
- `pictures[].story.kind`: string
- `pictures[].story.owner_index`: integer
- `pictures[].story.part_name`: string
- `pictures[].title`: null
- `pictures[].url`: null
- `pictures[].width_emu`: integer
- `schema`: integer
- `styles_used`: list of string
- `tables`: integer
- `word_count`: integer

## text

`oxoffice docx text report.docx --json`
`oxoffice docx text report.docx --outline --json`
`oxoffice docx text report.docx --grep Riverton --json`

- `left_out`: list (empty on the sample files)
- `paragraphs[].body_index`: integer
- `paragraphs[].numbering`: object | null
- `paragraphs[].numbering.level`: integer
- `paragraphs[].numbering.num_id`: integer
- `paragraphs[].path[].index`: integer
- `paragraphs[].path[].kind`: string
- `paragraphs[].runs[].formatting`: object | null
- `paragraphs[].runs[].formatting.bold`: boolean | null
- `paragraphs[].runs[].formatting.color`: string | null
- `paragraphs[].runs[].formatting.font`: null
- `paragraphs[].runs[].formatting.highlight`: null
- `paragraphs[].runs[].formatting.italic`: boolean | null
- `paragraphs[].runs[].formatting.language`: null
- `paragraphs[].runs[].formatting.size_points`: number | null
- `paragraphs[].runs[].formatting.strike`: null
- `paragraphs[].runs[].formatting.style`: string | null
- `paragraphs[].runs[].formatting.underline`: null
- `paragraphs[].runs[].index`: integer
- `paragraphs[].runs[].text`: string
- `paragraphs[].style`: string | null
- `paragraphs[].text`: string
- `revision_view`: string
- `schema`: integer
- `scope`: string
- `stories[].items[].index_path`: list of integer
- `stories[].items[].kind`: string
- `stories[].items[].style`: string
- `stories[].items[].text`: string
- `stories[].kind`: string
- `stories[].owner_index`: integer
- `stories[].part_name`: string
- `headings[].body_index`: integer
- `headings[].displayed_page`: integer
- `headings[].level`: integer
- `headings[].page`: integer
- `headings[].style`: string
- `headings[].text`: string
- `page_source`: string
- `selection.matches`: list of integer
- `selection.range`: list of integer
- `selection.section`: null
- `selection.shown[]`: list of integer

## count

`oxoffice docx count report.docx bridge --json`

- `counts.{key}`: integer
- `outside_comments`: integer
- `revision_view`: string
- `schema`: integer
- `text`: string
- `total`: integer

## layout

`oxoffice docx layout report.docx --json`
`oxoffice docx layout report.docx --find Riverton --json`

- `body_items[].body_index`: integer
- `body_items[].fragments[].displayed_page`: integer
- `body_items[].fragments[].height`: number
- `body_items[].fragments[].physical_page`: integer
- `body_items[].fragments[].width`: number
- `body_items[].fragments[].x`: number
- `body_items[].fragments[].y`: number
- `body_items[].kind`: string
- `body_items[].path`: list (empty on the sample files)
- `body_items[].text`: string
- `page_count`: integer
- `revision_view`: string
- `schema`: integer
- `scope`: string
- `units`: string

## convert

`oxoffice docx convert report.docx --to md -o out.md --json`

- `diagnostics`: list (empty on the sample files)
- `file`: string
- `format`: string
- `outputs[].bytes`: integer
- `outputs[].path`: string
- `schema`: integer

## diff

`oxoffice docx replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 -o mid.docx && oxoffice docx diff report.docx mid.docx --json`

- `added`: integer
- `changed`: integer
- `differences[].change`: string
- `differences[].location_a`: string
- `differences[].location_b`: string
- `differences[].story`: string
- `differences[].text_a`: string
- `differences[].text_b`: string
- `file_a`: string
- `file_b`: string
- `not_compared`: list (empty on the sample files)
- `removed`: integer
- `revision_view`: string
- `schema`: integer
- `scope`: string

## replace

`oxoffice docx replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 -o out.docx --json`

- `left`: list (empty on the sample files)
- `mode`: string
- `operation`: string
- `output`: string
- `pairs[].count`: integer
- `pairs[].expected`: integer
- `pairs[].index`: integer
- `pairs[].placeholder`: string
- `pairs[].value`: string
- `schema`: integer
- `total_count`: integer

## validate

`oxoffice docx validate report.docx --json`

- `errors`: list (empty on the sample files)
- `file`: string
- `schema`: integer
- `valid`: boolean
- `warnings`: list (empty on the sample files)

## render

`oxoffice docx render report.docx -o outdir --pages 1 --json`

- `diagnostics`: list of string
- `dpi`: number
- `file`: string
- `format`: string
- `outputs[].bytes`: integer
- `outputs[].pages`: list of integer
- `outputs[].path`: string
- `schema`: integer

## comment list

`oxoffice docx comment add report.docx --anchor Riverton --author Ada --text 'Check the name.' -o mid.docx && oxoffice docx comment list mid.docx --json`

- `comments[].anchor.end.direct_body_index`: integer
- `comments[].anchor.end.index_path`: list of integer
- `comments[].anchor.end.item_kind`: string
- `comments[].anchor.end.owner_index`: integer
- `comments[].anchor.end.part_name`: string
- `comments[].anchor.end.run_index`: integer
- `comments[].anchor.end.story_kind`: string
- `comments[].anchor.start.direct_body_index`: integer
- `comments[].anchor.start.index_path`: list of integer
- `comments[].anchor.start.item_kind`: string
- `comments[].anchor.start.owner_index`: integer
- `comments[].anchor.start.part_name`: string
- `comments[].anchor.start.run_index`: integer
- `comments[].anchor.start.story_kind`: string
- `comments[].anchor_issue`: null
- `comments[].anchor_text`: string
- `comments[].author`: string
- `comments[].date`: string
- `comments[].date_utc`: string
- `comments[].durable_id`: string
- `comments[].id`: integer
- `comments[].initials`: null
- `comments[].parent_id`: null
- `comments[].resolved`: boolean
- `comments[].text`: string
- `schema`: integer
- `scope`: string

## comment add

`oxoffice docx comment add report.docx --anchor Riverton --author Ada --text 'Check the name.' -o out.docx --json`

- `action`: string
- `comment_id`: integer
- `output`: string
- `schema`: integer
- `scope`: string

## comment move

`oxoffice docx comment add report.docx --anchor Riverton --author Ada --text 'Check the name.' -o mid.docx && oxoffice docx comment move mid.docx 0 --text Summary -o out.docx --json`

- `action`: string
- `comment_id`: integer
- `output`: string
- `schema`: integer
- `scope`: string

## comment reply

`oxoffice docx comment add report.docx --anchor Riverton --author Ada --text 'Check the name.' -o mid.docx && oxoffice docx comment reply mid.docx --id 0 --author Grace --text 'Done.' -o out.docx --json`

- `action`: string
- `comment_id`: integer
- `output`: string
- `parent_id`: integer
- `schema`: integer
- `scope`: string

## comment resolve

`oxoffice docx comment add report.docx --anchor Riverton --author Ada --text 'Check the name.' -o mid.docx && oxoffice docx comment resolve mid.docx --id 0 -o out.docx --json`

- `action`: string
- `comment_id`: integer
- `output`: string
- `schema`: integer
- `scope`: string

## comment remove

`oxoffice docx comment add report.docx --anchor Riverton --author Ada --text 'Check the name.' -o mid.docx && oxoffice docx comment remove mid.docx --id 0 -o out.docx --json`

- `action`: string
- `comment_id`: integer
- `output`: string
- `schema`: integer
- `scope`: string

## revision list

`oxoffice docx replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 --track-author Ada -o mid.docx && oxoffice docx revision list mid.docx --json`

- `revisions[].author`: string
- `revisions[].id`: integer
- `revisions[].kind`: string
- `revisions[].story.kind`: string
- `revisions[].story.owner_index`: integer
- `revisions[].story.part_name`: string
- `revisions[].text`: string
- `revisions[].timestamp`: string
- `schema`: integer
- `scope`: string

## revision accept

`oxoffice docx replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 --track-author Ada -o mid.docx && oxoffice docx revision accept mid.docx -o out.docx --json`

- `action`: string
- `output`: string
- `resolved`: integer
- `schema`: integer
- `scope`: string
- `selector.kind`: string

## revision reject

`oxoffice docx replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 --track-author Ada -o mid.docx && oxoffice docx revision reject mid.docx -o out.docx --json`

- `action`: string
- `output`: string
- `resolved`: integer
- `schema`: integer
- `scope`: string
- `selector.kind`: string

## compare

`oxoffice docx replace report.docx -p 'Issue B' -v 'Issue C' --expect 2 -o mid.docx && oxoffice docx compare report.docx mid.docx --author Ada --timestamp 2026-01-01T00:00:00Z -o out.docx --json`

- `diagnostics`: list (empty on the sample files)
- `main_story_revisions`: integer
- `options.accept_existing`: boolean
- `options.granularity`: string
- `options.ignore_comments`: boolean
- `options.ignore_fields`: boolean
- `options.ignore_formatting`: boolean
- `options.ignore_whitespace`: boolean
- `options.ignored_stories`: list (empty on the sample files)
- `output`: string
- `revisions`: integer
- `schema`: integer
- `scope`: string
- `stories[].kind`: string
- `stories[].owner_index`: integer
- `stories[].part_name`: string
- `stories[].revisions`: integer

## toc rebuild

`oxoffice docx toc rebuild report.docx -o out.docx --json`

- `bookmark_count`: integer
- `diagnostic_count`: integer
- `entry_count`: integer
- `output`: string
- `schema`: integer
- `scope`: string

## bibliography sources

`oxoffice docx bibliography add-source report.docx --source source.json -o mid.docx && oxoffice docx bibliography sources mid.docx --json`

- `schema`: integer
- `sources[].diagnostics`: list (empty on the sample files)
- `sources[].guid`: string
- `sources[].source.contributors[].people[].first`: list of string
- `sources[].source.contributors[].people[].last`: list of string
- `sources[].source.contributors[].people[].middle`: list (empty on the sample files)
- `sources[].source.contributors[].role`: string
- `sources[].source.fields[]`: list of string
- `sources[].source.guid`: string
- `sources[].source.kind`: string
- `sources[].source.locale`: null
- `sources[].source.tag`: string
- `sources[].source_type`: string
- `sources[].tag`: string

## bibliography add-source

`oxoffice docx bibliography add-source report.docx --source source.json -o out.docx --json`

- `action`: string
- `output`: string
- `schema`: integer
- `scope`: string
- `sources[].guid`: string
- `sources[].tag`: string

## bibliography replace-source

`oxoffice docx bibliography add-source report.docx --source source.json -o mid.docx && oxoffice docx bibliography replace-source mid.docx --source source.json -o out.docx --json`

- `action`: string
- `output`: string
- `schema`: integer
- `scope`: string
- `sources[].guid`: string
- `sources[].tag`: string

## bibliography remove-source

`oxoffice docx bibliography add-source report.docx --source source.json -o mid.docx && oxoffice docx bibliography remove-source mid.docx Curie1903 -o out.docx --json`

- `action`: string
- `output`: string
- `schema`: integer
- `scope`: string
- `tag`: string

## bibliography style

`oxoffice docx bibliography style report.docx --json`

- `schema`: integer
- `style`: null

## bibliography set-style

`oxoffice docx bibliography set-style report.docx --style apa6 -o out.docx --json`

- `action`: string
- `locale`: null
- `locale_filter`: null
- `output`: string
- `schema`: integer
- `scope`: string
- `style`: string
- `tags`: list (empty on the sample files)

## bibliography cite

`oxoffice docx bibliography add-source report.docx --source source.json -o mid.docx && oxoffice docx bibliography cite mid.docx --after 'Report reference' --source Curie1903 -o out.docx --json`

- `action`: string
- `after`: string
- `locale`: null
- `occurrence`: integer
- `output`: string
- `schema`: integer
- `scope`: string
- `sources[].pages`: null
- `sources[].prefix`: null
- `sources[].suffix`: null
- `sources[].suppress_author`: boolean
- `sources[].suppress_title`: boolean
- `sources[].suppress_year`: boolean
- `sources[].tag`: string
- `sources[].volume`: null

## bibliography insert

`oxoffice docx bibliography add-source report.docx --source source.json -o mid.docx && oxoffice docx bibliography insert mid.docx --index 5 --style apa6 -o out.docx --json`

- `action`: string
- `index`: integer
- `locale`: null
- `locale_filter`: null
- `output`: string
- `schema`: integer
- `scope`: string
- `style`: string
- `tags`: list (empty on the sample files)

## bibliography update

`oxoffice docx bibliography add-source report.docx --source source.json -o mid.docx && oxoffice docx bibliography update mid.docx --default-locale 1033 -o out.docx --json`

- `action`: string
- `diagnostics`: list (empty on the sample files)
- `output`: string
- `rebuilt_bibliographies`: integer
- `schema`: integer
- `scope`: string
- `updated_citations`: integer

## fields list

`oxoffice docx fields list report.docx --json`

- `fields[].anchor.end.direct_body_index`: integer | null
- `fields[].anchor.end.index_path`: list of integer
- `fields[].anchor.end.item_kind`: string
- `fields[].anchor.end.owner_index`: integer
- `fields[].anchor.end.part_name`: string
- `fields[].anchor.end.run_index`: integer
- `fields[].anchor.end.story_kind`: string
- `fields[].anchor.start.direct_body_index`: integer | null
- `fields[].anchor.start.index_path`: list of integer
- `fields[].anchor.start.item_kind`: string
- `fields[].anchor.start.owner_index`: integer
- `fields[].anchor.start.part_name`: string
- `fields[].anchor.start.run_index`: integer
- `fields[].anchor.start.story_kind`: string
- `fields[].dirty`: null
- `fields[].index`: integer
- `fields[].instruction`: string
- `fields[].kind`: string
- `fields[].locked`: null
- `fields[].result`: string
- `fields[].spans_paragraphs`: boolean
- `fields[].story_kind`: string
- `schema`: integer
- `scope`: string

## fields update

`oxoffice docx fields update report.docx --now 2026-01-01T09:00:00 -o out.docx --json`

- `action`: string
- `diagnostics`: list of string
- `evaluations[].cached_result`: string
- `evaluations[].field_index`: integer
- `evaluations[].instruction`: string
- `evaluations[].outcome.kind`: string
- `layout.diagnostics`: list of string
- `layout.num_pages_fields`: integer
- `layout.page_fields`: integer
- `layout.page_reference_fields`: integer
- `layout.section_fields`: integer
- `layout.section_pages_fields`: integer
- `now`: string
- `num_pages_fields`: integer
- `ordinary_fields`: integer
- `ordinary_updated`: integer
- `output`: string
- `page_fields`: integer
- `page_reference_fields`: integer
- `saved_cache_scope`: string
- `schema`: integer
- `scope`: string
- `section_fields`: integer
- `section_pages_fields`: integer
- `total_updated`: integer

## images extract

`oxoffice docx images extract report.docx outdir --json`

- `directory`: string
- `extracted_parts`: integer
- `operation`: string
- `pictures[].anchored`: boolean
- `pictures[].content_type`: string
- `pictures[].decorative`: boolean
- `pictures[].description`: string
- `pictures[].file`: string
- `pictures[].height_emu`: integer
- `pictures[].index_path`: list of integer
- `pictures[].media_part_name`: string
- `pictures[].name`: string
- `pictures[].ordinal`: integer
- `pictures[].relationship_id`: string
- `pictures[].status`: string
- `pictures[].story.kind`: string
- `pictures[].story.owner_index`: integer
- `pictures[].story.part_name`: string
- `pictures[].title`: null
- `pictures[].url`: null
- `pictures[].width_emu`: integer
- `schema`: integer

## meta get

`oxoffice docx meta get report.docx --json`

- `core.author`: string
- `core.category`: null
- `core.content_status`: null
- `core.created`: string
- `core.description`: null
- `core.identifier`: null
- `core.keywords`: null
- `core.language`: null
- `core.last_modified_by`: string
- `core.last_printed`: null
- `core.modified`: string
- `core.revision`: string
- `core.subject`: null
- `core.title`: string
- `core.version`: null
- `custom`: list (empty on the sample files)
- `schema`: integer

## meta set

`oxoffice docx meta set report.docx --title Survey --custom Team=str:Bridges -o out.docx --json`

- `action`: string
- `core.author`: string
- `core.category`: null
- `core.content_status`: null
- `core.created`: string
- `core.description`: null
- `core.identifier`: null
- `core.keywords`: null
- `core.language`: null
- `core.last_modified_by`: string
- `core.last_printed`: null
- `core.modified`: string
- `core.revision`: string
- `core.subject`: null
- `core.title`: string
- `core.version`: null
- `custom[].fmtid`: string
- `custom[].name`: string
- `custom[].pid`: integer
- `custom[].raw_xml`: null
- `custom[].type`: string
- `custom[].value`: string
- `output`: string
- `schema`: integer
- `scope`: string

## fill

`oxoffice docx fill report.docx --tag goog_rdk_0=Hello -o out.docx --json`

- `action`: string
- `output`: string
- `schema`: integer
- `scope`: string
- `tags[].count`: integer
- `tags[].tag`: string
- `tags[].value`: string
