# JSON output of oxoffice xlsx

The keys and types each Excel command's `--json` prints, from a run on the sample files of this guide: a flat path (`items[].text`; `[]` is each element of a list), then its type. `{key}` stands for a key that is data (a story kind, a style), not a name of the record. `null` alone is a key that had no value in the run, and `list (empty on the sample files)` a list whose items the run did not show. `schema` is the version of the record. `oxoffice xlsx guide output cells` prints one command.

## inspect

`oxoffice xlsx inspect budget.xlsx --json`

- `active_sheet`: string
- `app_properties.application`: string
- `app_properties.application_version`: string
- `app_properties.company`: string
- `app_properties.manager`: null
- `app_properties.template`: null
- `class`: string
- `custom_properties`: list (empty on the sample files)
- `date1904`: boolean
- `file`: string
- `metadata.category`: null
- `metadata.content_status`: null
- `metadata.created`: string
- `metadata.creator`: null
- `metadata.description`: null
- `metadata.identifier`: null
- `metadata.keywords`: null
- `metadata.language`: null
- `metadata.last_modified_by`: null
- `metadata.last_printed`: null
- `metadata.modified`: string
- `metadata.revision`: null
- `metadata.subject`: null
- `metadata.title`: string
- `metadata.version`: null
- `names`: list (empty on the sample files)
- `recalculation_needed`: boolean
- `schema`: integer
- `sheets[].kind`: string
- `sheets[].name`: string
- `sheets[].objects.conditional_formats`: list (empty on the sample files)
- `sheets[].objects.hyperlinks`: list (empty on the sample files)
- `sheets[].objects.tables`: list (empty on the sample files)
- `sheets[].objects.validations`: list (empty on the sample files)
- `sheets[].page_setup.black_and_white`: boolean
- `sheets[].page_setup.cell_comments`: string
- `sheets[].page_setup.column_breaks`: list (empty on the sample files)
- `sheets[].page_setup.copies`: integer
- `sheets[].page_setup.draft`: boolean
- `sheets[].page_setup.errors`: string
- `sheets[].page_setup.first_page_number`: integer
- `sheets[].page_setup.fit_to_height`: integer
- `sheets[].page_setup.fit_to_page`: boolean
- `sheets[].page_setup.fit_to_width`: integer
- `sheets[].page_setup.grid_lines`: boolean
- `sheets[].page_setup.header_footer.align_with_margins`: boolean
- `sheets[].page_setup.header_footer.different_first`: boolean
- `sheets[].page_setup.header_footer.different_odd_even`: boolean
- `sheets[].page_setup.header_footer.even_footer`: null
- `sheets[].page_setup.header_footer.even_header`: null
- `sheets[].page_setup.header_footer.first_footer`: null
- `sheets[].page_setup.header_footer.first_header`: null
- `sheets[].page_setup.header_footer.odd_footer`: null
- `sheets[].page_setup.header_footer.odd_header`: null
- `sheets[].page_setup.header_footer.scale_with_doc`: boolean
- `sheets[].page_setup.headings`: boolean
- `sheets[].page_setup.horizontal_centered`: boolean
- `sheets[].page_setup.horizontal_dpi`: integer
- `sheets[].page_setup.margins.bottom`: number
- `sheets[].page_setup.margins.footer`: number
- `sheets[].page_setup.margins.header`: number
- `sheets[].page_setup.margins.left`: number
- `sheets[].page_setup.margins.right`: number
- `sheets[].page_setup.margins.top`: number
- `sheets[].page_setup.orientation`: string
- `sheets[].page_setup.page_order`: string
- `sheets[].page_setup.paper_height`: null
- `sheets[].page_setup.paper_size`: integer
- `sheets[].page_setup.paper_width`: null
- `sheets[].page_setup.print_area`: null
- `sheets[].page_setup.print_titles`: null
- `sheets[].page_setup.row_breaks`: list (empty on the sample files)
- `sheets[].page_setup.scale`: integer
- `sheets[].page_setup.use_first_page_number`: boolean
- `sheets[].page_setup.vertical_centered`: boolean
- `sheets[].page_setup.vertical_dpi`: integer
- `sheets[].sheet`: integer
- `sheets[].show_gridlines`: boolean
- `sheets[].state`: string
- `sheets[].tab_color`: null
- `sheets[].used_range`: string
- `sheets[].used_range_including_styled`: string

