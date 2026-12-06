"""Type stubs of the native oxoffice.xlsx bindings."""

import datetime
import os
from collections.abc import Iterable, Iterator, Sequence
from typing import Any, BinaryIO, Literal, overload

from . import CellError

_Path = str | os.PathLike[str]
_Value = float | str | bool | CellError | None
_CellAddress = str | tuple[int, int]
_RunParts = dict[str, bool | float | str]
_Input = (
    float
    | int
    | str
    | bool
    | CellError
    | None
    | datetime.datetime
    | datetime.date
    | datetime.time
    | datetime.timedelta
    | Formula
)

class Formula:
    """A formula, for ``Worksheet.write`` and ``set_value``: a ``str`` is stored as text, a ``Formula`` as a formula.

    ``text`` is the formula as Excel displays it after its ``=`` (an ``=`` is accepted), or as the file stores it
    with ``stored`` (``_xlfn.XLOOKUP(...)``); ``spill`` writes a dynamic array formula that spills from its cell:
    ``True`` (over its result's range, or the most the data can fill, when the formula gives it or the calculation
    sizes it; else on its cell alone, which raises an ``XlsxWarning``) or its range, ``"J2:J5"`` from the cell.
    """

    def __init__(self, text: str, stored: bool = False, spill: bool | str = False) -> None: ...
    @property
    def text(self) -> str:
        """The formula text as given."""
    @property
    def stored(self) -> bool:
        """Whether ``text`` is the form the file stores (``_xlfn.XLOOKUP(...)``) rather than the one Excel displays."""
    @property
    def spill(self) -> bool | str:
        """`False`, `True`, or the range the formula spills over."""

class Workbook:
    """An Excel-compatible workbook (``.xlsx``, ``.xlsm``, ``.xltx``, ``.xltm``).

    A file that is not one (a legacy ``.xls``, a binary ``.xlsb``, an
    OpenDocument spreadsheet, a Word or PowerPoint file, a password-protected
    workbook) raises ``PackageError`` with a plain message naming the way out.
    """

    @overload
    def __init__(self) -> None:
        """A new workbook with one empty sheet, ``Sheet1``.

        Calibri 11 under the Office 2013-2022 theme. The same call gives the
        same bytes.
        """

    @overload
    def __init__(self, path: _Path | BinaryIO) -> None:
        """Opens the workbook at ``path`` (or from a seekable binary stream)."""

    @overload
    def __init__(self, *, sheets: Sequence[str]) -> None:
        """A new workbook with an empty sheet for each name of ``sheets``.

        Raises ``ValueError`` for a name Excel would not accept (see
        ``add_sheet``) or for no name at all, and ``XlsxError`` when a name
        repeats another in any case.
        """

    @staticmethod
    def open(path: _Path | BinaryIO) -> Workbook:
        """Opens the workbook at ``path`` (or from a seekable binary stream), as ``Workbook(path)`` does."""

    @staticmethod
    def from_bytes(data: bytes) -> Workbook:
        """Opens a workbook from the bytes of a file."""

    @staticmethod
    def open_encrypted(path: _Path, password: str) -> Workbook:
        """Opens the password-protected workbook at ``path``.

        A wrong password raises ``PackageError`` (``invalid password``).
        """

    @staticmethod
    def from_encrypted_bytes(data: bytes, password: str) -> Workbook:
        """Opens a password-protected workbook from the bytes of a file. ``save`` writes the same password back, as for
        ``open_encrypted``.
        """

    @property
    def sheets(self) -> tuple[Worksheet, ...]:
        """The sheets, in the order of the workbook's tabs."""

    @property
    def active_sheet(self) -> Worksheet | None:
        """The sheet the workbook opens on (``workbookView activeTab``), ``None`` for a workbook that lists no sheet.

        Assign a sheet, its name or its 0-based tab position: the workbook then opens on it, with its tab selected
        and no other (a selection of several tabs ends), and the tab bar scrolled to it when it opened scrolled past
        it. Raises ``KeyError`` or ``IndexError`` for a sheet that is not there, ``TypeError`` for another type and
        ``XlsxError`` for a hidden or very hidden sheet, which Excel cannot open on.
        """

    @active_sheet.setter
    def active_sheet(self, sheet: Worksheet | str | int) -> None: ...
    def sheet(self, name: str) -> Worksheet:
        """The sheet named ``name``, the exact name first, then in any case.

        Raises ``KeyError`` when there is none.
        """

    def add_sheet(self, name: str, *, at: int | None = None) -> Worksheet:
        """Adds an empty sheet after the others, or at the 0-based position ``at``, and gives it.

        The name follows Excel's rules: 1 to 31 characters, none of
        ``: \\ / ? * [ ]``, no apostrophe at either end, not ``History``.
        Raises ``ValueError`` for a name that breaks them or a position past the end, and ``XlsxError``
        when another sheet has the name in any case. A name scoped to a sheet keeps its sheet, and the tab
        the workbook opens on stays on its sheet.
        """

    def rename_sheet(self, old: str, new: str) -> None:
        """Renames the sheet ``old``; every reference to it follows.

        The formulas of cells, names, conditional formats, validations, table formulas, charts, hyperlinks
        and shapes' links that read it are rewritten, the prefix quoted when Excel quotes it; a name scoped
        to the sheet keeps its scope. ``new`` follows the rules of ``add_sheet``; a change of case alone is
        allowed. Raises ``KeyError`` for a sheet that is not there, ``ValueError`` for a name Excel refuses,
        ``XlsxError`` for a name another sheet has or a reference this library cannot rewrite (a form
        control linked to a cell of the sheet), and then changes nothing.
        """

    def remove_sheet(self, name: str) -> None:
        """Removes a sheet with its part and the parts only it used (drawing, charts, pictures, notes, tables).

        A reference to it becomes ``#REF!`` alone, as Excel writes it, in formulas, names, conditional formats,
        validations, table formulas and charts; a 3D reference loses the sheet; a name scoped to the sheet
        goes. The handle of the sheet raises ``XlsxError`` afterwards. Raises ``KeyError`` for a sheet that is
        not there and ``XlsxError`` for the last sheet, the last visible one, or a sheet that holds a slicer
        or a reference this library cannot rewrite, and then changes nothing.
        """

    def repair_threads(self) -> int:
        """Makes every comment thread one that Excel and Google Sheets both show, and returns how many it changed.

        For an ``.xlsx`` that went through both without conversion: a thread that Google Sheets saved as a note is a
        thread of Excel again, and a note copy in which Excel put its notice says the authors, the dates and the
        replies again, which is what Google Sheets shows. Texts, authors, dates and resolved states stay, as do the
        notes and the threads that need nothing. What was lost in the file (the limitation
        ``xlsx-threads-google-sheets``) does not come back. A save raises an ``XlsxWarning`` while threads need this. A
        refusal raises ``XlsxError`` and changes nothing.
        """

    def move_sheet(self, name: str, to: int) -> None:
        """Moves a sheet to the 0-based tab position ``to`` it has once moved.

        Names scoped to a sheet keep their sheet, the tab the workbook opens on stays on its sheet, and a
        3D reference keeps its text and spans the tabs between its ends. Raises ``KeyError`` for a sheet
        that is not there and ``ValueError`` for a position past the last tab.
        """

    @property
    def names(self) -> list[DefinedName]:
        """The defined names, the built-in ones (``_xlnm.Print_Area``) included."""

    def define_name(
        self, name: str, refers_to: str, *, scope: str | None = None, hidden: bool = False, comment: str | None = None
    ) -> None:
        """Creates the defined name ``name``, or changes the one of that name in that scope.

        ``refers_to`` is a formula as Excel displays it (``"Budget!$B$15"``, ``"0.2"``, ``"SUM(Data!A:A)"``);
        ``scope`` is the name of the sheet the name belongs to, none for the workbook. Raises ``ValueError``
        for a name Excel refuses (empty, over 255 characters, shaped like a cell such as ``A1`` or ``R1C1``, a
        character other than letters, digits, ``_``, ``.`` and ``\\``), a formula it would not read, or one that names
        a sheet the workbook lacks or a spaced sheet name without its quotes (``'Q1 data'!$B$2``), and
        ``XlsxError`` for a built-in ``_xlnm.`` name or a table's name. A formula that used the name before it
        existed shows ``#NAME?`` until Excel calculates the workbook, which the save asks for.
        """

    def remove_name(self, name: str, *, scope: str | None = None) -> None:
        """Removes a defined name; the formulas that used it show ``#NAME?``."""

    def rename_name(self, old: str, new: str, *, scope: str | None = None) -> None:
        """Renames a defined name; every formula that uses it follows."""

    def set_sheet_state(self, name: str, state: Literal["visible", "hidden", "veryHidden"]) -> None:
        """Hides or shows a sheet. Hiding the sheet the workbook opens on moves the tab to the next visible
        sheet to its right, else to its left. Raises ``XlsxError`` for the last visible sheet.
        """

    @property
    def date1904(self) -> bool:
        """Whether dates count from 1904 rather than 1900."""

    @property
    def recalculation_needed(self) -> bool:
        """Whether the cached values of formulas may be out of date: the file asks for a recalculation on open,
        or an edit since the workbook was opened changed a workbook that holds a formula.

        In automatic mode an edit that was calculated leaves it false again, for a new workbook as for an opened one;
        a formula the evaluator cannot compute keeps it true. A saved file that holds a formula whose function is not
        computed (see ``recalculate().skipped``) asks for a calculation when it is opened again.
        """

    @property
    def calculation(self) -> Literal["automatic", "manual"]:
        """When the formulas are calculated: after each edit call (``"automatic"``) or when ``recalculate()`` is called.

        A new workbook is ``"automatic"``, an opened one keeps the mode its file has. The mode set is saved with the
        workbook, a new one as an opened one: a workbook set to ``"manual"`` reopens manual, in Excel too. To hold the
        calculation back during a batch of edits without changing the file, use ``set_session_calculation``.
        Setting ``"automatic"`` calculates what manual edits changed, and the whole workbook when its file was saved
        manual without a calculation; a formula the evaluator cannot compute keeps ``recalculation_needed`` true.
        """

    @calculation.setter
    def calculation(self, mode: Literal["automatic", "manual"]) -> None: ...
    def set_session_calculation(self, mode: Literal["automatic", "manual"]) -> None:
        """Sets when the formulas are calculated for this session only: the saved file keeps the mode it has.

        ``mode`` is ``"manual"`` (the edits wait for ``recalculate()``) or ``"automatic"`` (what manual edits changed
        is calculated now): ``"manual"`` before a batch of edits and ``"automatic"`` after it calculate them once.
        ``calculation`` reads the mode in force; setting it instead saves the mode with the file.
        """
    def recalculate(self, *, everything: bool = False, now: datetime.datetime | None = None) -> Recalculation:
        """Calculates what edits changed and the volatile formulas, and writes the values as cached values.

        ``everything`` calculates every formula, ``now`` is the time ``TODAY`` and ``NOW`` read. A formula the
        evaluator does not compute yet keeps its old value, as does every formula that reads it; the save asks
        Excel to calculate them on open.
        """
    def to_pdf(self, *, sheets: Sequence[str | int] | None = None, fonts: Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: Sequence[_Path] | None = None, bundled_fonts_only: bool = False, system_fonts: bool = False, date: str | None = None, locale: str | None = None) -> bytes:
        """The workbook as PDF: every visible sheet, or the ``sheets`` named (by name or number from 1), on
        its own paper, one after the other, as Excel's own export. Fonts are the caller's over the bundled
        ones; a system font draws only what they lack unless ``bundled_fonts_only`` (never one) or
        ``system_fonts`` (system fonts first). A refusal (no sheet to print, an unknown sheet, too much to
        print) raises ``XlsxError`` or ``ValueError``. ``date`` (ISO 8601, ``2026-11-28`` or ``2026-11-28T15:27``) is what ``&D`` and
        ``&T`` of a header or footer print: the workbook's last-modified date by default, never the clock.
        ``locale`` (a BCP 47 tag, any case: ``"en-US"`` by default, ``"en-GB"``, ``"fr-FR"``, ``"de-DE"``, ``"es-ES"``,
        ``"it-IT"``, ``"nl-NL"``, ``"pt-PT"``, ``"pt-BR"``) is the locale a machine set to it shows the numbers and
        dates in: its decimal and group separators (``135 425,43`` for ``135,425.43``), the short date of the formats
        that follow the system, and the month and day names of a date code that names no language. Format codes keep
        their en-US form; ``cell.text``, ``to_csv`` and ``to_markdown`` stay en-US. Any other tag raises ``ValueError``
        naming the supported ones. Every render method takes it.

        A workbook in ``"automatic"`` mode that asks for a calculation, or whose formulas hold no cached value, is
        calculated on a copy first: the workbook itself is not changed. A ``"manual"`` one is drawn as stored.
        ``date`` is also what ``TODAY`` and ``NOW`` read in that calculation. The sheets' page setup applies: its
        scale or fit to pages decides how many pages there are.
        """

    def to_pdf_with_diagnostics(self, *, sheets: Sequence[str | int] | None = None, fonts: Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: Sequence[_Path] | None = None, bundled_fonts_only: bool = False, system_fonts: bool = False, date: str | None = None, locale: str | None = None) -> tuple[bytes, tuple[str, ...]]:
        """``to_pdf`` and the messages about what the render approximated or left out."""

    def page_count(self, *, sheets: Sequence[str | int] | None = None, fonts: Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: Sequence[_Path] | None = None, bundled_fonts_only: bool = False, system_fonts: bool = False, date: str | None = None, locale: str | None = None) -> int:
        """How many pages the render has."""

    def render_page_to_png(self, page: int, dpi: float = 150.0, *, sheets: Sequence[str | int] | None = None, fonts: Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: Sequence[_Path] | None = None, bundled_fonts_only: bool = False, system_fonts: bool = False, date: str | None = None, locale: str | None = None) -> bytes | None:
        """The 0-based ``page`` as a PNG image, ``None`` past the last page."""

    def render_pages(self, pages: Sequence[int], dpi: float = 150.0, *, sheets: Sequence[str | int] | None = None, fonts: Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: Sequence[_Path] | None = None, bundled_fonts_only: bool = False, system_fonts: bool = False, date: str | None = None, locale: str | None = None) -> list[bytes]:
        """The 0-based ``pages`` as PNG images; a page past the last raises ``ValueError``."""

    def render_pages_with_diagnostics(self, pages: Sequence[int], dpi: float = 150.0, *, sheets: Sequence[str | int] | None = None, fonts: Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: Sequence[_Path] | None = None, bundled_fonts_only: bool = False, system_fonts: bool = False, date: str | None = None, locale: str | None = None) -> tuple[list[bytes], tuple[str, ...]]:
        """The pages at the 0-based `pages` as PNG images at `dpi`, with the
        render's messages.
        """

    def render_all_pages(self, dpi: float = 150.0, *, sheets: Sequence[str | int] | None = None, fonts: Sequence[tuple[str, bytes]] | None = None, font_dir: _Path | None = None, font_dirs: Sequence[_Path] | None = None, bundled_fonts_only: bool = False, system_fonts: bool = False, date: str | None = None, locale: str | None = None) -> list[bytes]:
        """Every page as a PNG image."""

    def to_markdown(self) -> str:
        """The workbook as Markdown: ``## <name>`` and a table per sheet, hidden ones included.

        A chartsheet, dialogsheet or macrosheet is ``## <name> (chartsheet)``, with no table.

        Each table is headed by the column letters and each row led by its number, so every value keeps its
        address. The texts are the displayed ones; ``|`` is escaped and line breaks are written ``<br>``.
        """

    def save(self, path: _Path, *, overwrite_source: bool = False, drop_cached_values: bool = False) -> None:
        """Saves to ``path``, staged and renamed so a failed save changes nothing.

        The extension (``.xlsx``, ``.xlsm``, ``.xltx``, ``.xltm``) selects the
        class; one that names another format (``.xls``, ``.xlsb``, ``.ods``,
        ``.csv``, ``.docx``, ``.pdf``...) raises ``XlsxError``, since the file
        is an Open XML workbook. A workbook opened from a file refuses to replace it unless
        ``overwrite_source`` is true, and then raises ``PackageError``, writing nothing,
        if the file holds other bytes than the workbook was opened from (someone else
        saved it since). ``drop_cached_values`` drops the cached
        value of every formula, so that LibreOffice, which does not calculate
        on open by default, computes them (a function it lacks then shows an
        error); Excel and Google Sheets calculate an edited workbook anyway.

        A workbook opened with a password (``open_encrypted``) is saved with the same password;
        ``remove_password()`` first writes a plain file. ``save_encrypted`` protects the file with the password it is given, and later ``save`` calls keep that one.
        """

    def to_bytes(self, *, drop_cached_values: bool = False) -> bytes:
        """The bytes of the workbook as it stands, always plain, also for one opened with a password
        (``to_encrypted_bytes`` protects it).
        """

    @property
    def is_password_protected(self) -> bool:
        """Whether ``save`` writes the file protected by a password: true for a file opened with a password
        (``open_encrypted``, ``from_encrypted_bytes``) or after ``save_encrypted``, until ``remove_password()``.
        """

    def remove_password(self) -> None:
        """Makes the next ``save`` write a plain file: a workbook opened with a password is otherwise saved with the same
        password. ``save_encrypted`` is unchanged, and makes its password the one later saves keep.
        """

    def save_encrypted(
        self, path: _Path, password: str, *, overwrite_source: bool = False, drop_cached_values: bool = False
    ) -> None:
        """Saves to ``path`` protected by ``password``, as ``save`` does. Later ``save`` calls keep this password."""

    def to_encrypted_bytes(self, password: str, *, drop_cached_values: bool = False) -> bytes:
        """The bytes of the workbook protected by ``password``."""

    @property
    def core_properties(self) -> CoreProperties:
        """The document properties: title, subject, author, keywords, comments and the dates."""

    @property
    def app_properties(self) -> AppProperties:
        """The application properties: the producer, the manager and the company."""

    @property
    def custom_properties(self) -> CustomProperties:
        """The custom properties, by name."""

