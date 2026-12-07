# JSON output of oxoffice pptx

The keys and types each PowerPoint command's `--json` prints, from a run on the sample files of this guide: a flat path (`items[].text`; `[]` is each element of a list), then its type. `{key}` stands for a key that is data (a story kind, a style), not a name of the record. `null` alone is a key that had no value in the run, and `list (empty on the sample files)` a list whose items the run did not show. `schema` is the version of the record. `oxoffice pptx guide output text` prints one command.

## verify-signatures

`oxoffice pptx verify-signatures deck.pptx --json`

- `schema`: integer
- `signatures`: list (empty on the sample files)
- `status`: string

## font list

`oxoffice pptx font list deck.pptx --json`

- `fonts`: list (empty on the sample files)
- `schema`: integer

## font embed

`oxoffice pptx font embed deck.pptx --name Calibri --font Aileron-Regular.ttf --license-authorized --license-identity CC0-1.0 -o out.pptx --json`

- `action`: string
- `name`: string
- `output`: string
- `schema`: integer
- `scope`: string

## font remove

`oxoffice pptx font embed deck.pptx --name Calibri --font Aileron-Regular.ttf --license-authorized --license-identity CC0-1.0 -o mid.pptx && oxoffice pptx font remove mid.pptx --name Calibri -o out.pptx --json`

- `action`: string
- `kind`: null
- `name`: string
- `output`: string
- `removed`: boolean
- `schema`: integer
- `scope`: string

## font settings

`oxoffice pptx font settings deck.pptx --json`

- `output`: null
- `schema`: integer
- `scope`: string
- `settings.embed_true_type_fonts`: null
- `settings.save_subset_fonts`: boolean

## inspect

`oxoffice pptx inspect deck.pptx --json`

- `file`: string
- `layouts`: integer
- `masters[].header_footer`: null
- `masters[].index`: integer
- `masters[].layouts[].header_footer`: null
- `masters[].layouts[].index`: integer
- `masters[].layouts[].name`: string
- `masters[].theme.colors`: object
- `masters[].theme.fonts`: object
- `masters[].theme.name`: string
- `metadata.category`: null
- `metadata.content_status`: null
- `metadata.created`: string
- `metadata.creator`: string
- `metadata.description`: null
- `metadata.identifier`: null
- `metadata.keywords`: null
- `metadata.language`: null
- `metadata.last_modified_by`: string
- `metadata.last_printed`: null
- `metadata.modified`: string
- `metadata.revision`: string
- `metadata.subject`: null
- `metadata.title`: string
- `metadata.version`: null
- `schema`: integer
- `slide_details[].hidden`: boolean
- `slide_details[].id`: integer
- `slide_details[].name`: null
- `slide_details[].shape_details[].autofit`: string | null
- `slide_details[].shape_details[].children`: list of object
- `slide_details[].shape_details[].id`: integer
- `slide_details[].shape_details[].index`: integer
- `slide_details[].shape_details[].kind`: string
- `slide_details[].shape_details[].name`: string
- `slide_details[].shape_details[].paragraphs`: list of object | null
- `slide_details[].shape_details[].placeholder`: object | null
- `slide_details[].shape_details[].position`: object | null
- `slide_details[].shape_details[].rotation_degrees`: number | null
- `slide_details[].shape_details[].size`: object | null
- `slide_details[].shape_details[].table`: object | null
- `slide_details[].shapes`: integer
- `slide_number_start`: null
- `slide_size.height_emu`: integer
- `slide_size.width_emu`: integer
- `slides`: integer

## text

`oxoffice pptx text deck.pptx --json`

- `schema`: integer
- `slides[].id`: integer
- `slides[].notes`: string
- `slides[].paragraphs[].level`: integer
- `slides[].paragraphs[].path[].index`: integer
- `slides[].paragraphs[].path[].kind`: string
- `slides[].paragraphs[].runs[].formatting`: object | null
- `slides[].paragraphs[].runs[].formatting.bold`: boolean | null
- `slides[].paragraphs[].runs[].formatting.color`: string | null
- `slides[].paragraphs[].runs[].formatting.font`: string | null
- `slides[].paragraphs[].runs[].formatting.italic`: boolean | null
- `slides[].paragraphs[].runs[].formatting.size_points`: number
- `slides[].paragraphs[].runs[].formatting.underline`: null
- `slides[].paragraphs[].runs[].index`: integer
- `slides[].paragraphs[].runs[].text`: string
- `slides[].paragraphs[].shape_id`: integer
- `slides[].paragraphs[].text`: string
- `slides[].slide`: integer

## convert

`oxoffice pptx convert deck.pptx --to md -o out.md --json`

- `assets`: list (empty on the sample files)
- `file`: string
- `format`: string
- `outputs[].bytes`: integer
- `outputs[].path`: string
- `schema`: integer

## diff

`oxoffice pptx replace deck.pptx -p Riverton -v Rivertown --expect 1 -o mid.pptx && oxoffice pptx diff deck.pptx mid.pptx --json`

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
- `schema`: integer
- `scope`: string