## names

`oxoffice xlsx edit budget.xlsx --map names.json -o mid.xlsx && oxoffice xlsx names mid.xlsx --json`

- `names[].comment`: null
- `names[].hidden`: boolean
- `names[].name`: string
- `names[].refers_to`: string
- `names[].scope`: null
- `schema`: integer

## tables

`oxoffice xlsx edit budget.xlsx --map names.json -o mid.xlsx && oxoffice xlsx tables mid.xlsx --json`

- `schema`: integer
- `tables[].columns[].formula`: null
- `tables[].columns[].name`: string
- `tables[].columns[].total`: null
- `tables[].header_row`: boolean
- `tables[].name`: string
- `tables[].range`: string
- `tables[].sheet`: string
- `tables[].style`: string
- `tables[].totals_row`: boolean

## text

`oxoffice xlsx text budget.xlsx --json`

- `date1904`: boolean
- `recalculation_needed`: boolean
- `schema`: integer
- `sheets[].cells[].ref`: string
- `sheets[].cells[].text`: string
- `sheets[].cells[].type`: string
- `sheets[].cells[].value`: string | number
- `sheets[].cells[].formula`: string
- `sheets[].cells[].stale`: boolean
- `sheets[].comments[].author`: string
- `sheets[].comments[].date`: null
- `sheets[].comments[].kind`: string
- `sheets[].comments[].ref`: string
- `sheets[].comments[].replies`: list (empty on the sample files)
- `sheets[].comments[].resolved`: boolean
- `sheets[].comments[].text`: string
- `sheets[].kind`: string
- `sheets[].merged`: list of string
- `sheets[].name`: string
- `sheets[].sheet`: integer
- `sheets[].state`: string
- `sheets[].used_range`: string

## cells

`oxoffice xlsx cells budget.xlsx A1:C5 --json`
`oxoffice xlsx cells budget.xlsx A3:I6 --styled --json`

- `cells[].array_range`: null
- `cells[].formula`: string | null
- `cells[].formula_kind`: null
- `cells[].hyperlink`: null
- `cells[].number_format`: string
- `cells[].ref`: string
- `cells[].stale`: boolean
- `cells[].stored_formula`: string | null
- `cells[].style.alignment.horizontal`: string
- `cells[].style.alignment.indent`: integer
- `cells[].style.alignment.reading_order`: integer
- `cells[].style.alignment.shrink_to_fit`: boolean
- `cells[].style.alignment.text_rotation`: integer
- `cells[].style.alignment.vertical`: string
- `cells[].style.alignment.wrap_text`: boolean
- `cells[].style.border.bottom.color`: object | null
- `cells[].style.border.bottom.color.index`: null
- `cells[].style.border.bottom.color.rgb`: null
- `cells[].style.border.bottom.color.source`: string
- `cells[].style.border.bottom.color.tint`: number
- `cells[].style.border.bottom.style`: string
- `cells[].style.border.diagonal.color`: null
- `cells[].style.border.diagonal.style`: string
- `cells[].style.border.diagonal_down`: boolean
- `cells[].style.border.diagonal_up`: boolean
- `cells[].style.border.left.color`: object | null
- `cells[].style.border.left.color.index`: null
- `cells[].style.border.left.color.rgb`: null
- `cells[].style.border.left.color.source`: string
- `cells[].style.border.left.color.tint`: number
- `cells[].style.border.left.style`: string
- `cells[].style.border.right.color`: object | null
- `cells[].style.border.right.color.index`: null
- `cells[].style.border.right.color.rgb`: null
- `cells[].style.border.right.color.source`: string
- `cells[].style.border.right.color.tint`: number
- `cells[].style.border.right.style`: string
- `cells[].style.border.top.color`: object | null
- `cells[].style.border.top.color.index`: null
- `cells[].style.border.top.color.rgb`: null
- `cells[].style.border.top.color.source`: string
- `cells[].style.border.top.color.tint`: number
- `cells[].style.border.top.style`: string
- `cells[].style.fill.background`: object | null
- `cells[].style.fill.background.index`: integer
- `cells[].style.fill.background.rgb`: string
- `cells[].style.fill.background.source`: string
- `cells[].style.fill.background.tint`: number
- `cells[].style.fill.foreground`: object | null
- `cells[].style.fill.foreground.index`: null
- `cells[].style.fill.foreground.rgb`: string
- `cells[].style.fill.foreground.source`: string
- `cells[].style.fill.foreground.tint`: number
- `cells[].style.fill.pattern`: string
- `cells[].style.fill.type`: string
- `cells[].style.font.bold`: boolean
- `cells[].style.font.color.index`: integer
- `cells[].style.font.color.rgb`: string
- `cells[].style.font.color.source`: string
- `cells[].style.font.color.tint`: number
- `cells[].style.font.italic`: boolean
- `cells[].style.font.name`: string
- `cells[].style.font.size`: number
- `cells[].style.font.strike`: boolean
- `cells[].style.font.underline`: null
- `cells[].style.font.vertical_align`: null
- `cells[].style.font_size_inherited`: boolean
- `cells[].style.number_format`: string
- `cells[].style.protection.hidden`: boolean
- `cells[].style.protection.locked`: boolean
- `cells[].style.style_name`: string
- `cells[].text`: string
- `cells[].type`: string
- `cells[].value`: string | number
- `merged`: list of string
- `name`: string
- `range`: string
- `schema`: integer
- `sheet`: integer