class Worksheet:
    """A sheet of a workbook, valid through every edit of the workbook."""

    @property
    def name(self) -> str:
        """The name, as its tab shows it."""

    @property
    def index(self) -> int:
        """The 0-based position among the workbook's tabs."""

    @property
    def state(self) -> Literal["visible", "hidden", "veryHidden"]:
        """Whether the sheet shows in the tabs, or is hidden or very hidden."""

    @property
    def kind(self) -> Literal["worksheet", "chartsheet", "dialogsheet", "macrosheet"]:
        """What the sheet holds."""

    def rename(self, new: str) -> None:
        """Renames the sheet, as ``Workbook.rename_sheet`` does."""

    def remove(self) -> None:
        """Removes the sheet from its workbook, as ``Workbook.remove_sheet`` does. Every later call on this
        handle raises ``XlsxError("this sheet was removed")``.
        """

    def move(self, to: int) -> None:
        """Moves the sheet to the 0-based tab position ``to`` it has once moved."""

    def hide(self, *, very: bool = False) -> None:
        """Hides the sheet; ``very`` also keeps it out of Excel's Unhide list."""

    def show(self) -> None:
        """Shows the sheet."""

    def set_column_width(self, columns: str, width: float) -> None:
        """Sets the width of columns, in characters: ``"B"`` or ``"A:C"``.

        The width is what Excel's Column Width box shows for the workbook's
        Normal font (counted on its digit at 96 dpi: 7 pixels for Calibri 11,
        9 for Arial 12), above 0 and at most 255. The digit is exact for
        Calibri, Cambria, Arial, Times New Roman and Courier New, whose metrics
        are bundled; any other Normal font takes the digit of the fallback face,
        an estimate. A ``Length`` or a ``bool`` raises
        ``TypeError``, a width out of range or a span that is not columns
        ``ValueError``, a sheet that holds no cells ``XlsxError``.
        """

    def insert_rows(self, rows: str) -> None:
        """Inserts rows before the rows ``rows`` names: ``"5"`` or ``"5:6"`` (two rows).

        Every reference follows: formulas, names, tables, merges, validations, conditional formats, links, shapes,
        notes, the filter, panes and breaks. The new rows take the formats of the row above. A change that cannot
        be made whole (rows through an array formula or a data table, a table's header cut, content pushed off the
        sheet, a pivot table cut, form controls below) raises ``XlsxError`` and changes nothing; a span that is
        not rows raises ``ValueError``.
        """

    def copy_rows(self, rows: str, to: str, *, insert: bool = True, contents: bool = True) -> None:
        """Copies the rows ``rows`` (``"5"`` or ``"5:9"``) as a block to the row ``to`` (A1 text, ``"20"``: the first
        row of the copy), as Excel's Copy and Insert Copied Cells of whole rows does.

        With ``insert`` (the default) the copy is inserted before row ``to`` exactly as ``insert_rows`` inserts rows
        (every reference follows), then the rows, where they are after that, are copied into the new rows; ``to``
        strictly inside ``rows`` raises ``XlsxError``. With ``insert=False`` the copy is written over the rows from
        ``to``, which must not overlap ``rows``; whole rows are replaced, so what a source row does not write is
        emptied. With ``contents=False`` nothing is replaced: the cells keep their values and formulas and take the
        formats, the row takes the height, style and outline level, and whether it shows stays (Paste Formats).

        Each copy takes the row's height, style and outline level, every cell with its style and, with ``contents``,
        its value and formula. Formulas are written as copies: a relative reference shifts by the distance, an
        absolute one stays, a shared formula becomes ordinary formulas. Hidden state is not copied: the copies show
        (rows an autofilter hides are copied, and shown).
        With ``contents=False`` only the formats are copied: inserted rows hold no value and no formula.

        A merge inside the rows is copied. The data validations and conditional formats that cover cells of the rows
        (the extension list's too) cover the copies: the translated cells are added to the same rule, its priority and
        flags (``stop_if_true``) unchanged, and the cells a rule had in the rows the copy takes are first cut out.
        Not copied: notes and threads, hyperlinks, pictures, shapes, charts and sparklines; a table is not duplicated
        (its cells copy as plain cells, and a copy inserted inside a table grows it as ``insert_rows`` does).

        ``to`` is A1 text, never a 0-based int (``TypeError``); a span that is not rows raises ``ValueError``. A merge
        or an array formula that crosses the edge of the rows copied (or overwritten), a data table or a pivot table in
        the rows, the header of a table overwritten, rows past the last row, and what ``insert_rows`` refuses raise
        ``XlsxError`` and change nothing; so do source rows the insertion would push off the sheet.
        """

    def delete_rows(self, rows: str) -> None:
        """Deletes the rows ``rows`` names; a reference to a deleted row becomes ``#REF!``. See ``insert_rows``."""

    def insert_columns(self, columns: str) -> None:
        """Inserts columns before the columns ``columns`` names: ``"C"`` or ``"C:D"``. The new columns take the
        width (when it was set), format and outline of the column to their left. See ``insert_rows``.
        """

    def delete_columns(self, columns: str) -> None:
        """Deletes the columns ``columns`` names; a reference to a deleted column becomes ``#REF!``."""

    def set_row_height(self, rows: str, height: float) -> None:
        """Sets the height of rows, in points: ``"3"`` or ``"2:5"``.

        Above 0 and at most 409.5, at most 100,000 rows at once; a row the
        sheet does not hold is written. Raises the errors of
        ``set_column_width``.
        """

    def set_autofilter(self, range: str) -> None:
        """Puts an autofilter on ``range`` (``"A1:F20"``): its first row is the header, no row is hidden. A sheet that
        has a filter, a range that meets a table or a merge over several rows of its body raises ``XlsxError``.
        """

    def autofilter(self, table: str | None = None) -> AutoFilter | None:
        """The autofilter of the sheet, or of the table ``table``, with the criteria of its columns; ``None`` when
        there is none. A filter of another kind (top 10, average, colour, icon, date) reads as ``Other``.
        """

    def set_filter(
        self, column: str | tuple[str, str], criterion: Criterion, *, table: str | None = None
    ) -> FilterOutcome:
        """Filters ``column`` (``"C"``, or ``("header", "Amount")``) and hides the body rows that do not pass every
        criterion; a row a collapsed group keeps hidden stays hidden. Values not known to be current are calculated
        first; a formula in the column that cannot be (a function not computed yet, ``calculation`` ``"manual"``), or
        a column that holds a filter of another kind, raises ``XlsxError``, naming it.
        """

    def clear_filter(self, column: str | tuple[str, str] | None = None, *, table: str | None = None) -> FilterOutcome:
        """Takes the criterion off a column, or off every column, and applies what remains."""

    def reapply_filter(self, table: str | None = None) -> FilterOutcome:
        """Applies the filter again: the rows that pass show, the others hide. Editing a cell does not."""

    def remove_autofilter(self, table: str | None = None) -> FilterOutcome:
        """Removes the filter and shows its rows (a collapsed group stays collapsed)."""

    def sort(
        self,
        range: str | None = None,
        *,
        by: str | tuple[str, ...] | Iterable[str | tuple[str, ...]],
        header: bool = False,
        case_sensitive: bool = False,
        table: str | None = None,
        filter: bool = False,
    ) -> SortOutcome:
        """Sorts the rows of ``range`` (exactly that range, never widened), of the sheet's filter (``filter=True``) or
        of the table ``table``, by the keys ``by`` (the main one first): ``"C"``, ``("C", "desc")``,
        ``("header", "Amount")`` or ``("header", "Amount", "desc")`` (one key, or a list of them). ``header`` says that the first row of a range is
        a header; a filter and a table always have one. Numbers come first, then text, then booleans, then errors,
        blanks last (the reverse but the blanks when descending); equal rows keep their order, and ``case_sensitive``
        puts lower case first at equal letters. The cells of a row move with their formulas written as if copied,
        their styles, notes and links; a row keeps its height and visibility; rows a filter hides do not move. A key
        outside the block or twice, a merge, an array formula or a pivot table in the block and a range that cuts a
        table raise ``XlsxError``, and nothing changes. Values not known to be current are calculated first; a key
        formula that cannot be calculated (a function not computed yet, ``calculation`` ``"manual"``) is refused the
        same way.
        """

    def merge(self, range: str, *, across: bool = False) -> list[str]:
        """Merges the cells of ``range``: the top-left cell keeps its content, the others lose theirs and keep their
        styles. Returns the cells that lost a value or a formula. ``across`` makes one merge for each row. A merge
        that cuts another, touches an array formula, a table, a pivot table or more than one row of a filter, or
        would drop a note, a thread or a hyperlink with a cell's content raises ``XlsxError``.
        """

    def unmerge(self, range: str) -> list[str]:
        """Removes every merge ``range`` touches, whole or in part; returns the merges removed."""

    def hide_rows(self, rows: str) -> None:
        """Hides rows (``"3:5"``), keeping their height."""

    def show_rows(self, rows: str) -> None:
        """Shows rows; a row a filter hides raises ``XlsxError``."""

    def hide_columns(self, columns: str) -> None:
        """Hides columns (``"B:D"``), keeping their width."""

    def show_columns(self, columns: str) -> None:
        """Shows columns (``"B:D"``) that were hidden."""
    def group_rows(self, rows: str) -> None:
        """Outline level +1 on the rows; a span at level 7 raises ``XlsxError``."""

    def ungroup_rows(self, rows: str) -> None:
        """Outline level -1 on the rows (0 stays 0)."""
    def group_columns(self, columns: str) -> None:
        """Outline level +1 on the columns (``"B:D"``); a span at level 7 raises ``XlsxError``."""
    def ungroup_columns(self, columns: str) -> None:
        """Outline level -1 on the columns (0 stays 0)."""
    def collapse_rows(self, rows: str) -> None:
        """Hides the group the rows are in and flags its summary row; raises ``XlsxError`` when they hold no group."""

    def expand_rows(self, rows: str) -> None:
        """Shows the group the rows are in and clears the flag on its summary row, the reverse of ``collapse_rows``; raises ``XlsxError`` when they hold no group."""
    def collapse_columns(self, columns: str) -> None:
        """Hides the group the columns are in and flags its summary column; raises ``XlsxError`` when they hold no group."""
    def expand_columns(self, columns: str) -> None:
        """Shows the group the columns are in and clears the flag on its summary column, the reverse of ``collapse_columns``; raises ``XlsxError`` when they hold no group."""
    def set_outline_level(self, span: str, level: int) -> None:
        """Writes an outline level, 0 to 7, on rows (``"3:5"``) or columns (``"B:D"``), told by the spelling."""

    def set_outline_summary(self, below: bool = True, right: bool = True) -> None:
        """Which side of a group its summary line is on: below the rows, right of the columns."""

    def reset_column_width(self, columns: str) -> None:
        """Takes columns back to the sheet's default width."""

    def autofit_columns(
        self,
        columns: str,
        *,
        min: float | None = None,
        max: float | None = None,
        rows: str | None = None,
    ) -> dict[str, float]:
        """Sets columns to the width their cells need, in characters; returns {letter: width} in characters of the Mac's 6-pixel digit
        (column_dimension reads the Windows one, 7 pixels for Calibri 11).

        `min` and `max` clamp, `rows` (such as "2:100") limits the cells read. A font that is
        not measured gives a UserWarning: its widths are an estimate.

        The text is measured with the fonts of the render: the displayed text of each cached value (number format,
        rich runs, bold, italic, indent, rotation, the room of a filter button), the longest line of a wrapped one.
        Empty cells, hidden rows and cells of a merge across columns are not measured; a column with nothing to
        measure, or hidden, stays as it is.
        """

    def autofit_rows(self, rows: str) -> dict[int, float]:
        """Fits rows (such as "2:40") to their cells; returns {row number: ht} for the rows given a height."""

    def reset_row_height(self, rows: str) -> None:
        """Takes rows back to the height of their font; Excel measures them on open."""

    @property
    def default_column_width(self) -> float:
        """The width of a column no `col` names, in characters."""
    @default_column_width.setter
    def default_column_width(self, width: float) -> None: ...
    @property
    def default_row_height(self) -> float:
        """The height of a row no `row` gives one, in points."""
    @default_row_height.setter
    def default_row_height(self, height: float) -> None: ...
    def split_panes(self, x: float, y: float) -> None:
        """Splits the view in panes that scroll, ``x`` and ``y`` points from the top-left of the window (0 for no split on that axis, not both: ``ValueError``; ``remove_panes`` removes the panes)."""

    def remove_panes(self) -> None:
        """Removes the panes, frozen or split."""

    @property
    def panes(self) -> Panes | None:
        """The panes of the first view."""

    def freeze_panes(self, cell: str | tuple[int, int] | None) -> None:
        """Freezes the panes above and left of ``cell``, or removes them.

        ``"B2"`` keeps row 1 and column A in view; a tuple is ``(row,
        column)`` counted from 0. ``None`` removes the frozen panes; the
        argument is required, so a call without one is a ``TypeError``. ``A1``,
        which has nothing above or left of it, raises ``ValueError``.
        """

    @property
    def show_gridlines(self) -> bool:
        """Whether the first view shows the grid lines (``True`` unless the sheet says otherwise).

        Assigning shows or hides them on every view of the sheet, as Excel's View > Gridlines does.
        """

    @show_gridlines.setter
    def show_gridlines(self, show: bool) -> None: ...
    @property
    def tab_color(self) -> str | None:
        """The colour of the sheet's tab as it shows, ``"RRGGBB"`` (a theme colour resolved), or ``None``.

        Assign ``"RRGGBB"`` (a leading ``#`` is fine) to colour the tab, ``None`` to remove the colour; a worksheet only.
        """

    @tab_color.setter
    def tab_color(self, color: str | None) -> None: ...
    def set_page_setup(
        self,
        *,
        paper_size: int | None = None,
        orientation: Literal["portrait", "landscape", "default"] | None = None,
        scale: int | None = None,
        fit_to_width: int | None = None,
        fit_to_height: int | None = None,
        odd_header: str | None = None,
        odd_footer: str | None = None,
        even_header: str | None = None,
        even_footer: str | None = None,
        first_header: str | None = None,
        first_footer: str | None = None,
        different_odd_even: bool | None = None,
        different_first: bool | None = None,
        scale_with_doc: bool | None = None,
        align_with_margins: bool | None = None,
    ) -> None:
        """Sets the paper, orientation, scale, pages the sheet is fitted to, or headers and footers; ``None`` leaves a part as it is.

        ``paper_size`` is the paper's id, 1 to 118 (``1`` Letter, ``5`` Legal, ``8`` A3, ``9`` A4, ``11`` A5).
        ``orientation`` is ``"portrait"``, ``"landscape"`` or ``"default"`` (the printer's). ``scale`` is a percent from
        10 to 400 and turns off fit to pages. ``fit_to_width`` and ``fit_to_height`` are the pages across and down (0
        for as many as it takes) and turn fit to pages on; a side not given stays as the sheet has it, 1 when it says
        nothing, so ``fit_to_width=1, fit_to_height=0`` is one page wide and as many tall as it takes. A sheet is
        scaled or fitted, not both (``ValueError``).

        The six header and footer strings are kept as given, with Excel's codes: ``&L``, ``&C`` and ``&R`` start
        the left, centre and right sections, ``&P`` is the page number, ``&N`` the number of pages, ``&D`` the date,
        ``&T`` the time, ``&F`` the file, ``&A`` the sheet, ``&&`` an ampersand. ``""`` removes one; more than
        255 characters (the codes counted) raises ``ValueError``. The even and the first strings print only with
        ``different_odd_even`` and ``different_first``; ``scale_with_doc`` and ``align_with_margins`` are on by
        default. Margins, breaks, centring on the page, printed headings and printed grid lines
        (``page_setup.grid_lines``; ``show_gridlines`` is the screen) and the printer settings are not changed; read it
        all back with ``page_setup``.
        """

    def set_print_area(self, ranges: str | Sequence[str] | None) -> None:
        """Sets the print area: a range (``"A1:B10"``), several separated by commas or in a list, whole rows
        (``"1:3"``) or whole columns (``"A:C"``); ``None`` clears it.

        What ``page_setup.print_area`` reads (``"Sheet1!$A$1:$B$10"``) is accepted back; another sheet's name is
        not. It is written as Excel writes it, the built-in name ``_xlnm.Print_Area`` of the sheet with absolute
        references, and follows the sheet through renames and moves and the rows inserted or deleted. Raises
        ``ValueError`` for text that is no range and ``XlsxError`` on a chartsheet.
        """

    def set_print_titles(self, *, rows: str | None = None, columns: str | None = None) -> None:
        """Sets the rows (``"1:2"``) and the columns (``"A:B"``) repeated on every printed page.

        What is not given is cleared, so no argument clears them. Written as the built-in name
        ``_xlnm.Print_Titles`` of the sheet (``Sheet1!$A:$B,Sheet1!$1:$2``). Raises ``ValueError`` for text that is
        no span of whole rows or columns.
        """

    def set_value(self, cell: _CellAddress, value: _Input) -> None:
        """Writes ``value`` into ``cell``, keeping its style.

        A number, a ``str`` (stored as text, never as a formula; ``""`` clears), a ``bool``, a ``CellError``, ``None``
        (the content cleared), a ``datetime``, ``date``, ``time`` or ``timedelta`` (its serial; a cell shown as
        General takes ``yyyy-mm-dd``, ``yyyy-mm-dd hh:mm:ss``, ``hh:mm:ss`` or ``[h]:mm:ss``), or a ``Formula``. A
        ``str`` that starts with ``=`` and reads as a formula is stored as text and raises an ``XlsxWarning`` that
        points to ``Formula(...)``. A write into a shared formula's range turns the group's other cells into plain
        formulas. A date written into a column with no explicit width widens it as Excel does when a date is typed,
        so that it shows and not ``#####``; a column with an explicit width (``set_column_width``) is never touched.
        Raises ``XlsxError`` for a
        cell of an array formula written alone, a value under a merged range but its first cell, a table header
        that would no longer name its column, a cell of a pivot table; ``ValueError`` for a value a cell cannot
        hold; ``TypeError`` for another type. A refusal changes nothing.
        """

    def set_rich_text(self, cell: _CellAddress, runs: Iterable[RichRun | str | tuple[str, _RunParts]]) -> None:
        """Writes rich text into ``cell``, keeping its style.

        ``runs`` lists the runs: a ``RichRun`` (what ``Cell.runs`` gives, with its colour source, ``family``, ``charset``
        and ``scheme``, so ``ws.set_rich_text(c, cell.runs)`` copies rich text), a ``str`` (shown in the cell's font),
        or a ``(text, parts)`` pair, ``parts`` a dict of ``bold``, ``italic``, ``strike``, ``underline`` (``True``, or
        ``"double"``...), ``vertical_align`` (``"superscript"`` or ``"subscript"``), ``font_name``, ``font_size`` (1 to
        409), ``font_color`` (``"RRGGBB"``), ``family`` (0 to 14), ``charset`` (0 to 255) and ``scheme`` (``"major"``,
        ``"minor"``, ``"none"``): ``ws.set_rich_text("A1", ["plain ", ("bold red", {"bold": True, "font_color": "C00000"})])``.
        A part a run leaves out is not set. The text goes to the shared strings as one item with runs, reused when
        identical; a run without text is dropped, and no text at all clears the cell as ``""`` does. The phonetic
        runs of the string the cell held stay when the text is the same. ``set_value`` over a rich cell writes plain
        text. A font Excel would not write raises ``ValueError`` (``TypeError`` for an unknown part or another type); a
        cell ``set_value`` refuses raises ``XlsxError``. A refusal changes nothing.
        """

    def set_formula(
        self, cell: _CellAddress, formula: str, *, stored: bool = False, spill: bool | str = False
    ) -> None:
        """Writes a formula into ``cell``, as Excel displays it after its ``=`` (an ``=`` is accepted).

        ``stored`` takes the form the file stores (``_xlfn.XLOOKUP(...)``); ``spill`` writes a dynamic array
        formula that spills from the cell, over a range whose other cells are empty, which Google Sheets takes from
        the file: ``True`` for its result's range (``SORT(A2:A10)``), or the most the data can fill
        (``UNIQUE(A2:A10)``), when the formula gives it or the calculation sizes it; or the range (``"J2:J5"``).
        ``spill=True`` on a formula that gives no size and is not calculated is stored on its cell alone, which
        Google Sheets shows as one value: it raises an ``XlsxWarning`` naming the cell, to be written with
        ``spill="J2:J5"``. A formula Excel would repair
        (``IF(B2>0;1;0)``, ``B2*``, ``IF(1,2,3,4)``) raises ``ValueError``, and so does one that names a sheet the
        workbook lacks (``Nope!B2``; ``#REF!`` stays accepted) or writes a sheet name with a space without its quotes
        (``Q1 data!B2`` for ``'Q1 data'!B2``); another workbook's sheet (``[1]Sheet1!A1``) is not checked. The names
        of functions are not checked. Written without a cached value, the workbook is
        calculated on open. A formula whose function is not computed leaves the cell ``None``, or at the value it
        held, until Excel calculates (``Workbook.recalculate().skipped`` lists it).
        """

    def write(self, cell: _CellAddress, rows: Sequence[Sequence[_Input]]) -> None:
        """Writes ``rows`` from ``cell`` down and right, each value as ``set_value`` writes it.

        A row shorter than another leaves the cells after it as they are.
        """

    def clear(self, range: str, *, contents: bool = True, formats: bool = False) -> None:
        """Clears ``range`` (``"A1:C10"``, ``"B3"``, ``"A:C"``, ``"2:5"``): its contents, its formats, or both.

        The formats of whole columns or rows go from the columns or rows themselves too; on a range, a cell the sheet
        does not write under a styled row or column is written with the default format, at most 1,000,000 of them
        (``XlsxError`` past that). A whole array formula is removed; part of one raises ``XlsxError``.
        """

    def set_number_format(self, range: str, code: str) -> None:
        """Sets the number format code (``"0.00"``, ``"yyyy-mm-dd"``) of every cell of ``range``.

        A code that would add a custom format to a workbook holding 200 raises ``XlsxError``: Excel keeps only the
        first 200 to 250, depending on its language, and shows the cells of the others as General.
        """

    def set_style(
        self,
        range: str,
        *,
        bold: bool | None = None,
        italic: bool | None = None,
        underline: bool | None = None,
        strike: bool | None = None,
        font_name: str | None = None,
        font_size: float | None = None,
        font_color: str | None = None,
        fill: str | None = None,
        border: str | None = None,
        border_color: str | None = None,
        border_left: str | None = None,
        border_right: str | None = None,
        border_top: str | None = None,
        border_bottom: str | None = None,
        border_diagonal: str | None = None,
        border_left_color: str | None = None,
        border_right_color: str | None = None,
        border_top_color: str | None = None,
        border_bottom_color: str | None = None,
        border_diagonal_color: str | None = None,
        border_diagonal_up: bool | None = None,
        border_diagonal_down: bool | None = None,
        horizontal: str | None = None,
        vertical: str | None = None,
        wrap_text: bool | None = None,
        shrink_to_fit: bool | None = None,
        indent: int | None = None,
        text_rotation: int | None = None,
        reading_order: int | None = None,
        number_format: str | None = None,
        font_vertical_align: Literal["superscript", "subscript", "baseline"] | None = None,
        locked: bool | None = None,
        hidden: bool | None = None,
        reset: Sequence[Literal["font", "fill", "border", "alignment", "protection", "number_format"]] | None = None,
    ) -> None:
        """Changes the parts of the style of every cell of ``range`` that are given; ``None`` leaves one as it is.

        Colours are ``"RRGGBB"``; ``fill`` is a solid fill, ``border`` the style of the four sides (``"thin"``,
        ``"medium"``, ``"thick"``, ``"double"``, ``"none"``...) and ``border_color`` their colour. One side takes
        ``border_left``, ``border_right``, ``border_top``, ``border_bottom`` (and ``border_diagonal``, drawn up
        and/or down with ``border_diagonal_up`` / ``border_diagonal_down``), each with its own ``..._color``: a side
        no key names keeps what the cell has, a side key wins over ``border`` for that side, ``"none"`` clears a
        side. ``border_color`` colours every side the call writes that has no colour of its own; a side written
        without a colour is automatic. ``indent`` is 0 to 250 steps (a step is three spaces; on a general alignment
        it makes it left, as Excel's Increase Indent does), ``text_rotation`` 0-180 degrees (as the alignment reads
        it) or 255 for vertical text, ``reading_order`` 0, 1 or 2, ``shrink_to_fit`` a flag (Excel takes it or
        ``wrap_text``: one written on takes the other off, both on is refused). ``border_diagonal="none"`` clears
        the directions too. ``font_vertical_align`` is ``"superscript"``, ``"subscript"`` or ``"baseline"`` (neither);
        ``locked`` and ``hidden`` are the protection of the cell, which counts once the sheet is protected.

        Parts go back to their default: ``fill="none"`` takes the fill away, ``font_color="auto"`` puts Excel's
        automatic colour back, and ``reset`` is a list of whole parts (``"font"``, ``"fill"``, ``"border"``,
        ``"alignment"``, ``"protection"``, ``"number_format"``) put back to what the workbook's first cell format says (the
        default of a cell without style, which ``clear(formats=True)`` gives back) before the other keys of the call
        are written, so
        ``reset=["alignment"], horizontal="center"`` replaces the alignment. The cell's named style stays. A
        conditional format takes none of these. Identical style records
        are reused, others appended. Whole columns (``"A:C"``) or rows (``"2:5"``) take the style themselves, so a cell typed later takes
        it; a range of cells writes at most 1,000,000 of them, whole rows at most 100,000 rows (``XlsxError`` past
        either).
        """

    def copy_style(self, from_cell: _CellAddress, to_range: str) -> None:
        """Gives every cell of ``to_range`` the whole style of ``from_cell``.

        ``from_cell`` is one cell, ``"A1"`` (this sheet), or ``"Template!A1"`` / ``"'My Sheet'!A1"`` for a cell of
        another sheet of this workbook: every cell of ``to_range`` takes its style, and ``to_range`` is a range, whole
        columns or rows as ``set_style`` takes them. It is also a range, ``"A5:H5"`` or ``"Template!A5:H9"``: then
        ``to_range`` is a range of the same shape or a whole multiple of it in each direction
        (``ws.copy_style("A5:H5", "A20:H22")``) and each target cell takes the style of the source cell at the same
        offset, the pattern tiling as Excel's paste of formats does; any other shape, whole rows or columns as a
        range source, and whole rows or columns as the target of a range source raise ``XlsxError`` (``ValueError``)
        naming both shapes. Source and target may overlap: the result is the source as it was before the call.

        The cells point at the source's style record, so its number format, font, fill, border, alignment,
        protection, quote prefix and named cell style all come along and no record is added; a source cell the
        sheet does not write gives its row's or its column's style. Values are not touched, nor are merged ranges and
        conditional formats, which are not part of a cell's style. A cell of another workbook
        (``"[Book.xlsx]Sheet1!A1"``) raises ``XlsxError``: a style is copied inside one workbook. At most 1,000,000
        cells at once.
        """

    def import_csv(
        self, source: str | bytes | os.PathLike[str], *, at: _CellAddress = "A1", infer: bool = True
    ) -> None:
        """Writes a CSV from the cell ``at``: ``source`` is a ``str`` (the CSV text itself), ``bytes`` (its UTF-8) or a
        ``pathlib.Path`` (the file that holds it).

        A file is a ``pathlib.Path``: a one-line ``str`` that names an existing file or folder, or that ends in
        ``.csv``, ``.tsv`` or ``.txt`` and holds no ``,`` (a file name, maybe mistyped), raises ``ValueError`` asking
        for the ``Path``, so that a path is never written as a cell. One line of CSV text (``"a,b"``) is read.

        The rectangle it covers is written, an empty field clearing its cell. With ``infer``, a field is a number
        (digits with an optional ``-``, fraction and exponent: no ``+``, no bare ``.5``, no leading zero, at most 15
        significant digits), ``true`` / ``false`` in any case, a date ``YYYY-MM-DD`` with a time or not, else a str (a
        leading ``=`` included); without, every field is a str.
        """

    @property
    def used_range(self) -> str | None:
        """The smallest range holding every cell with a value or a formula (``"A1:F16"``), ``None`` for none.

        Read once. A chartsheet, dialogsheet or macrosheet has none, no merges and no comments; a read of its cells
        (``cell``, ``values``, ``cells``, ``to_csv``) raises ``XlsxError``.
        """

    @property
    def used_range_including_styled(self) -> str | None:
        """The smallest range holding every cell with a value, a formula or a style of its own (``"A1:F16"``).

        As Excel's ``UsedRange`` and openpyxl's ``dimensions`` read a sheet: a bordered empty table body is in it.
        ``used_range`` stays the range of the values. ``None`` for a sheet without such a cell. Not stored: read at
        each call.
        """

    def cell(self, cell: _CellAddress) -> Cell:
        """The cell at an A1 reference (``"B3"``) or a 0-based ``(row, column)``.

        A cell the sheet does not write reads as empty. A chartsheet, dialogsheet or macrosheet raises
        ``XlsxError``; a reference that names no cell ``ValueError``, a position outside the sheet
        ``IndexError``.
        """

    def values(self, range: str, text: bool = False) -> list[list[_Value]] | list[list[str]]:
        """The values of ``range``, one list per row, in one native call.

        ``range`` is ``"A1:C10"``, ``"B3"``, whole columns ``"A:C"`` or rows ``"2:5"`` (clipped to the used
        range). Numbers are ``float`` (dates too: serial days), errors ``CellError``, an empty cell ``None``.
        With ``text``, the displayed texts, ``""`` for an empty cell.
        """

    def cells(self, range: str, include_styled: bool = False) -> list[Cell]:
        """The cells of ``range`` that hold a value or a formula, row by row.

        With ``include_styled``, the cells the sheet writes with a style of its own and no value too (a bordered
        empty table body), and whole columns or rows are clipped to ``used_range_including_styled``. A cell the
        sheet does not write is never listed, even under a styled row or column: the style of a whole row or column
        is in ``row_dimensions`` and ``column_dimensions``.
        """

    @property
    def tables(self) -> list[Table]:
        """The tables of the sheet.

        The list is read at each access: read it again after an edit.
        """

    def add_table(
        self,
        name: str,
        range: str,
        *,
        style: str | None = None,
        totals_row: bool = False,
        first_column: bool = False,
        last_column: bool = False,
        row_stripes: bool = True,
        column_stripes: bool = False,
    ) -> None:
        """Makes a table of ``range``: its first row holds the name of each column, with the filter buttons.

        Each header cell is a plain text, not empty, unique in any case; the cells are not changed. ``style`` is
        a table style (``TableStyleMedium2`` by default, ``TableStyleLight1`` to 21, ``Medium1`` to 28,
        ``Dark1`` to 11, or one the workbook defines). ``totals_row`` adds the totals row under the range.
        Raises ``XlsxError`` for a header that is empty, not text or repeated, a name a table or a defined name
        has, and a range that meets another table, a merged range, an array formula or the sheet's own filter.
        """

    def resize_table(self, name: str, range: str) -> None:
        """Gives the table the cells of ``range``, which starts where the table does.

        A column added takes the text of its header cell, or ``Column1``...; a row added takes the formula of each
        calculated column; a column taken off drops its column, and the formulas that named it read ``#REF!``;
        cells that leave the table keep their content. A table with a totals row is refused.
        """

    def rename_table(self, old: str, new: str) -> None:
        """Renames the table; every formula that names it follows."""

    def rename_table_column(self, table: str, old: str, new: str) -> None:
        """Renames a column: its header cell, the column and every structured reference to it (cells, calculated
        columns, names, conditional formats, validations, charts).
        """

    def set_table_style(self, name: str, style: str | None) -> None:
        """Gives the table a style, or none with ``None``."""

    def set_totals_row(self, name: str, on: bool = True) -> None:
        """Turns the totals row on (written under the table: ``Total`` in the first column, a ``SUBTOTAL`` in the
        last, a sum of numbers or else a count) or off (the row is cleared). The row under the table must be free.
        """

    def set_table_total(self, table: str, column: str, function: str) -> None:
        """Chooses what the totals row of ``table`` shows under ``column``: ``"none"``, ``"sum"``, ``"average"``,
        ``"count"``, ``"countNums"``, ``"max"``, ``"min"``, ``"stdDev"``, ``"var"`` (the ``SUBTOTAL`` Excel writes),
        or a formula that starts with ``=``. The table needs its totals row; the column's label is replaced.
        """

    def add_note(
        self,
        cell: str | tuple[int, int],
        author: str,
        text: str,
        *,
        width: float | None = None,
        height: float | None = None,
    ) -> None:
        """Puts a note on ``cell`` (text only, in the font Excel gives notes, hidden until hovered). A cell that holds
        a note has its text replaced; one that holds a thread is refused. ``width`` and ``height`` (points, both or
        neither) size its box, as ``set_note_size`` does; Excel's default box is 108 by 59.25 points. An empty text,
        one over 32,767 characters and a thread on the cell raise ``XlsxError``. Google Sheets shows a note of an
        ``.xlsx`` it did not convert as a comment; for a discussion, use ``add_thread``.
        """

    def add_thread(
        self,
        cell: str | tuple[int, int],
        author: str,
        text: str,
        at: datetime.datetime | str | None = None,
        *,
        width: float | None = None,
        height: float | None = None,
    ) -> None:
        """Starts a comment thread, with a person for ``author`` and the note copy that older Excel and Google Sheets
        read. ``at`` dates it, in UTC: a ``datetime`` with a time zone is converted, one without is taken as UTC; a string, as ``Comment.date`` gives, is read as ISO 8601.
        Without ``at`` the clock is read, so only a call that passes it writes the same bytes twice. ``width`` and
        ``height`` size the box of the note copy, as for ``add_note``.

        Excel shows the thread. Google Sheets, on an ``.xlsx`` it did not convert, shows the copy, whose text is
        written so that it reads the authors, the dates and the replies. When Excel saves the file it writes its own
        notice in every copy, and when Google saves it, it replaces every thread by a note: see the limitation
        ``xlsx-threads-google-sheets``.
        """

    def set_note_size(self, cell: str | tuple[int, int], width: float, height: float) -> None:
        """Sizes the box of the note on ``cell`` (a note, or a thread's note copy): ``width`` and ``height`` in
        points, from above 0 to 4000. The box keeps its top-left corner; its anchor, which Excel draws it from, is
        measured on the sheet's column widths and row heights. A size out of range raises ``ValueError``, a cell with
        no note ``XlsxError``.
        """

    def reply(
        self, cell: str | tuple[int, int], author: str, text: str, at: datetime.datetime | str | None = None
    ) -> None:
        """Adds a reply to the thread on ``cell``; ``at`` as in ``add_thread``. A thread that Google Sheets saved as a
        note becomes a thread of Excel again, as it does when it is edited, resolved or loses a reply;
        ``Workbook.repair_threads`` does it for every thread.
        """

    def edit_comment(self, cell: str | tuple[int, int], text: str) -> None:
        """Changes the text of the note on ``cell``, or of the first comment of its thread (the replies stay)."""

    def resolve(self, cell: str | tuple[int, int], resolved: bool = True) -> None:
        """Resolves the thread on ``cell``, or reopens it."""

    def remove_comment(self, cell: str | tuple[int, int]) -> None:
        """Removes the note on ``cell``, or the thread with its replies, its note copy and its shape."""

    def remove_reply(self, cell: str | tuple[int, int], index: int) -> None:
        """Removes reply ``index`` (from 0, by date) of the thread on ``cell``."""

    def remove_table(self, name: str) -> None:
        """Removes the table: its cells stay, and the formulas that named it read the cells (``Sales[Qty]`` is
        ``$B$2:$B$4``), as Convert to Range does, but the table's banding and header look is not baked into the cells.
        """

    @property
    def validations(self) -> list[Validation]:
        """The data validation rules of the sheet.

        The list is read at each access: read it again after an edit.
        """

    def set_validation(
        self,
        range: str,
        type: Literal["any", "whole", "decimal", "list", "date", "time", "textLength", "custom"],
        *,
        operator: str | None = None,
        value: int | float | str | datetime.date | datetime.time | None = None,
        value2: int | float | str | datetime.date | datetime.time | None = None,
        between: tuple[int | float | str, int | float | str] | None = None,
        allow_blank: bool = True,
        dropdown: bool = True,
        show_input: bool = True,
        show_error: bool = True,
        error_style: Literal["stop", "warning", "information"] = "stop",
        input_title: str | None = None,
        input_message: str | None = None,
        error_title: str | None = None,
        error_message: str | None = None,
    ) -> None:
        """Makes a validation rule over the cells of ``range`` (``"B2:B10"``, ``"B2:B4 B8:B10"``).

        ``between`` gives the two bounds of ``between``; else ``operator`` (``between``, ``notBetween``, ``equal``,
        ``notEqual``, ``lessThan``, ``lessThanOrEqual``, ``greaterThan``, ``greaterThanOrEqual``) and ``value``
        (``value2``). A value is a number, a date (``"2026-01-01"``), a time, or a formula after ``=``
        (``"=TODAY()"``); a list is ``"a,b,c"`` (at most 255 characters) or ``"=$D$1:$D$5"``; a custom rule is a
        formula. A rule over exactly the cells of an existing one replaces it; one that only shares some of them
        raises ``XlsxError`` (remove the old one first). Titles are at most 32 characters, messages 255. A formula
        that names a sheet the workbook lacks, or a spaced sheet name without its quotes, raises ``ValueError``.
        """

    def remove_validation(self, range: str) -> None:
        """Removes the validation of exactly the cells of ``range``."""

    @property
    def hyperlinks(self) -> list[Hyperlink]:
        """The hyperlinks of the sheet, in the order of the file."""

    def set_hyperlink(
        self,
        range: str,
        target: str | None = None,
        *,
        location: str | None = None,
        tooltip: str | None = None,
        display: str | None = None,
    ) -> None:
        """Makes a hyperlink over the cells of ``range`` (a cell, or a rectangle such as a merged area).

        ``target`` is an address outside the workbook, written as the file stores it (``"https://..."``,
        ``"mailto:ann@example.org"``, a file; no scheme is added), kept in a relationship of the sheet that a
        replaced or removed link takes with it. ``location`` is a place of the workbook (``"Sheet2!A1"``,
        ``"'My Sheet'!B2:C3"``, a defined name; a target of ``"#Sheet2!A1"`` is one too), or with a ``target`` a place
        in the other file. ``tooltip`` is at most 255 characters. A link over exactly these cells is replaced; one
        that shares only some of them, a location that names a sheet the workbook lacks, and a link that leads
        nowhere raise ``XlsxError``. The cells' values and styles stay as they are: set the text and the look of a
        link yourself.
        """

    def remove_hyperlink(self, range: str) -> None:
        """Removes the hyperlinks that lie within the cells of ``range``; one that reaches beyond them, or none,
        raises ``XlsxError``.
        """

    @property
    def conditional_formats(self) -> list[ConditionalFormat]:
        """The conditional formats of the sheet, one per rule; a kind this library does not write reads as
        ``other:<type>``.

        The list is read at each access: read it again after an edit.
        """

    def add_conditional_format(
        self,
        range: str,
        rule: Literal[
            "cellIs",
            "expression",
            "containsText",
            "notContainsText",
            "beginsWith",
            "endsWith",
            "duplicateValues",
            "uniqueValues",
            "top10",
            "aboveAverage",
            "colorScale",
            "dataBar",
            "iconSet",
        ],
        *,
        operator: str | None = None,
        value: int | float | str | None = None,
        value2: int | float | str | None = None,
        formula: str | None = None,
        text: str | None = None,
        rank: int = 10,
        percent: bool = False,
        bottom: bool = False,
        below: bool = False,
        equal: bool = False,
        colors: list[str] | None = None,
        color: str | None = None,
        icons: str | None = None,
        thresholds: list[int | float | str] | None = None,
        threshold_type: Literal["percent", "num", "percentile", "formula"] = "percent",
        reverse: bool = False,
        show_value: bool = True,
        bold: bool | None = None,
        italic: bool | None = None,
        underline: bool | None = None,
        strike: bool | None = None,
        font_color: str | None = None,
        fill: str | None = None,
        border: str | None = None,
        border_color: str | None = None,
        border_left: str | None = None,
        border_right: str | None = None,
        border_top: str | None = None,
        border_bottom: str | None = None,
        border_left_color: str | None = None,
        border_right_color: str | None = None,
        border_top_color: str | None = None,
        border_bottom_color: str | None = None,
        number_format: str | None = None,
        stop_if_true: bool = False,
    ) -> None:
        """Adds a conditional format over ``range``: the rule and what it changes (the style parts).

        Its priority is the largest of the sheet plus one. ``expression`` is a formula relative to the top-left
        cell of the range (of all its areas together, for a range of several); a colour scale takes two or three
        colours (``RRGGBB``, lowest first) and a data bar a colour, neither a style. Both are anchored on ``thresholds`` of ``threshold_type``: one per colour for a
        scale, two for a bar, the first possibly ``"min"`` and the last ``"max"`` (``[-3, 0, 3]`` with ``"num"``,
        ``["min", 0, "max"]``, a bar ``[0, 1]``); left out, Excel's defaults (lowest, 50th percentile, highest). An
        icon set (``icons``: ``3Arrows``, ``3TrafficLights1``, ``4Rating``, ``5Quarters``...
        the 17 sets of ECMA-376) takes one threshold fewer than its icons (``thresholds``, of ``threshold_type``;
        even percents when left out), ``reverse`` and ``show_value``, no style. Another rule raises ``ValueError``
        for ``thresholds``. A formula (``formula``, a value or a threshold after ``=``) that names a sheet the workbook
        lacks, or a spaced sheet name without its quotes, raises ``ValueError``. A border style takes one side alone
        (``border_bottom`` with ``border_bottom_color``, as ``set_style`` does), not the diagonal. Raises ``XlsxError`` for a style with a font name, size or alignment.

        ``stop_if_true`` writes Excel's "Stop If True": where this rule holds, the rules after it (a higher priority
        number) do not format the cell too; read back as ``ConditionalFormat.stop_if_true``. A colour scale, a data
        bar or an icon set with ``stop_if_true=True`` raises ``XlsxError`` (Excel greys the option out), and nothing
        changes.
        """

    def remove_conditional_format(self, range: str, priority: int | None = None) -> None:
        """Removes the conditional formats over exactly the cells of ``range`` (required); ``priority`` narrows it to the one
        of that priority.
        """

    @property
    def merged_ranges(self) -> list[str]:
        """The merged ranges, ``["A1:J1", ...]``."""

    @property
    def sheet_format(self) -> SheetFormat:
        """What the sheet says about the columns and rows it does not name: default width and height, whether
        unwritten rows are hidden, the deepest outline levels.
        """

    @property
    def column_dimensions(self) -> list[ColumnDimension]:
        """The ``col`` runs the sheet writes, in order. Widths are characters, as ``set_column_width`` takes them;
        nothing is measured in pixels.
        """

    def column_dimension(self, columns: str) -> ColumnDimension:
        """The columns ``columns`` names (``"B"`` or ``"A:C"``). A column no run names reads as unwritten (width
        ``None``). Columns that do not read alike raise.
        """

    @property
    def row_dimensions(self) -> list[RowDimension]:
        """The rows the sheet writes with a height, a state, an outline level or a style of their own, by row."""

    def row_dimension(self, rows: str) -> RowDimension:
        """The rows ``rows`` names (``"3"`` or ``"2:5"``, 1-based labels), in points; ``.row`` and ``.last`` of the result
        are 0-based. A row of a ``zero_height`` sheet that is not written reads hidden. Rows that do not read alike
        raise.
        """

    @property
    def hidden_rows(self) -> list[HiddenRow]:
        """The hidden rows, in order, each with who hid it: ``"manual"`` (by hand or a collapsed group: ``SUBTOTAL``
        1-11 count it) or ``"filter"`` (under a filter with a criterion: no ``SUBTOTAL`` counts it).
        """

    @property
    def comments(self) -> list[Comment]:
        """The notes and comment threads, by cell, row by row. A note in the text form Google Sheets saves a thread in
        is that thread. Who wrote a thread typed in Excel is lost once Google saved it: its authors are ``None``.
        """

    @property
    def page_setup(self) -> PageSetup:
        """The page setup: margins, paper, scale, header and footer, breaks, print area and titles."""

    def to_csv(self, *, raw: bool = False, delimiter: str = ",", bom: bool = False) -> str:
        """The sheet as CSV, from A1 to the end of the used range, CRLF line ends, RFC 4180 quoting.

        The displayed texts (what Excel's CSV export writes), or the stored values with ``raw`` (the
        shortest number, dates as serials, ``TRUE`` / ``FALSE``, error codes). ``bom`` starts the text with
        a byte order mark.
        """

