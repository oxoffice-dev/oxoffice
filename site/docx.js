// The Word tab: a report made with the library, a replace, a new paragraph, three ways to read it.

export default {
  id: "docx",
  label: "Word",
  ext: "docx",
  accept: ".docx",
  mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  pageName: "Page",
  imagesLabel: "Draw the pages as images",
  intro:
    "A <code>.docx</code> document: make one, replace a text, add a paragraph, read it as text, Markdown or HTML, " +
    "convert it to PDF and draw its pages.",

  editHtml: `
    <form class="row" data-role="replace-form">
      <label>Find <input type="text" name="find" value="{client}" autocomplete="off"></label>
      <label>Replace with <input type="text" name="value" value="Acme Ltd" autocomplete="off"></label>
      <button type="submit" class="btn" data-testid="docx-replace">Replace everywhere</button>
    </form>
    <form class="row" data-role="add-form">
      <label>New paragraph <input type="text" name="text" value="Added in the browser." autocomplete="off"></label>
      <button type="submit" class="btn secondary" data-testid="docx-add">Add paragraph</button>
    </form>`,

  readHtml: `
    <div class="row">
      <label>Show it as
        <select data-role="as" data-testid="docx-as">
          <option value="text">Text</option>
          <option value="markdown">Markdown</option>
          <option value="html">HTML</option>
        </select>
      </label>
    </div>
    <pre data-role="read-out" data-testid="docx-read"></pre>`,

  make(mod) {
    const doc = new mod.WasmDocument();
    doc.addHeading("Quarterly report", 1);
    doc.addParagraph("Prepared for {client}. Revenue grew by 12 % over the quarter, led by the northern region.");
    doc.addHeading("Results by region", 2);
    doc.addTable(3, 3);
    const rows = [
      ["Region", "Q1", "Q2"],
      ["North", "120", "135"],
      ["South", "98", "110"],
    ];
    rows.forEach((cells, row) => cells.forEach((text, column) => doc.setTableCellText(0, row, column, text)));
    doc.addBoldParagraph("Thank you, {client}.");
    return doc;
  },

  open: (mod, bytes) => mod.WasmDocument.fromBytes(bytes),
  save: (doc) => doc.toBytes(),
  pdf: (doc) => doc.toPdf(),
  pageCount: (doc) => doc.pageCount(),
  renderPage: (doc, index, dpi) => doc.renderPage(index, dpi),

  bind(panel) {
    panel.onSubmit("replace-form", "Replacing", ({ find, value }) => {
      if (!find) throw new Error("Type the text to find.");
      const count = panel.model.replacePlaceholder(find, value);
      return count === 0 ? `"${find}" was not found.` : `Replaced ${count} time${count === 1 ? "" : "s"}.`;
    });
    panel.onSubmit("add-form", "Adding", ({ text }) => {
      panel.model.addParagraph(text);
      return "Paragraph added at the end.";
    });
    panel.$("as").addEventListener("change", () => this.read(panel));
  },

  read(panel) {
    const doc = panel.model;
    const as = panel.$("as").value;
    panel.$("read-out").textContent = as === "markdown" ? doc.toMarkdown() : as === "html" ? doc.toHtmlFragment() : doc.getText();
  },
};