## comments

`oxoffice xlsx comments budget.xlsx --json`

- `schema`: integer
- `sheets[].comments[].author`: string
- `sheets[].comments[].date`: null
- `sheets[].comments[].kind`: string
- `sheets[].comments[].ref`: string
- `sheets[].comments[].replies`: list (empty on the sample files)
- `sheets[].comments[].resolved`: boolean
- `sheets[].comments[].text`: string
- `sheets[].name`: string
- `sheets[].sheet`: integer

## comment

`oxoffice xlsx comment budget.xlsx add A1 'Check this.' --author Ada -o out.xlsx --json`

- `action`: string
- `cell`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer

## repair-threads

`oxoffice xlsx repair-threads budget.xlsx -o out.xlsx --json`

- `operation`: string
- `output`: string
- `repaired`: integer
- `schema`: integer

## grid

`oxoffice xlsx grid budget.xlsx --json`

- `schema`: integer
- `sheets[].columns[].best_fit`: boolean
- `sheets[].columns[].collapsed`: boolean
- `sheets[].columns[].custom_width`: boolean
- `sheets[].columns[].first`: string
- `sheets[].columns[].hidden`: boolean
- `sheets[].columns[].last`: string
- `sheets[].columns[].outline_level`: integer
- `sheets[].columns[].stored_width`: number
- `sheets[].columns[].style`: integer
- `sheets[].columns[].width`: number
- `sheets[].format.custom_height`: boolean
- `sheets[].format.default_column_width`: number
- `sheets[].format.default_row_height`: number
- `sheets[].format.outline_level_column`: integer
- `sheets[].format.outline_level_row`: integer
- `sheets[].format.stored_default_column_width`: null
- `sheets[].format.summary_below`: boolean
- `sheets[].format.summary_right`: boolean
- `sheets[].format.zero_height`: boolean
- `sheets[].name`: string
- `sheets[].panes`: object | null
- `sheets[].panes.columns`: integer
- `sheets[].panes.rows`: integer
- `sheets[].panes.top_left`: string
- `sheets[].panes.type`: string
- `sheets[].rows`: list (empty on the sample files)
- `sheets[].sheet`: integer

## diff

`oxoffice xlsx set budget.xlsx C4 3 --sheet Budget -o mid.xlsx && oxoffice xlsx diff budget.xlsx mid.xlsx --json`
`oxoffice xlsx merge budget.xlsx A20:B20 --sheet Budget -o mid.xlsx && oxoffice xlsx diff budget.xlsx mid.xlsx --json`
`oxoffice xlsx comment budget.xlsx add A1 'Check this.' --author Ada -o mid.xlsx && oxoffice xlsx diff budget.xlsx mid.xlsx --json`
`oxoffice xlsx sheet budget.xlsx add Summary -o mid.xlsx && oxoffice xlsx diff budget.xlsx mid.xlsx --json`
`oxoffice xlsx insert-rows budget.xlsx 5:6 --sheet Budget -o mid.xlsx && oxoffice xlsx diff budget.xlsx mid.xlsx --json`