class Cell:
    """A cell, read by its address: a snapshot an edit does not change, its attributes read only."""

    @property
    def ref(self) -> str:
        """The A1 reference, `B3`."""

    @property
    def hyperlink(self) -> Hyperlink | None:
        """The hyperlink over the cell, or ``None``."""

    @property
    def row(self) -> int:
        """The 0-based row."""

    @property
    def column(self) -> int:
        """The 0-based column."""

    @property
    def value(self) -> _Value:
        """``float``, ``str``, ``bool``, ``CellError`` or ``None``; for a formula, the value its producer cached."""

    @property
    def formula(self) -> str | None:
        """The formula as Excel displays it after its ``=`` (``XLOOKUP(...)``, a shared member's moved form)."""

    @property
    def stored_formula(self) -> str | None:
        """The formula as the file stores it (``_xlfn.XLOOKUP(...)``)."""

    @property
    def formula_kind(self) -> Literal["shared", "array", "data_table"] | None:
        """The kind of the cell's formula, or of the array formula or data table whose range holds the cell;
        ``None`` for a plain formula or none.
        """

    @property
    def array_range(self) -> str | None:
        """The range of the array formula or data table the cell is in."""

    @property
    def stale(self) -> bool:
        """Whether the cached value of the formula, or of the array formula whose range holds the cell, may be out
        of date.

        A formula computed by an edit in automatic mode is not stale, in a new workbook as in an opened one; a formula
        not computed yet, one the evaluator cannot compute, a volatile one and any in manual mode after an edit are.
        """

    @property
    def number_format(self) -> str:
        """The number format code, a built-in id resolved."""

    @property
    def text(self) -> str:
        """The value as Excel displays it in a column wide enough for it, en-US."""

    @property
    def style(self) -> Style:
        """The resolved style."""

    @property
    def datetime(self) -> datetime.datetime | None:
        """The number as a date and time when its format shows a date, a time or both (not a duration)."""

    @property
    def duration(self) -> datetime.timedelta | None:
        """The number as a duration when its format shows one (``[h]:mm``, ``[mm]:ss``); ``None`` when negative."""

    @property
    def runs(self) -> list[RichRun]:
        """The runs of a rich text cell (a shared string or an inline string with runs), each with the font parts it
        names; ``[]`` for any other cell. ``value`` holds their text joined.
        """

