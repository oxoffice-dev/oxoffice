// The Excel tab: what the page reads from a workbook (info) and the calls it offers.

import { empty, facts, needs, propertyFacts, scriptFor, section } from "./common.js";
import { escapeHtml, literal } from "./workspace.js";

const DEFAULTS = {
  budget: { sheet: "Assumptions", cell: "B2", value: "0.15" },
  sales: { sheet: "Analysis", cell: "B1", value: "5000" },
  rtl: { sheet: "Sheet1", cell: "B2", value: "20" },
};
const d = (ws, key, fallback = "") => DEFAULTS[ws.sampleId]?.[key] ?? fallback;

const columnNumber = (letters) => [...letters].reduce((n, letter) => n * 26 + letter.charCodeAt(0) - 64, 0);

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

// A few formulas of the workbook, with what they calculated: the first ones, sheet by sheet.
const MAX_FORMULAS = 8;
const MAX_SCANNED = 800;

function formulaCells(book) {
  const found = [];
  let scanned = 0;
  for (const sheet of book.sheetNames()) {
    const range = parseRange(book.usedRange(sheet));
    if (!range) continue;
    const [c1, r1, c2, r2] = range;
    for (let row = r1; row <= r2 && found.length < MAX_FORMULAS && scanned < MAX_SCANNED; row++) {
      for (let column = c1; column <= c2 && found.length < MAX_FORMULAS && scanned < MAX_SCANNED; column++, scanned++) {
        const cell = `${columnLetters(column)}${row}`;
        const formula = book.getFormula(sheet, cell);
        if (formula) found.push({ sheet, cell, formula, shown: book.getDisplayText(sheet, cell) });
      }
    }
  }
  return found;
}

/** A number as the field is typed: a number when it is one, else the text. */
const input = (text) => (text.trim() !== "" && Number.isFinite(Number(text)) ? String(Number(text)) : literal(text));

export default {
  id: "xlsx",
  label: "Excel",
  ext: "xlsx",
  accept: ".xlsx",
  mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
  pageName: "Page",
  viewName: "Sheets",
  modelName: "book",
  className: "WasmWorkbook",
  intro: "Change inputs, run formulas and render the sheets of an <code>.xlsx</code> workbook from code.",

  open: (mod, bytes) => mod.WasmWorkbook.fromBytes(bytes),
  save: (book) => book.toBytes(),
  pdf: (book) => book.toPdf(),
  pageCount: (book) => book.pageCount(),
  renderPage: (book, index, dpi) => book.renderPage(index, dpi),
  script: scriptFor({ module: "xlsx", className: "WasmWorkbook", modelName: "book", ext: "xlsx" }),

  async renderInfo(ws, box, bytes) {
    const book = ws.model;
    const names = book.sheetNames();
    const formulas = formulaCells(book);
    box.innerHTML =
      section(
        "The workbook",
        facts([
          ["Sheets", String(names.length), "xlsx-sheets"],
          ["Printed pages", String(book.pageCount())],
        ]) + (await propertyFacts(bytes)),
      ) +
      section(
        "Sheets",
        `<ul class="review">${names
          .map((name) => `<li><b>${escapeHtml(name)}</b> <span class="muted">${escapeHtml(book.usedRange(name) ?? "empty")}</span></li>`)
          .join("")}</ul>`,
        "xlsx-sheet-list",
      ) +
      section(
        "Formulas, calculated",
        formulas.length
          ? `<ul class="review formulas">${formulas
              .map(
                (f) =>
                  `<li><code>${escapeHtml(f.sheet)}!${escapeHtml(f.cell)}</code> <span class="muted">=${escapeHtml(f.formula)}</span> <b>${escapeHtml(f.shown)}</b></li>`,
              )
              .join("")}</ul>`
          : empty("No formulas."),
        "xlsx-formulas",
      );
  },

  operations: [
    {
      id: "input",
      icon: "calc",
      group: "Calculate",
      title: "Change an input",
      about: "Set one cell; every formula that depends on it is calculated again.",
      args: [
        { name: "sheet", value: (ws) => d(ws, "sheet", "Sheet1") },
        { name: "cell", value: (ws) => d(ws, "cell", "A1") },
        { name: "value", value: (ws) => d(ws, "value", "1") },
      ],
      code: (a) => [`book.setValue(${literal(a.sheet)}, ${literal(a.cell.trim().toUpperCase())}, ${input(a.value)});`, `const result = book.recalculate();`].join("\n"),
      message: () => "Cell set, every formula calculated again, drawn in the preview.",
    },
    {
      id: "spill",
      icon: "spill",
      group: "Calculate",
      title: "Dynamic array formulas",
      about: "GROUPBY, FILTER and SORT write a whole table from one formula.",
      args: [{ name: "formula", value: "all three", options: ["all three", "GROUPBY", "FILTER", "SORT"] }],
      applies: (ws) => needs(ws, ["sales"], "Load the Sales sample, which has the data to summarise."),
      code: (a) => {
        const calls = {
          GROUPBY: `book.setSpillFormula("Analysis", "A4", "GROUPBY(Sales!A2:A13,Sales!D2:D13,SUM)");`,
          FILTER: `book.setSpillFormula("Analysis", "D4", "FILTER(Sales!A2:D13,Sales!D2:D13>=B1)");`,
          SORT: `book.setSpillFormula("Analysis", "I4", "SORT(Sales!D2:D13,1,-1)");`,
        };
        const chosen = a.formula in calls ? [calls[a.formula]] : Object.values(calls);
        return [...chosen, `const result = book.recalculate();`].join("\n");
      },
      message: () => "The formulas spilled over their cells, drawn in the preview. Change the input of the Sales sample to see FILTER follow.",
    },
    {
      id: "line",
      icon: "plus",
      group: "Calculate",
      title: "Add a line to a right-to-left sheet",
      about: "The sheet reads from the right; the new line and its total follow.",
      args: [
        { name: "name", value: "حواسيب" },
        { name: "quantity", value: "7" },
        { name: "price", value: "95" },
      ],
      applies: (ws) => needs(ws, ["rtl"], "Load the Right to left sample, an Arabic sheet."),
      code: (a) =>
        [
          `book.setValue("Sheet1", "A6", ${literal(a.name)});`,
          `book.setValue("Sheet1", "B6", ${input(a.quantity)});`,
          `book.setValue("Sheet1", "C6", ${input(a.price)});`,
          `book.setFormula("Sheet1", "D6", "B6*C6");`,
          `const result = book.recalculate();`,
        ].join("\n"),
      message: () => "Line added; the total follows.",
    },
    {
      id: "csv",
      icon: "export",
      group: "Export",
      title: "Export a sheet as CSV",
      about: "The cells as text, for a program that does not read Excel.",
      args: [{ name: "sheet", value: (ws) => d(ws, "sheet", "Sheet1") }],
      showsResult: true,
      code: (a) => `const result = book.toCsv(${literal(a.sheet)});`,
    },
  ],
};