- `cells[].kind`: string
- `cells[].new`: number
- `cells[].old`: number
- `cells[].recalculated`: boolean
- `cells[].ref`: string
- `cells[].sheet`: string
- `comments[].author`: string
- `comments[].date`: null
- `comments[].kind`: string
- `comments[].new`: string
- `comments[].old`: null
- `comments[].ref`: string
- `comments[].sheet`: string
- `merges[].kind`: string
- `merges[].range`: string
- `merges[].sheet`: string
- `rows[].count`: integer
- `rows[].first`: integer
- `rows[].kind`: string
- `rows[].sheet`: string
- `schema`: integer
- `sheets[].kind`: string
- `sheets[].new`: null
- `sheets[].old`: null
- `sheets[].sheet`: string
- `summary.cells`: integer
- `summary.comments`: integer
- `summary.merges`: integer
- `summary.recalculated`: integer
- `summary.rows`: integer
- `summary.sheets`: integer
- `summary.truncated`: boolean

## convert

`oxoffice xlsx convert budget.xlsx --to pdf -o out.pdf --json`

- `diagnostics`: list (empty on the sample files)
- `file`: string
- `format`: string
- `outputs[].bytes`: integer
- `outputs[].pages`: list of integer
- `outputs[].path`: string
- `schema`: integer

## render

`oxoffice xlsx render budget.xlsx -o outdir --pages 1 --json`

- `diagnostics`: list (empty on the sample files)
- `dpi`: number
- `file`: string
- `format`: string
- `outputs[].bytes`: integer
- `outputs[].pages`: list of integer
- `outputs[].path`: string
- `schema`: integer

## new

`oxoffice xlsx new --sheet Data -o out.xlsx --json`

- `operation`: string
- `output`: string
- `schema`: integer
- `sheets`: list of string

## edit

`oxoffice xlsx edit budget.xlsx --map edits.json -o out.xlsx --json`

- `edits`: integer
- `operation`: string
- `output`: string
- `schema`: integer

## merge

`oxoffice xlsx merge budget.xlsx A20:B20 --sheet Budget -o out.xlsx --json`

- `action`: string
- `cleared`: list (empty on the sample files)
- `merges`: list of string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer

## unmerge

`oxoffice xlsx merge budget.xlsx A20:B20 --sheet Budget -o mid.xlsx && oxoffice xlsx unmerge mid.xlsx A20:B20 --sheet Budget -o out.xlsx --json`

- `action`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `unmerged`: list of string

## rows

`oxoffice xlsx rows budget.xlsx 4:5 hide --sheet Budget -o out.xlsx --json`
`oxoffice xlsx rows budget.xlsx 4:5 autofit --sheet Budget -o out.xlsx --json`
`oxoffice xlsx rows budget.xlsx 4:5 height 30 --sheet Budget -o out.xlsx --json`
`oxoffice xlsx rows budget.xlsx 4:5 group --sheet Budget -o out.xlsx --json`

- `action`: string
- `operation`: string
- `output`: string
- `rows`: string
- `schema`: integer
- `sheet`: integer
- `heights`: object
- `reset`: list (empty on the sample files)

## columns

`oxoffice xlsx columns budget.xlsx B:C hide --sheet Budget -o out.xlsx --json`
`oxoffice xlsx columns budget.xlsx B:C autofit --sheet Budget -o out.xlsx --json`
`oxoffice xlsx columns budget.xlsx B:C width 20 --sheet Budget -o out.xlsx --json`
`oxoffice xlsx columns budget.xlsx B:C group --sheet Budget -o out.xlsx --json`

- `action`: string
- `columns`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `substituted`: list (empty on the sample files)
- `widths.B`: number
- `widths.C`: number

## outline

`oxoffice xlsx outline budget.xlsx --summary-below false --sheet Budget -o out.xlsx --json`

- `action`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `summary_below`: boolean
- `summary_right`: boolean

## panes

`oxoffice xlsx panes budget.xlsx freeze B2 --sheet Budget -o out.xlsx --json`

- `action`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer

## filter set

`oxoffice xlsx filter budget.xlsx set A3:I12 --sheet Budget -o out.xlsx --json`

- `action`: string
- `operation`: string
- `output`: string
- `range`: string
- `schema`: integer
- `sheet`: integer

## filter show

`oxoffice xlsx filter budget.xlsx set A3:I12 --sheet Budget -o mid.xlsx && oxoffice xlsx filter mid.xlsx show --sheet Budget --json`

- `filter.columns`: list (empty on the sample files)
- `filter.hidden_rows`: list (empty on the sample files)
- `filter.range`: string
- `schema`: integer
- `sheet`: integer