class RichRun:
    """A run of rich text: its text and the font parts it names; a part it leaves out is not set (``False``,
    ``None``), and the cell's font shows.
    """

    def __init__(
        self,
        text: str,
        *,
        bold: bool = ...,
        italic: bool = ...,
        strike: bool = ...,
        underline: bool | str = ...,
        vertical_align: Literal["superscript", "subscript"] = ...,
        font_name: str = ...,
        font_size: float = ...,
        font_color: str = ...,
        family: int = ...,
        charset: int = ...,
        scheme: Literal["major", "minor", "none"] = ...,
    ) -> None: ...
    @property
    def text(self) -> str:
        """The text of the run."""
    @property
    def font(self) -> Font:
        """The font parts the run names; ``color`` is as the file says it (``source`` ``"rgb"``, ``"theme"``..)."""

    @property
    def family(self) -> int | None:
        """The font family (``2`` for a sans serif font such as Calibri), or ``None``."""

    @property
    def charset(self) -> int | None:
        """The character set (``1`` for the default one), or ``None``."""

    @property
    def scheme(self) -> Literal["major", "minor", "none"] | None:
        """The theme font the run follows (``"minor"`` the body font), or ``None``."""

class Recalculation:
    """What a calculation did."""

    @property
    def computed(self) -> int:
        """The formulas calculated."""

    @property
    def changed(self) -> int:
        """The cells whose cached value changed, spilled cells included."""

    @property
    def skipped(self) -> list[tuple[str, str]]:
        """The formulas that keep their old value: ``("Sheet1!B2", "INDIRECT is not computed yet")``."""

    @property
    def cycles(self) -> list[list[str]]:
        """The circular references found, each a list of cells such as ``"Sheet1!A1"``."""