## replace

`oxoffice pptx replace deck.pptx -p Riverton -v Rivertown --expect 1 -o out.pptx --json`

- `action`: string
- `mode`: string
- `output`: string
- `pairs[].count`: integer
- `pairs[].expected`: integer
- `pairs[].index`: integer
- `pairs[].placeholder`: string
- `pairs[].value`: string
- `schema`: integer
- `total_count`: integer

## validate

`oxoffice pptx validate deck.pptx --json`

- `errors`: list (empty on the sample files)
- `file`: string
- `schema`: integer
- `valid`: boolean
- `warnings`: list (empty on the sample files)

## render

`oxoffice pptx render deck.pptx -o outdir --slide 1 --json`

- `diagnostics`: list (empty on the sample files)
- `dpi`: number
- `file`: string
- `format`: string
- `outputs[].bytes`: integer
- `outputs[].path`: string
- `outputs[].slides`: list of integer
- `schema`: integer

## thumbnail

`oxoffice pptx thumbnail deck.pptx -o thumb.png --json`

- `dpi`: number
- `file`: string
- `format`: string
- `outputs[].bytes`: integer
- `outputs[].path`: string
- `outputs[].slides`: list of integer
- `schema`: integer

## shapes

`oxoffice pptx shapes deck.pptx --json`

- `schema`: integer
- `slides[].id`: integer
- `slides[].shapes[].depth`: integer
- `slides[].shapes[].id`: integer
- `slides[].shapes[].kind`: string
- `slides[].shapes[].name`: string
- `slides[].shapes[].path`: list of integer
- `slides[].shapes[].position`: object | null
- `slides[].shapes[].position.left_emu`: integer
- `slides[].shapes[].position.top_emu`: integer
- `slides[].shapes[].size`: object | null
- `slides[].shapes[].size.height_emu`: integer
- `slides[].shapes[].size.width_emu`: integer
- `slides[].shapes[].text`: string | null
- `slides[].slide`: integer

## outline

`oxoffice pptx outline deck.pptx --json`

- `schema`: integer
- `slides[].id`: integer
- `slides[].items[].level`: integer
- `slides[].items[].text`: string
- `slides[].notes`: string
- `slides[].slide`: integer
- `slides[].title`: string

## footer

`oxoffice pptx footer deck.pptx --slide-number -o out.pptx --json`

- `action`: string
- `output`: string
- `schema`: integer
- `slide_number_start`: null
- `slides`: integer

## check

`oxoffice pptx check deck.pptx --target google-slides --json`

- `file`: string
- `items`: list (empty on the sample files)
- `schema`: integer
- `target`: string

## comment list

`oxoffice pptx comment add deck.pptx --slide 1 --author Ada --text 'Check the title.' --date 2026-01-01T09:00:00Z -o mid.pptx && oxoffice pptx comment list mid.pptx --json`

- `comments[].author`: string
- `comments[].date`: string
- `comments[].format`: string
- `comments[].id`: string
- `comments[].initials`: null
- `comments[].parent_id`: null
- `comments[].resolved`: boolean
- `comments[].slide`: integer
- `comments[].status`: null
- `comments[].text`: string
- `schema`: integer

## comment add

`oxoffice pptx comment add deck.pptx --slide 1 --author Ada --text 'Check the title.' --date 2026-01-01T09:00:00Z -o out.pptx --json`

- `action`: string
- `comment_id`: string
- `output`: string
- `schema`: integer
- `slide`: integer

## comment reply

`oxoffice pptx comment add deck.pptx --slide 1 --author Ada --text 'Check the title.' --date 2026-01-01T09:00:00Z -o mid.pptx && oxoffice pptx comment reply mid.pptx --id '{00000000-0000-4000-8000-000000000002}' --author Grace --text 'Done.' --date 2026-01-02T09:00:00Z -o out.pptx --json`

- `action`: string
- `comment_id`: string
- `output`: string
- `parent_id`: string
- `schema`: integer
- `slide`: integer

## comment resolve

`oxoffice pptx comment add deck.pptx --slide 1 --author Ada --text 'Check the title.' --date 2026-01-01T09:00:00Z -o mid.pptx && oxoffice pptx comment resolve mid.pptx --id '{00000000-0000-4000-8000-000000000002}' -o out.pptx --json`

- `action`: string
- `comment_id`: string
- `output`: string
- `schema`: integer
- `slide`: integer

## comment convert

`oxoffice pptx comment add deck.pptx --slide 1 --author Ada --text 'Check the title.' --date 2026-01-01T09:00:00Z -o mid.pptx && oxoffice pptx comment convert mid.pptx --classic -o out.pptx --json`

- `action`: string
- `converted[].classic_id`: string
- `converted[].id`: string
- `converted[].losses`: list (empty on the sample files)
- `converted[].parent_id`: null
- `converted[].slide`: integer
- `output`: string
- `schema`: integer

## comment remove

