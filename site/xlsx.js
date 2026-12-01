// The Excel tab: a small sales workbook with formulas, a cell set and recalculated, the cells read back.

const MAX_ROWS = 60;
const MAX_COLUMNS = 26;

function columnNumber(letters) {
  return [...letters].reduce((n, letter) => n * 26 + letter.charCodeAt(0) - 64, 0);
}

function columnLetters(number) {
  let letters = "";
  for (; number > 0; number = Math.floor((number - 1) / 26)) letters = String.fromCharCode(65 + ((number - 1) % 26)) + letters;
  return letters;
}

/** "A1:D5" (or "B2") as [firstColumn, firstRow, lastColumn, lastRow], or null. */
function parseRange(range) {
  const match = /^([A-Z]+)(\d+)(?::([A-Z]+)(\d+))?$/.exec(range ?? "");
  if (!match) return null;
  const [, c1, r1, c2 = c1, r2 = r1] = match;
  return [columnNumber(c1), Number(r1), columnNumber(c2), Number(r2)];
}

export default {
  id: "xlsx",
  label: "Excel",
  ext: "xlsx",
  accept: ".xlsx",
  mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  pageName: "Page",
  imagesLabel: "Draw the sheets as images",
  intro:
    "An <code>.xlsx</code> workbook: make one with formulas, set a cell and let it recalculate, read the cells, " +
    "convert the workbook to PDF and draw its printed pages.",

  editHtml: `
    <form class="row" data-role="set-form">
      <label>Sheet <select name="sheet" data-role="sheet-edit" data-testid="xlsx-sheet-edit"></select></label>
      <label>Cell <input type="text" name="cell" value="B2" autocomplete="off" spellcheck="false"></label>
      <label>Value, or a formula starting with = <input type="text" name="value" value="500" autocomplete="off" spellcheck="false"></label>
      <button type="submit" class="btn" data-testid="xlsx-set">Set the cell</button>
    </form>
    <form class="row" data-role="add-form">
      <label>New sheet <input type="text" name="name" value="Notes" autocomplete="off"></label>
      <button type="submit" class="btn secondary" data-testid="xlsx-add">Add a sheet</button>
    </form>`,

  readHtml: `
    <div class="row">
      <label>Sheet <select data-role="sheet-read" data-testid="xlsx-sheet-read"></select></label>
    </div>
    <div class="grid-wrap" data-role="read-out" data-testid="xlsx-read"></div>`,

  make(mod) {
    const book = new mod.WasmWorkbook();
    const sheet = "Sheet1";
    const rows = [
      ["Region", "Q1", "Q2", "Total"],
      ["North", 120, 135],
      ["South", 98, 110],
      ["East", 143, 128],
      ["West", 87, 95],
    ];
    rows.forEach((cells, row) =>
      cells.forEach((value, column) => book.setValue(sheet, `${columnLetters(column + 1)}${row + 1}`, value)),
    );
    for (let row = 2; row <= 5; row++) book.setFormula(sheet, `D${row}`, `B${row}+C${row}`);
    book.setValue(sheet, "A6", "Total");
    for (const column of "BCD") book.setFormula(sheet, `${column}6`, `SUM(${column}2:${column}5)`);
    book.recalculate();
    return book;
  },

  open: (mod, bytes) => mod.WasmWorkbook.fromBytes(bytes),
  save: (book) => book.toBytes(),
  pdf: (book) => book.toPdf(),
  pageCount: (book) => book.pageCount(),
  renderPage: (book, index, dpi) => book.renderPage(index, dpi),

  bind(panel) {
    panel.onSubmit("set-form", "Setting the cell", ({ sheet, cell, value }) => {
      const book = panel.model;
      const at = cell.trim().toUpperCase();
      if (!/^[A-Z]{1,3}[1-9]\d*$/.test(at)) throw new Error(`"${cell}" is not a cell name, such as B2.`);
      const text = value.trim();
      if (text.startsWith("=")) book.setFormula(sheet, at, text.slice(1));
      else if (text === "") book.setValue(sheet, at, null);
      else if (Number.isFinite(Number(text))) book.setValue(sheet, at, Number(text));
      else book.setValue(sheet, at, value);
      const changed = book.recalculate();
      panel.$("sheet-read").value = sheet;
      return `${sheet}!${at} is ${book.getDisplayText(sheet, at) || "empty"}; ${changed} cell${changed === 1 ? "" : "s"} recalculated.`;
    });
    panel.onSubmit("add-form", "Adding the sheet", ({ name }) => {
      panel.model.addSheet(name.trim());
      return `Sheet ${name.trim()} added.`;
    });
    panel.$("sheet-read").addEventListener("change", () => this.read(panel));
  },

  read(panel) {
    const book = panel.model;
    const names = book.sheetNames();
    for (const role of ["sheet-read", "sheet-edit"]) {
      const select = panel.$(role);
      const keep = names.includes(select.value) ? select.value : names[0];
      select.replaceChildren(...names.map((name) => new Option(name, name)));
      select.value = keep;
    }
    const sheet = panel.$("sheet-read").value;
    const out = panel.$("read-out");
    const range = parseRange(book.usedRange(sheet));
    if (!range) {
      out.textContent = "This sheet is empty.";
      return;
    }
    const [c1, r1, c2, r2] = range;
    const lastRow = Math.min(r2, r1 + MAX_ROWS - 1);
    const lastColumn = Math.min(c2, c1 + MAX_COLUMNS - 1);
    const table = document.createElement("table");
    table.className = "cells";
    const head = table.createTHead().insertRow();
    head.append(document.createElement("th"));
    for (let c = c1; c <= lastColumn; c++) head.lastChild.after(Object.assign(document.createElement("th"), { textContent: columnLetters(c) }));
    const body = table.createTBody();
    for (let r = r1; r <= lastRow; r++) {
      const row = body.insertRow();
      row.append(Object.assign(document.createElement("th"), { textContent: String(r) }));
      for (let c = c1; c <= lastColumn; c++) {
        const cell = `${columnLetters(c)}${r}`;
        const td = row.insertCell();
        td.textContent = book.getDisplayText(sheet, cell);
        const value = book.getValue(sheet, cell);
        if (typeof value === "number") td.className = "num";
        const formula = book.getFormula(sheet, cell);
        if (formula) {
          td.dataset.formula = formula;
          td.title = `=${formula}`;
        }
      }
    }
    out.replaceChildren(table);
  },
};