class Comment:
    """A note or a comment thread on a cell."""

    @property
    def ref(self) -> str:
        """The cell, ``"C3"``."""

    @property
    def kind(self) -> Literal["note", "thread"]:
        """``"note"`` for a note, ``"thread"`` for a threaded comment."""
    @property
    def author(self) -> str | None:
        """Whoever wrote it, ``None`` when the file names nobody."""

    @property
    def date(self) -> str | None:
        """When it was written, ISO 8601 as stored: threads only."""

    @property
    def text(self) -> str:
        """The text of the note, or of the first comment of the thread."""
    @property
    def resolved(self) -> bool:
        """Whether the thread is marked resolved; always ``False`` for a note."""
    @property
    def replies(self) -> list[Reply]:
        """The replies of a thread, by date."""

class Reply:
    """A reply in a comment thread."""

    @property
    def author(self) -> str | None:
        """Whoever wrote it, ``None`` when the file names nobody."""
    @property
    def date(self) -> str | None:
        """When it was written, ISO 8601 as stored, ``None`` when unset."""
    @property
    def text(self) -> str:
        """The text of the reply."""

class Color:
    """A colour of a style resolved to RGB, with where it comes from."""

    @property
    def rgb(self) -> str | None:
        """``"RRGGBB"``, ``None`` for an automatic colour or one that cannot be resolved."""

    @property
    def source(self) -> Literal["rgb", "theme", "indexed", "auto"]:
        """Where the colour comes from: ``"rgb"``, ``"theme"``, ``"indexed"`` or ``"auto"``; ``rgb`` is resolved whatever it is."""
    @property
    def index(self) -> int | None:
        """The theme index (0 ``lt1``, 1 ``dk1``, 2 ``lt2``, 3 ``dk2``, 4-9 accents, 10-11 links) or palette index."""

    @property
    def tint(self) -> float:
        """-1.0 (black) to 1.0 (white), already applied to ``rgb``."""