`oxoffice pptx comment add deck.pptx --slide 1 --author Ada --text 'Check the title.' --date 2026-01-01T09:00:00Z -o mid.pptx && oxoffice pptx comment remove mid.pptx --id '{00000000-0000-4000-8000-000000000002}' -o out.pptx --json`

- `action`: string
- `comment_id`: string
- `output`: string
- `schema`: integer
- `slide`: integer

## slide import

`oxoffice pptx slide import deck.pptx deck.pptx --slides 1 -o out.pptx --json`

- `action`: string
- `destination`: string
- `diagnostics`: list (empty on the sample files)
- `inserted_slides`: list of integer
- `output`: string
- `schema`: integer
- `selected_slides`: list of integer
- `source`: string

## slide add

`oxoffice pptx slide add deck.pptx --layout 2 -o out.pptx --json`

- `action`: string
- `layout`: integer
- `layout_name`: string
- `output`: string
- `schema`: integer
- `slide`: integer
- `slides`: integer

## slide duplicate

`oxoffice pptx slide duplicate deck.pptx 1 -o out.pptx --json`

- `action`: string
- `changed`: boolean
- `output`: string
- `schema`: integer
- `slide`: integer
- `slides`: integer

## slide remove

`oxoffice pptx slide remove deck.pptx 2 -o out.pptx --json`

- `action`: string
- `changed`: boolean
- `output`: string
- `schema`: integer
- `slide`: integer
- `slides`: integer

## slide move

`oxoffice pptx slide move deck.pptx 1 --to 2 -o out.pptx --json`

- `action`: string
- `changed`: boolean
- `output`: string
- `schema`: integer
- `slide`: integer
- `slides`: integer

## slide hide

`oxoffice pptx slide hide deck.pptx 2 -o out.pptx --json`

- `action`: string
- `changed`: boolean
- `output`: string
- `schema`: integer
- `slide`: integer
- `slides`: integer

## slide show

`oxoffice pptx slide hide deck.pptx 2 -o mid.pptx && oxoffice pptx slide show mid.pptx 2 -o out.pptx --json`

- `action`: string
- `changed`: boolean
- `output`: string
- `schema`: integer
- `slide`: integer
- `slides`: integer

## notes set

`oxoffice pptx notes set deck.pptx 1 --text 'Say hello.' -o out.pptx --json`

- `action`: string
- `character_count`: integer
- `output`: string
- `schema`: integer
- `slide`: integer

## fit

`oxoffice pptx fit deck.pptx --json`

- `bounds_units`: string
- `diagnostics`: list (empty on the sample files)
- `frames[].cell`: list of integer | null
- `frames[].changed`: boolean
- `frames[].child_path`: list of integer
- `frames[].context`: string
- `frames[].current_line_spacing_reduction`: number | null
- `frames[].diagnostics`: list (empty on the sample files)
- `frames[].measured_font_scale`: number | null
- `frames[].mode`: string
- `frames[].name`: string
- `frames[].needed_reduction`: integer | null
- `frames[].needed_scale`: integer | null
- `frames[].new_bounds_emu`: list of integer
- `frames[].old_bounds_emu`: list of integer
- `frames[].overflow`: boolean
- `frames[].owner_kind`: string
- `frames[].owner_part`: string
- `frames[].persisted_trial`: object | null
- `frames[].persisted_trial.fits`: boolean
- `frames[].persisted_trial.font_scale`: number
- `frames[].persisted_trial.line_advance_height_points`: number
- `frames[].persisted_trial.physical_height_points`: number
- `frames[].persisted_trial.usable_points.height`: number
- `frames[].persisted_trial.usable_points.width`: number
- `frames[].persisted_trial.usable_points.x`: number
- `frames[].persisted_trial.usable_points.y`: number
- `frames[].persisted_trial.width_fits`: boolean
- `frames[].point_size`: null
- `frames[].quantized_trial`: object | null
- `frames[].quantized_trial.fits`: boolean
- `frames[].quantized_trial.font_scale`: number
- `frames[].quantized_trial.line_advance_height_points`: number
- `frames[].quantized_trial.physical_height_points`: number
- `frames[].quantized_trial.usable_points.height`: number
- `frames[].quantized_trial.usable_points.width`: number
- `frames[].quantized_trial.usable_points.x`: number
- `frames[].quantized_trial.usable_points.y`: number
- `frames[].quantized_trial.width_fits`: boolean
- `frames[].reason`: null
- `frames[].shape_id`: integer
- `frames[].slide`: integer | null
- `frames[].status`: string
- `frames[].stored_font_scale`: null
- `frames[].stored_line_spacing_reduction`: null
- `measurement_units`: string
- `overflow`: boolean
- `scale_units`: string
- `schema`: integer

## meta get

`oxoffice pptx meta get deck.pptx --json`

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
- `schema`: integer

## meta set

`oxoffice pptx meta set deck.pptx --title Options -o out.pptx --json`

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
- `output`: string
- `schema`: integer