## filter remove

`oxoffice xlsx filter budget.xlsx set A3:I12 --sheet Budget -o mid.xlsx && oxoffice xlsx filter mid.xlsx remove --sheet Budget -o out.xlsx --json`

- `action`: string
- `hidden`: integer
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `shown`: integer

## filter where

`oxoffice xlsx filter budget.xlsx set A3:I12 --sheet Budget -o mid.xlsx && oxoffice xlsx filter mid.xlsx where D --gt 100 --sheet Budget -o out.xlsx --json`

- `action`: string
- `hidden`: integer
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `shown`: integer

## filter clear

`oxoffice xlsx filter budget.xlsx set A3:I12 --sheet Budget -o mid.xlsx && oxoffice xlsx filter mid.xlsx clear --sheet Budget -o out.xlsx --json`

- `action`: string
- `hidden`: integer
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `shown`: integer

## filter reapply

`oxoffice xlsx filter budget.xlsx set A3:I12 --sheet Budget -o mid.xlsx && oxoffice xlsx filter mid.xlsx reapply --sheet Budget -o out.xlsx --json`

- `action`: string
- `hidden`: integer
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `shown`: integer

## sort

`oxoffice xlsx sort budget.xlsx A4:I12 --by D:desc --sheet Budget -o out.xlsx --json`

- `moved`: integer
- `operation`: string
- `output`: string
- `rows`: integer
- `schema`: integer
- `sheet`: integer

## sheet add

`oxoffice xlsx sheet budget.xlsx add Summary -o out.xlsx --json`

- `action`: string
- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer

## sheet rename

`oxoffice xlsx sheet budget.xlsx rename 'Q1 notes' Notes -o out.xlsx --json`

- `action`: string
- `from`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `to`: string

## sheet remove

`oxoffice xlsx sheet budget.xlsx remove 'Q1 notes' -o out.xlsx --json`

- `action`: string
- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer

## sheet move

`oxoffice xlsx sheet budget.xlsx move 'Q1 notes' --to 1 -o out.xlsx --json`

- `action`: string
- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer

## sheet hide

`oxoffice xlsx sheet budget.xlsx hide 'Q1 notes' -o out.xlsx --json`

- `action`: string
- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `state`: string

## sheet show

`oxoffice xlsx sheet budget.xlsx hide 'Q1 notes' -o mid.xlsx && oxoffice xlsx sheet mid.xlsx show 'Q1 notes' -o out.xlsx --json`

- `action`: string
- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer

## insert-rows

`oxoffice xlsx insert-rows budget.xlsx 5:6 --sheet Budget -o out.xlsx --json`

- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `span`: string

## copy-rows

`oxoffice xlsx copy-rows budget.xlsx 4:5 --to 20 --sheet Budget -o out.xlsx --json`

- `contents`: boolean
- `insert`: boolean
- `name`: string
- `operation`: string
- `output`: string
- `rows`: string
- `schema`: integer
- `sheet`: integer
- `to`: string

## delete-rows

`oxoffice xlsx delete-rows budget.xlsx 5:6 --sheet Budget -o out.xlsx --json`

- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `span`: string

## insert-columns

`oxoffice xlsx insert-columns budget.xlsx C:D --sheet Budget -o out.xlsx --json`

- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `span`: string

## delete-columns

`oxoffice xlsx delete-columns budget.xlsx C:D --sheet Budget -o out.xlsx --json`

- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
- `span`: string

## set

`oxoffice xlsx set budget.xlsx C4 3 --sheet Budget -o out.xlsx --json`

- `cell`: string
- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer

## calc

`oxoffice xlsx set budget.xlsx C4 3 --sheet Budget --no-calc -o mid.xlsx && oxoffice xlsx calc mid.xlsx --json`

- `checked`: integer
- `computed`: integer
- `cycles`: list (empty on the sample files)
- `differences[].cached`: string
- `differences[].cell`: string
- `differences[].computed`: string
- `differences[].formula`: string
- `differences[].sheet`: string
- `output`: null
- `schema`: integer
- `skipped`: list (empty on the sample files)

## import-csv

`oxoffice xlsx import-csv budget.xlsx data.csv --sheet Budget --at K1 -o out.xlsx --json`

- `at`: string
- `name`: string
- `operation`: string
- `output`: string
- `schema`: integer
- `sheet`: integer