class Font:
    """The font of a style."""

    @property
    def name(self) -> str | None:
        """The font name (``"Calibri"``), ``None`` when the font writes none."""
    @property
    def size(self) -> float | None:
        """In points."""

    @property
    def bold(self) -> bool:
        """Whether the font is bold."""
    @property
    def italic(self) -> bool:
        """Whether the font is italic."""
    @property
    def underline(self) -> str | None:
        """``"single"``, ``"double"``, ``"singleAccounting"`` or ``"doubleAccounting"``."""

    @property
    def strike(self) -> bool:
        """Whether the text is struck through."""
    @property
    def vertical_align(self) -> Literal["superscript", "subscript"] | None:
        """``"superscript"`` or ``"subscript"``, else ``None``."""
    @property
    def color(self) -> Color | None:
        """The colour of the text, ``None`` when the font writes none."""

class GradientStop:
    """A stop of a gradient fill."""

    @property
    def position(self) -> float:
        """Where the stop sits along the gradient, 0.0 to 1.0."""
    @property
    def color(self) -> Color | None:
        """The colour at the stop, ``None`` when it writes none."""

class Fill:
    """A pattern fill (``kind == "pattern"``) or a gradient (``kind == "gradient"``)."""

    @property
    def kind(self) -> Literal["pattern", "gradient"]:
        """``"pattern"`` for a pattern or solid fill, ``"gradient"`` for a gradient."""
    @property
    def pattern(self) -> str | None:
        """``"none"``, ``"solid"``, ``"gray125"``...; ``None`` for a gradient."""

    @property
    def foreground(self) -> Color | None:
        """The colour of a pattern (the colour of a solid fill), ``None`` for a gradient or when not set."""
    @property
    def background(self) -> Color | None:
        """The background colour behind a pattern, ``None`` for a gradient or when not set."""
    @property
    def gradient_type(self) -> Literal["linear", "path"] | None:
        """``"linear"`` or ``"path"`` for a gradient, ``None`` for a pattern."""
    @property
    def degree(self) -> float:
        """The angle of a linear gradient in degrees; 0 for a pattern."""
    @property
    def left(self) -> float:
        """The left edge of a path gradient's focus, 0.0 to 1.0."""
    @property
    def right(self) -> float:
        """The right edge of a path gradient's focus, 0.0 to 1.0."""
    @property
    def top(self) -> float:
        """The top edge of a path gradient's focus, 0.0 to 1.0."""
    @property
    def bottom(self) -> float:
        """The bottom edge of a path gradient's focus, 0.0 to 1.0."""
    @property
    def stops(self) -> list[GradientStop]:
        """The colour stops of a gradient, as ``GradientStop``; ``[]`` for a pattern."""

class BorderSide:
    """A side of a border."""

    @property
    def style(self) -> str:
        """``"none"``, ``"thin"``, ``"medium"``, ``"double"``..."""

    @property
    def color(self) -> Color | None:
        """The colour of the line, ``None`` when the side writes none (automatic)."""

class Border:
    """The borders of a style."""

    @property
    def left(self) -> BorderSide:
        """The left side."""
    @property
    def right(self) -> BorderSide:
        """The right side."""
    @property
    def top(self) -> BorderSide:
        """The top side."""
    @property
    def bottom(self) -> BorderSide:
        """The bottom side."""
    @property
    def diagonal(self) -> BorderSide:
        """The diagonal line; ``diagonal_up`` and ``diagonal_down`` tell which of the two it draws."""
    @property
    def diagonal_up(self) -> bool:
        """Whether the diagonal rises from the bottom left to the top right."""
    @property
    def diagonal_down(self) -> bool:
        """Whether the diagonal falls from the top left to the bottom right."""

class Alignment:
    """The alignment of a style."""

    @property
    def horizontal(self) -> str:
        """``"general"``, ``"left"``, ``"center"``, ``"right"``, ``"fill"``, ``"justify"``..."""

    @property
    def vertical(self) -> str:
        """``"top"``, ``"center"``, ``"bottom"``, ``"justify"`` or ``"distributed"``."""

    @property
    def wrap_text(self) -> bool:
        """Whether a long text wraps onto several lines in the cell."""
    @property
    def shrink_to_fit(self) -> bool:
        """Whether the text shrinks to fit the width of the cell."""
    @property
    def indent(self) -> int:
        """The indent in steps of three spaces, 0 for none."""
    @property
    def text_rotation(self) -> int:
        """Degrees: 0-90 counterclockwise, 91-180 clockwise (90 less), 255 for vertical text."""

    @property
    def reading_order(self) -> int:
        """0 from the content, 1 left to right, 2 right to left."""

class Protection:
    """The protection of a style."""

    @property
    def locked(self) -> bool:
        """Whether the cell is locked (it takes effect when the sheet is protected)."""
    @property
    def hidden(self) -> bool:
        """Whether the formula is hidden in the formula bar (it takes effect when the sheet is protected)."""

class Style:
    """The style of a cell, resolved: the theme and indexed colours turned into RGB.

    Read it by property path: ``cell.style.font.size``, ``.font.bold``, ``.font.color.rgb``, ``.fill.foreground.rgb``
    (a solid fill's colour, ``.fill.pattern`` says ``"solid"``), ``.border.bottom.style``, ``.border.bottom.color.rgb``,
    ``.alignment.horizontal``, ``.alignment.wrap_text``, ``.protection.locked``. A style is not a dict
    (``style["font"]`` raises ``TypeError``): ``to_dict()`` gives the record ``oxoffice xlsx cells --json`` prints.
    """

    def to_dict(self, compact: bool = False) -> dict[str, Any]:
        """The style as a dict, the ``style`` object of ``oxoffice xlsx cells --json`` (nested ``font``, ``fill``,
        ``border``, ``alignment``, ``protection``, colours as ``{"rgb", "source", "index", "tint"}``).

        ``compact=True`` gives the flat record of ``cells --json --compact``: only the parts that differ from the
        default, under the keyword names of ``Worksheet.set_style`` (``font_name`` and ``font_size`` always;
        ``bold``, ``italic``, ``underline``, ``strike``, ``font_vertical_align``, ``font_color`` ``"RRGGBB"`` (left out
        when it is the theme's text colour, ``theme`` 1 untinted: the round trip assumes the workbook's Normal font has it), ``fill`` ``"RRGGBB"`` for a solid fill, ``number_format`` unless
        ``"General"``, ``horizontal``, ``vertical``, ``indent``, ``wrap_text``, ``shrink_to_fit``, ``text_rotation``,
        ``reading_order``, ``border`` with ``border_color`` (the four sides when they are alike), else ``border_left`` ...
        ``border_bottom``, and ``border_diagonal``, each with ``border_<side>_color``, ``border_diagonal_up`` / ``_down``, ``locked`` (when false), ``hidden`` (when true)), so that
        ``ws.set_style(range, **record)`` writes it back when it is made of those parts. What ``set_style`` cannot
        write is told under a key of its own: ``underline_style`` (an underline other than ``"single"``),
        ``fill_pattern`` with ``fill_pattern_color`` / ``fill_pattern_background`` (a pattern other than solid),
        ``fill_gradient``, and ``style_name`` (unless it is the workbook's default cell style, whatever its name); pass them out before calling ``set_style``.
        """

    @property
    def number_format(self) -> str:
        """The number format code (``"General"``, ``"#,##0.00"``)."""
    @property
    def font(self) -> Font:
        """The font."""
    @property
    def font_size_inherited(self) -> bool:
        """``True`` when ``font.size`` is the workbook's first font's because the cell's font writes no ``sz``
        (Google Sheets' fonts); ``False`` when the font writes its size. ``font.size`` reads the same either way.
        """
    @property
    def fill(self) -> Fill:
        """The fill."""
    @property
    def border(self) -> Border:
        """The borders."""
    @property
    def alignment(self) -> Alignment:
        """The alignment."""
    @property
    def protection(self) -> Protection:
        """The protection."""
    @property
    def style_name(self) -> str | None:
        """The name of the cell style the record follows (``"Normal"``)."""

class PageMargins:
    """In inches."""

    @property
    def left(self) -> float:
        """The left margin in inches."""
    @property
    def right(self) -> float:
        """The right margin in inches."""
    @property
    def top(self) -> float:
        """The top margin in inches."""
    @property
    def bottom(self) -> float:
        """The bottom margin in inches."""
    @property
    def header(self) -> float:
        """The distance of the header from the top edge, in inches."""
    @property
    def footer(self) -> float:
        """The distance of the footer from the bottom edge, in inches."""

class HeaderFooter:
    """Each header and footer with its ``&`` codes, as stored."""

    @property
    def odd_header(self) -> str | None:
        """The header of odd pages, or of every page, with its ``&`` codes; ``None`` when unset."""
    @property
    def odd_footer(self) -> str | None:
        """The footer of odd pages, or of every page, with its ``&`` codes; ``None`` when unset."""
    @property
    def even_header(self) -> str | None:
        """The header of even pages (used when ``different_odd_even``); ``None`` when unset."""
    @property
    def even_footer(self) -> str | None:
        """The footer of even pages (used when ``different_odd_even``); ``None`` when unset."""
    @property
    def first_header(self) -> str | None:
        """The header of the first page (used when ``different_first``); ``None`` when unset."""
    @property
    def first_footer(self) -> str | None:
        """The footer of the first page (used when ``different_first``); ``None`` when unset."""
    @property
    def different_odd_even(self) -> bool:
        """Whether even pages have their own header and footer."""
    @property
    def different_first(self) -> bool:
        """Whether the first page has its own header and footer."""
    @property
    def scale_with_doc(self) -> bool:
        """Whether the header and footer scale with the page scaling."""
    @property
    def align_with_margins(self) -> bool:
        """Whether the header and footer align with the page margins."""

class PageBreak:
    """A manual or automatic page break."""

    @property
    def id(self) -> int:
        """The row or column number (from 1) the break follows."""

    @property
    def min(self) -> int:
        """The first column (or row) the break spans, 0 when unset."""
    @property
    def max(self) -> int:
        """The last column (or row) the break spans, 0 when unset."""
    @property
    def manual(self) -> bool:
        """Whether the user set the break, rather than the page layout."""

class PageSetup:
    """The page setup of a sheet, schema defaults filled."""

    @property
    def margins(self) -> PageMargins | None:
        """The margins, ``None`` when the sheet writes none."""
    @property
    def paper_size(self) -> int:
        """The paper as an Excel code (1 Letter, 9 A4...)."""
    @property
    def paper_width(self) -> str | None:
        """The paper width with its unit (``"210mm"``) when the sheet gives it instead of a size, else ``None``."""
    @property
    def paper_height(self) -> str | None:
        """The paper height with its unit (``"297mm"``) when the sheet gives it instead of a size, else ``None``."""
    @property
    def orientation(self) -> Literal["default", "portrait", "landscape"]:
        """``"default"`` (the printer's), ``"portrait"`` or ``"landscape"``."""
    @property
    def scale(self) -> int:
        """The print scale in percent, 100 by default; ignored when ``fit_to_page``."""
    @property
    def fit_to_page(self) -> bool:
        """Whether the sheet is fitted to ``fit_to_width`` by ``fit_to_height`` pages rather than scaled."""
    @property
    def fit_to_width(self) -> int:
        """The pages to fit across, 0 for no limit."""
    @property
    def fit_to_height(self) -> int:
        """The pages to fit down, 0 for no limit."""
    @property
    def first_page_number(self) -> int:
        """The number of the first page, used when ``use_first_page_number``."""
    @property
    def use_first_page_number(self) -> bool:
        """Whether the first page takes ``first_page_number`` rather than 1."""
    @property
    def page_order(self) -> Literal["downThenOver", "overThenDown"]:
        """``"downThenOver"`` or ``"overThenDown"``: how pages follow each other."""
    @property
    def black_and_white(self) -> bool:
        """Whether the sheet prints in black and white."""
    @property
    def draft(self) -> bool:
        """Whether the sheet prints in draft quality, without graphics."""
    @property
    def cell_comments(self) -> Literal["none", "asDisplayed", "atEnd"]:
        """How comments print: ``"none"``, ``"asDisplayed"`` or ``"atEnd"``."""
    @property
    def errors(self) -> Literal["displayed", "blank", "dash", "NA"]:
        """How cell errors print: ``"displayed"``, ``"blank"``, ``"dash"`` or ``"NA"``."""
    @property
    def horizontal_dpi(self) -> int:
        """The horizontal print resolution in dots per inch."""
    @property
    def vertical_dpi(self) -> int:
        """The vertical print resolution in dots per inch."""
    @property
    def copies(self) -> int:
        """The number of copies to print."""
    @property
    def horizontal_centered(self) -> bool:
        """Whether the content is centred between the left and right margins."""
    @property
    def vertical_centered(self) -> bool:
        """Whether the content is centred between the top and bottom margins."""
    @property
    def headings(self) -> bool:
        """Whether the row and column headings print."""
    @property
    def grid_lines(self) -> bool:
        """Whether the gridlines print."""
    @property
    def header_footer(self) -> HeaderFooter:
        """The headers and footers."""
    @property
    def row_breaks(self) -> list[PageBreak]:
        """The page breaks between rows, as ``PageBreak``."""
    @property
    def column_breaks(self) -> list[PageBreak]:
        """The page breaks between columns, as ``PageBreak``."""
    @property
    def print_area(self) -> str | None:
        """What the sheet's print area name refers to, as stored (``Budget!$A$1:$J$36``)."""

    @property
    def print_titles(self) -> str | None:
        """What the sheet's print titles name refers to, as stored (``Budget!$1:$2``), ``None`` when unset."""


def diff_json(
    old: object, new: object, sheets: list[str] | None = None, align: str = "auto", form: bool = False
) -> str: ...


class SheetFormat:
    """The sheet's defaults for what it does not name."""

    @property
    def default_column_width(self) -> float:
        """In characters, read as ``ColumnDimension.width`` is (a Mac default of 8.83203125 reads 8.14)."""
    @property
    def stored_default_column_width(self) -> float | None:
        """``defaultColWidth`` as the file writes it, in 256ths of a digit; ``None`` when the sheet writes none.
        Compare or copy this one between sheets: ``default_column_width`` is read through the digit of the Normal
        font, so the same file gives another number.
        """
    @property
    def default_row_height(self) -> float:
        """In points."""
    @property
    def custom_height(self) -> bool:
        """Whether ``default_row_height`` was set by hand (``customHeight``)."""
    @property
    def zero_height(self) -> bool:
        """Rows the sheet does not write are hidden."""
    @property
    def outline_level_column(self) -> int:
        """The deepest outline level of the columns, 0 for none."""
    @property
    def outline_level_row(self) -> int:
        """The deepest outline level of the rows, 0 for none."""
    @property
    def summary_below(self) -> bool:
        """A row group's summary row is below it."""
    @property
    def summary_right(self) -> bool:
        """A column group's summary column is right of it."""

class ColumnDimension:
    """A run of columns that share a ``col``; ``first`` and ``last`` are 0-based, both included."""

    @property
    def first(self) -> int:
        """The first column of the run, 0-based."""
    @property
    def last(self) -> int:
        """The last column of the run, 0-based, included."""
    @property
    def width(self) -> float | None:
        """In characters, under the rule of 5 pixels of padding on the digit of the Normal font at 96 dpi (7 pixels
        for Calibri 11 / Arial 10, 9 for Arial 12): exact for files written by ``set_column_width`` or by Windows
        Excel, approximate (about 0.2) for one Excel for Mac wrote on its own digit. ``None`` when the run writes
        none and the columns take the sheet's default.
        """
    @property
    def stored_width(self) -> float | None:
        """The file's own value, with the padding, in 256ths of a digit: exact."""
    @property
    def custom_width(self) -> bool:
        """Whether the width was set by hand (``customWidth``) rather than fitted by Excel."""
    @property
    def best_fit(self) -> bool:
        """Whether the width was fitted to the content (``bestFit``)."""
    @property
    def hidden(self) -> bool:
        """Whether the columns are hidden."""
    @property
    def outline_level(self) -> int:
        """The outline (group) level, 0 for none, up to 7."""
    @property
    def collapsed(self) -> bool:
        """Whether the group these columns close is collapsed."""
    @property
    def style(self) -> int:
        """The style record of the cells the sheet does not write, 0 for none."""

class RowDimension:
    """A row, 0-based."""

    @property
    def row(self) -> int:
        """The first row, 0-based (the binding's convention: A1-style labels go in, 0-based indexes come out, so
        ``row_dimension("3").row == 2``).
        """
    @property
    def last(self) -> int:
        """The last row asked for, 0-based; equal to ``row`` for a listed row."""
    @property
    def height(self) -> float | None:
        """In points; ``None`` when the row writes none and takes the sheet's default."""
    @property
    def custom_height(self) -> bool:
        """Whether the height was set by hand (``customHeight``) rather than fitted to the content."""
    @property
    def hidden(self) -> bool:
        """Whether the row is hidden, by hand or by a filter."""
    @property
    def hidden_by(self) -> str | None:
        """``"manual"`` or ``"filter"`` for a hidden row, else ``None``."""
    @property
    def outline_level(self) -> int:
        """The outline (group) level, 0 for none, up to 7."""
    @property
    def collapsed(self) -> bool:
        """Whether the group this row closes is collapsed."""
    @property
    def style(self) -> int | None:
        """The style record of the cells the row does not write, when the row has its own."""

class HiddenRow:
    """A hidden row, 0-based, and who hid it."""

    @property
    def row(self) -> int:
        """The hidden row, 0-based."""
    @property
    def by(self) -> str:
        """``"manual"`` or ``"filter"``."""


class Panes:
    """How a view is divided: ``kind`` is ``"frozen"`` (``rows`` and ``columns`` stay in view, ``top_left`` is the
    first cell that scrolls) or ``"split"`` (``x`` and ``y`` points from the top-left of the window).
    """

    @property
    def kind(self) -> str:
        """``"frozen"`` or ``"split"``."""
    @property
    def rows(self) -> int | None:
        """The rows kept in view above the split of a frozen view (0 for none); ``None`` for a split view."""
    @property
    def columns(self) -> int | None:
        """The columns kept in view left of the split of a frozen view (0 for none); ``None`` for a split view."""
    @property
    def top_left(self) -> str | None:
        """The first cell that scrolls (``"C3"``) of a frozen view; ``None`` for a split view."""
    @property
    def x(self) -> float | None:
        """The horizontal position of a split view, in points from the left of the window; ``None`` for a frozen view."""
    @property
    def y(self) -> float | None:
        """The vertical position of a split view, in points from the top of the window; ``None`` for a frozen view."""


class DefinedName:
    """A defined name."""

    @property
    def name(self) -> str:
        """The name, as written (``"TaxRate"``)."""
    @property
    def scope(self) -> str | None:
        """The sheet the name belongs to, ``None`` for a workbook name."""

    @property
    def refers_to(self) -> str:
        """What it refers to, as Excel displays it."""

    @property
    def hidden(self) -> bool:
        """Whether Excel keeps the name out of its Name Manager list."""
    @property
    def comment(self) -> str | None:
        """The comment on the name, ``None`` when it has none."""

class TableColumn:
    """A column of a table."""

    @property
    def name(self) -> str:
        """The header text of the column."""
    @property
    def formula(self) -> str | None:
        """The formula every cell of the column holds (a calculated column), as stored."""

    @property
    def total(self) -> str | None:
        """What the totals row shows: ``sum``, ``average``, ``count``..."""

class FilterOutcome:
    """The body rows after a filter call."""

    @property
    def shown(self) -> int:
        """The body rows left visible after the filter."""
    @property
    def hidden(self) -> int:
        """The body rows the filter hides."""

class ColumnFilter:
    """A column that has a criterion."""

    @property
    def column(self) -> int:
        """From 0, in the sheet."""

    @property
    def letter(self) -> str:
        """The column's name in the sheet (``"C"``)."""
    @property
    def header(self) -> str | None:
        """The displayed text of its header cell."""

    @property
    def criterion(self) -> Criterion:
        """The criterion the column filters by: a ``Values``, ``Compare``, ``Blanks``, ``NonBlanks`` or ``Other``."""

class AutoFilter:
    """An autofilter: the range (its first row is the header), the criteria of its columns and its last sort."""

    @property
    def range(self) -> str:
        """The cells of the filter, ``"A1:F40"``; its first row is the header."""
    @property
    def columns(self) -> list[ColumnFilter]:
        """The columns that have a criterion, as ``ColumnFilter``, in the order of the file."""
    @property
    def sort(self) -> SortState | None:
        """The last sort of its rows (``sortState``), when the filter remembers one."""

class SortOutcome:
    """What a sort did."""

    @property
    def moved(self) -> int:
        """The rows that changed place."""

    @property
    def rows(self) -> int:
        """The rows sorted (the body of the block)."""

class SortCondition:
    """A key of a sort a filter remembers."""

    @property
    def column(self) -> int:
        """From 0, in the sheet."""

    @property
    def letter(self) -> str:
        """The column's name in the sheet (``"C"``)."""
    @property
    def descending(self) -> bool:
        """Whether the key sorts from the highest to the lowest."""

class SortState:
    """The last sort of a filter or a table."""

    @property
    def range(self) -> str:
        """The rows sorted, header excluded."""

    @property
    def conditions(self) -> list[SortCondition]:
        """The keys, the main one first."""

    @property
    def case_sensitive(self) -> bool:
        """Whether upper and lower case counted as different in the sort."""

class Table:
    """A table: a range whose first row names its columns."""

    @property
    def name(self) -> str:
        """The name of the table (``"Orders"``)."""
    @property
    def sheet(self) -> str:
        """The name of the sheet that holds the table."""
    @property
    def range(self) -> str:
        """The cells, header and totals row included: ``"A4:F17"``."""

    @property
    def header_row(self) -> bool:
        """Whether the table has a header row."""
    @property
    def totals_row(self) -> bool:
        """Whether the table has a totals row."""
    @property
    def style(self) -> str | None:
        """The table style (``"TableStyleMedium2"``), ``None`` for none."""
    @property
    def columns(self) -> list[TableColumn]:
        """The columns, as ``TableColumn``, left to right."""

class Hyperlink:
    """A hyperlink: the cells it covers, where it leads, what it shows."""

    @property
    def range(self) -> str:
        """The cells it covers, ``"B2"`` or ``"B2:C2"``."""

    @property
    def target(self) -> str | None:
        """The address outside the workbook, as the file stores it."""

    @property
    def location(self) -> str | None:
        """The place it leads to, ``"Sheet2!A1"``, without a leading ``#``."""

    @property
    def tooltip(self) -> str | None:
        """The tooltip, ``None`` when unset."""
    @property
    def display(self) -> str | None:
        """The text the link displays, ``None`` when unset."""

class Validation:
    """A data validation rule."""

    @property
    def range(self) -> str:
        """The cells the rule covers, as the file writes them (``"B2:B10"``)."""
    @property
    def type(self) -> str:
        """The kind of rule: ``"any"``, ``"whole"``, ``"decimal"``, ``"list"``, ``"date"``, ``"time"``, ``"textLength"`` or ``"custom"``."""
    @property
    def operator(self) -> str:
        """The comparison (``"between"``, ``"greaterThan"``...) for the kinds that compare; ``"between"`` when the file
        names none, as Excel reads it.
        """
    @property
    def value(self) -> str:
        """The first bound, the list (``"a,b,c"``) or a formula after ``=``."""

    @property
    def value2(self) -> str | None:
        """The second bound of a ``between`` or ``notBetween`` rule, else ``None``."""
    @property
    def allow_blank(self) -> bool:
        """Whether an empty cell is accepted."""
    @property
    def dropdown(self) -> bool:
        """Whether a list shows its in-cell dropdown."""
    @property
    def show_input(self) -> bool:
        """Whether the input message shows when the cell is selected."""
    @property
    def show_error(self) -> bool:
        """Whether the error alert shows when a value is refused."""
    @property
    def error_style(self) -> str:
        """``"stop"``, ``"warning"`` or ``"information"``: what the error alert allows."""
    @property
    def input_title(self) -> str | None:
        """The title of the input message, ``None`` when unset."""
    @property
    def input_message(self) -> str | None:
        """The text of the input message, ``None`` when unset."""
    @property
    def error_title(self) -> str | None:
        """The title of the error alert, ``None`` when unset."""
    @property
    def error_message(self) -> str | None:
        """The text of the error alert, ``None`` when unset."""

class ConditionalFormat:
    """One rule of a conditional format and what it changes."""

    @property
    def range(self) -> str:
        """The cells the rule covers, as the file writes them (``"B2:B10"``, ``"B2:B4 B8:B10"``)."""
    @property
    def priority(self) -> int:
        """The order rules apply in: lower first, unique in the sheet."""
    @property
    def stop_if_true(self) -> bool:
        """Whether the rules after this one do not format a cell where this one holds (Excel's "Stop If True")."""
    @property
    def rule(self) -> str:
        """The kind of rule, as ``add_conditional_format`` takes it: ``"cellIs"``, ``"expression"``, ``"containsText"``, ``"top10"``, ``"colorScale"``..."""
    @property
    def operator(self) -> str | None:
        """The comparison of a ``cellIs`` rule (``"greaterThan"``, ``"between"``...), else ``None``."""
    @property
    def value(self) -> str | None:
        """The value a ``cellIs`` rule compares with (a bound of ``between``), else ``None``."""
    @property
    def value2(self) -> str | None:
        """The second bound of a ``between`` or ``notBetween`` rule, else ``None``."""
    @property
    def formula(self) -> str | None:
        """The formula of an ``expression`` rule, relative to the top-left cell of the range, else ``None``."""
    @property
    def text(self) -> str | None:
        """The text a ``containsText``, ``notContainsText``, ``beginsWith`` or ``endsWith`` rule looks for, else ``None``."""
    @property
    def rank(self) -> int | None:
        """How many cells a ``top10`` rule marks (a percent of them with ``percent``), else ``None``."""
    @property
    def percent(self) -> bool | None:
        """Whether ``rank`` of a ``top10`` rule is a percent of the cells; ``None`` for another rule."""
    @property
    def bottom(self) -> bool | None:
        """Whether a ``top10`` rule marks the lowest cells rather than the highest; ``None`` for another rule."""
    @property
    def below(self) -> bool | None:
        """Whether an ``aboveAverage`` rule marks the cells below the average; ``None`` for another rule."""
    @property
    def equal(self) -> bool | None:
        """Whether an ``aboveAverage`` rule also marks the cells equal to the average; ``None`` for another rule."""
    @property
    def colors(self) -> list[str] | None:
        """The colours of a ``colorScale``, ``RRGGBB``, lowest first; ``None`` for another rule."""
    @property
    def color(self) -> str | None:
        """The colour of a ``dataBar``, ``RRGGBB``; ``None`` for another rule."""
    @property
    def icons(self) -> str | None:
        """The icon set of an ``iconSet`` rule (``"3Arrows"``), else ``None``."""
    @property
    def thresholds(self) -> list[str] | None:
        """The values a colour scale, data bar or icon set is anchored on, as text, each of ``threshold_type``; ``None`` for another rule."""
    @property
    def threshold_type(self) -> str | None:
        """How ``thresholds`` read: ``"percent"``, ``"num"``, ``"percentile"`` or ``"formula"``; ``None`` for a rule without thresholds."""
    @property
    def reverse(self) -> bool | None:
        """Whether an icon set shows its icons in reverse order; ``None`` for another rule."""
    @property
    def show_value(self) -> bool | None:
        """Whether a data bar or an icon set also shows the cell's value; ``None`` for another rule."""
    @property
    def style(self) -> dict[str, bool | str]:
        """What the rule changes: only the parts it sets, under the names ``add_conditional_format`` takes (the font
        effects and colour, ``fill``, ``number_format`` and the sides of the border, ``border_bottom`` with
        ``border_bottom_color``...), so that ``add_conditional_format(range, rule, **cf.style)`` writes the rule again.
        """

class CoreProperties:
    """The core properties of a workbook (``docProps/core.xml``), as those of a presentation.

    A text reads as ``""`` when unset and is removed when set to ``None`` or ``""``; one holds at most
    255 characters. A date is an aware UTC ``datetime`` (a naive one is taken as UTC). A save never changes
    ``modified`` or ``last_modified_by``: set them. A workbook without the part gets it on the first set.
    """

    @property
    def author(self) -> str:
        """The author (``dc:creator``): ``""`` when unset, at most 255 characters."""
    @author.setter
    def author(self, value: str | None) -> None: ...
    @property
    def category(self) -> str:
        """The category: ``""`` when unset, at most 255 characters."""
    @category.setter
    def category(self, value: str | None) -> None: ...
    @property
    def comments(self) -> str:
        """The description (``dc:description``, "Comments" in Excel): ``""`` when unset, at most 255 characters."""
    @comments.setter
    def comments(self, value: str | None) -> None: ...
    @property
    def content_status(self) -> str:
        """The content status (``"Draft"``, ``"Final"``): ``""`` when unset, at most 255 characters."""
    @content_status.setter
    def content_status(self, value: str | None) -> None: ...
    @property
    def created(self) -> datetime.datetime | None:
        """When it was created, an aware UTC ``datetime`` or ``None``."""
    @created.setter
    def created(self, value: datetime.datetime | None) -> None: ...
    @property
    def identifier(self) -> str:
        """The identifier: ``""`` when unset, at most 255 characters."""
    @identifier.setter
    def identifier(self, value: str | None) -> None: ...
    @property
    def keywords(self) -> str:
        """The keywords, one text: ``""`` when unset, at most 255 characters."""
    @keywords.setter
    def keywords(self, value: str | None) -> None: ...
    @property
    def language(self) -> str:
        """The language (``"en-US"``): ``""`` when unset, at most 255 characters."""
    @language.setter
    def language(self, value: str | None) -> None: ...
    @property
    def last_modified_by(self) -> str:
        """Who saved it last: ``""`` when unset, at most 255 characters. A save does not change it."""
    @last_modified_by.setter
    def last_modified_by(self, value: str | None) -> None: ...
    @property
    def last_printed(self) -> datetime.datetime | None:
        """When it was last printed, an aware UTC ``datetime`` or ``None``."""
    @last_printed.setter
    def last_printed(self, value: datetime.datetime | None) -> None: ...
    @property
    def modified(self) -> datetime.datetime | None:
        """When it was last modified, an aware UTC ``datetime`` or ``None``. A save does not change it."""
    @modified.setter
    def modified(self, value: datetime.datetime | None) -> None: ...
    @property
    def revision(self) -> int:
        """The revision number, 0 when unset; set it to an int of 1 or more, or ``None``."""
    @revision.setter
    def revision(self, value: int | None) -> None: ...
    @property
    def subject(self) -> str:
        """The subject: ``""`` when unset, at most 255 characters."""
    @subject.setter
    def subject(self, value: str | None) -> None: ...
    @property
    def title(self) -> str:
        """The title: ``""`` when unset, at most 255 characters."""
    @title.setter
    def title(self, value: str | None) -> None: ...
    @property
    def version(self) -> str:
        """The version text of the document: ``""`` when unset, at most 255 characters."""
    @version.setter
    def version(self, value: str | None) -> None: ...

class AppProperties:
    """The application properties of a workbook (``docProps/app.xml``).

    What the producer wrote is read; the manager and the company are set (``None`` or ``""`` removes
    them). The custom properties of a Strict Open XML workbook read as none and are not edited
    (``XlsxError``).
    """

    @property
    def template(self) -> str | None:
        """The name of the template the workbook was made from, ``None`` when unset. Read only."""
    @property
    def application(self) -> str | None:
        """The application that wrote the file (``"Microsoft Excel"``), ``None`` when the file names none. Read only."""
    @property
    def application_version(self) -> str | None:
        """The version of that application as the file writes it (``"16.0300"``), ``None`` when unset. Read only."""
    @property
    def manager(self) -> str | None:
        """The manager, ``None`` when unset; set it to a str, or to ``None`` to remove it."""
    @manager.setter
    def manager(self, value: str | None) -> None: ...
    @property
    def company(self) -> str | None:
        """The company, ``None`` when unset; set it to a str, or to ``None`` to remove it."""
    @company.setter
    def company(self, value: str | None) -> None: ...

class CustomFileTime:
    """A date held by a custom property: an RFC 3339 text with its zone, such as ``2026-12-01T00:00:00Z``."""

    def __init__(self, value: str) -> None: ...
    @property
    def value(self) -> str:
        """The date as RFC 3339 text with its zone (``"2026-01-05T10:00:00Z"``)."""

class CustomProperty:
    """One custom property. ``kind`` is ``lpstr``, ``lpwstr``, ``i4``, ``r8``, ``bool``, ``filetime``, ``empty`` or ``raw``."""

    @property
    def name(self) -> str | None:
        """The name, ``None`` when the file gives none."""
    @property
    def pid(self) -> int:
        """The property id the file stores."""
    @property
    def fmtid(self) -> str:
        """The format id the file stores, a GUID text."""
    @property
    def kind(self) -> str:
        """The type of the value as the file stores it: ``lpstr``, ``lpwstr``, ``i4``, ``r8``, ``bool``, ``filetime``, ``empty`` or ``raw``."""
    @property
    def value(self) -> str | int | float | bool | CustomFileTime | bytes | None:
        """The value, of the Python type ``kind`` stands for (a ``CustomFileTime`` for a date, ``bytes`` for ``raw``)."""

class CustomProperties:
    """The custom properties of a workbook (``docProps/custom.xml``), by name.

    A value is a string, an ``int`` of 32 bits, a finite ``float``, a ``bool``, a ``CustomFileTime`` or a
    ``datetime`` (a date; a naive one is taken as UTC), or ``None``. A property that exists keeps its place and
    its identity; a new one is appended, and a workbook without the part gets it.
    """

    def __len__(self) -> int: ...
    def __iter__(self) -> Iterator[CustomProperty]: ...
    def get(self, name: str) -> CustomProperty | None:
        """The property called ``name``, or ``None``."""
    def set(self, name: str, value: str | int | float | bool | datetime.datetime | CustomFileTime | None) -> None:
        """Sets the property `name`: a new one is appended, one that exists keeps
        its place, and a string keeps the kind of string it was.
        """
    def delete(self, name: str) -> None:
        """Removes ``name``; one the workbook lacks is nothing to remove."""
