// The Word tab: what the page reads from a document (info, review) and the calls it offers.

import { clip, empty, facts, lines, needs, numbers, propertyFacts, scriptFor, section } from "./common.js";
import { escapeHtml, literal } from "./workspace.js";

// What each sample starts the fields of a card with. A file of your own starts them empty.
const DEFAULTS = {
  report: {
    find: "12 %",
    replacement: "15 %",
    remove: "The new price list starts in the fourth quarter.",
    cell: "+30 %",
    anchor: "northern region",
    comment: "Is this figure final?",
  },
  contract: {
    find: "30 days of the order",
    replacement: "20 days of the order",
    remove: "The supplier is not liable for delays caused by the client or by a carrier.",
    anchor: "12,000 euros",
    comment: "Please check this with sales.",
  },
  agreement: { find: "one year", replacement: "two years", remove: "", anchor: "{{amount}}", comment: "Fill in the fee." },
};
const d = (ws, key) => DEFAULTS[ws.sampleId]?.[key] ?? "";

const stamp = `new Date().toISOString()`;

/**
 * Before each drawing: a document that has tracked changes is drawn with them (the legal style); one that has none is
 * drawn in the library's default view, which is cached (a tracked view lays the document out again for every page).
 */
function prepare(doc) {
  doc.setRevisionView(doc.revisions().length ? "tracked" : "accepted");
  doc.setRevisionStyle("legal");
}

export default {
  id: "docx",
  label: "Word",
  ext: "docx",
  accept: ".docx",
  mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  pageName: "Page",
  viewName: "Pages",
  modelName: "doc",
  className: "WasmDocument",
  intro: "Read, fill, compare and convert <code>.docx</code> files from code.",

  open: (mod, bytes) => mod.WasmDocument.fromBytes(bytes),
  prepare,
  save: (doc) => doc.toBytes(),
  pdf: (doc) => doc.toPdf(),
  pageCount: (doc) => doc.pageCount(),
  renderPage: (doc, index, dpi) => doc.renderPage(index, dpi),
  script: scriptFor({ module: "docx", className: "WasmDocument", modelName: "doc", ext: "docx" }),

  async renderInfo(ws, box, bytes) {
    const doc = ws.model;
    const text = doc.getText();
    const wordCount = text.split(/\s+/).filter(Boolean).length;
    const headings = lines(doc.toMarkdown())
      .map((line) => /^(#{1,6})\s+(.*\S)\s*$/.exec(line))
      .filter(Boolean)
      .map(([, marks, title]) => ({ level: marks.length, title: title.replace(/\\(.)/g, "$1") })); // Markdown escapes: 1\. Delivery
    const revisions = doc.revisions();
    const comments = doc.comments();
    box.innerHTML =
      section(
        "The document",
        facts([
          ["Pages", String(doc.pageCount()), "docx-pages"],
          ["Words", wordCount.toLocaleString("en")],
          ["Paragraphs", String(doc.paragraphCount())],
          ["Tables", String(doc.tableCount())],
          ["Charts", String(doc.charts().length)],
        ]) + (await propertyFacts(bytes)),
      ) +
      section(
        "Outline",
        headings.length
          ? `<ol class="outline">${headings.map((h) => `<li class="lv${h.level}">${escapeHtml(h.title)}</li>`).join("")}</ol>`
          : empty("No headings."),
        "docx-outline",
      ) +
      section(
        `Tracked changes (${revisions.length})`,
        revisions.length
          ? `<ul class="review">${revisions
              .map(
                (r) =>
                  `<li><span class="tag ${escapeHtml(r.kind)}">${escapeHtml(r.kind)}</span> <b>${escapeHtml(r.author || "?")}</b> <span>${escapeHtml(clip(r.text))}</span></li>`,
              )
              .join("")}</ul>`
          : empty("None. Compare with an edited version to make some."),
        "docx-revisions",
      ) +
      section(
        `Comments (${comments.length})`,
        comments.length
          ? `<ul class="review">${comments
              .map(
                (c) =>
                  `<li><b>${escapeHtml(c.author || "?")}</b> <span>${escapeHtml(clip(c.text))}</span>${c.anchor ? ` <span class="muted">on &ldquo;${escapeHtml(clip(c.anchor, 60))}&rdquo;</span>` : ""}</li>`,
              )
              .join("")}</ul><p class="muted small">The render does not draw comments; they are listed here.</p>`
          : empty("None. Add one with the card below."),
        "docx-comments",
      );
  },

  operations: [
    {
      id: "fill",
      icon: "template",
      group: "Edit",
      title: "Fill a template",
      about: "Replace the {{fields}} of a template with values.",
      args: [
        { name: "client", value: "Globex Corp" },
        { name: "date", value: "1 December 2026" },
        { name: "amount", value: "24,000 euros" },
      ],
      code: (a) =>
        [
          `let result = 0;`,
          `result += doc.replacePlaceholder("{{client}}", ${literal(a.client)});`,
          `result += doc.replacePlaceholder("{{date}}", ${literal(a.date)});`,
          `result += doc.replacePlaceholder("{{amount}}", ${literal(a.amount)});`,
        ].join("\n"),
      message: (n) => (n ? `${n} fields filled.` : "No {{fields}} left in this document."),
      applies: (ws) => needs(ws, ["agreement", null], "Load the Service agreement sample to fill its fields."),
    },
    {
      id: "chart",
      icon: "chart",
      group: "Edit",
      title: "Change the chart's data",
      about: "Give the chart new numbers. Its formatting stays.",
      args: [
        { name: "services", value: "210, 260, 300, 340" },
        { name: "licences", value: "140, 150, 200, 260" },
      ],
      code: (a) =>
        [
          `const [chart] = doc.charts();`,
          `doc.replaceChartData(0, chart.categories, ["Services", "Licences"], [`,
          `  [${numbers(a.services, "services").join(", ")}],`,
          `  [${numbers(a.licences, "licences").join(", ")}],`,
          `]);`,
        ].join("\n"),
      message: () => "The chart has new data.",
      applies: (ws) => needs(ws, ["report"], "Load the Quarterly report sample: it has a chart."),
    },
    {
      id: "export",
      icon: "export",
      group: "Edit",
      title: "Export as Markdown or HTML",
      about: "The same document as text, for a program that does not read Word.",
      args: [{ name: "format", value: "Markdown", options: ["Markdown", "HTML"] }],
      showsResult: true,
      code: (a) => (a.format === "HTML" ? `const result = doc.toHtml();` : `const result = doc.toMarkdown();`),
    },
    {
      id: "compare",
      icon: "compare",
      group: "Review",
      title: "Compare with an edited version",
      about: "Make a changed copy, and record every difference as a tracked change.",
      args: [
        { name: "find", value: (ws) => d(ws, "find") },
        { name: "replacement", value: (ws) => d(ws, "replacement") },
        { name: "remove", value: (ws) => d(ws, "remove") },
        { name: "added", value: "A new paragraph, added in the edited version." },
        { name: "cell", value: (ws) => d(ws, "cell") },
        { name: "author", value: "Reviewer" },
      ],
      code: (a) => {
        if (!a.find && !a.remove && !a.added && !a.cell) throw new Error("change something: find, remove, added or cell");
        return [
          `const edited = WasmDocument.fromBytes(doc.toBytes()); // a copy to change`,
          a.find ? `edited.replacePlaceholder(${literal(a.find)}, ${literal(a.replacement)});` : null,
          a.remove ? `edited.replacePlaceholder(${literal(a.remove)}, "");` : null,
          a.added ? `edited.addParagraph(${literal(a.added)});` : null,
          a.cell ? `edited.setTableCellText(0, 1, 1, ${literal(a.cell)}); // row 1, column 1 of the first table` : null,
          `const result = doc.compare(edited, ${literal(a.author || "Reviewer")}, ${stamp});`,
        ]
          .filter(Boolean)
          .join("\n");
      },
      message: (_, ws) => `${ws.model.revisions().length} tracked changes, drawn in the preview.`,
    },
    {
      id: "comment",
      icon: "comment",
      group: "Review",
      title: "Add a comment",
      about: "Attach a comment to a piece of text.",
      args: [
        { name: "anchor", value: (ws) => d(ws, "anchor") },
        { name: "text", value: (ws) => d(ws, "comment") },
        { name: "author", value: "Reviewer" },
      ],
      code: (a) => `const result = doc.addComment(${literal(a.anchor)}, ${literal(a.text)}, ${literal(a.author)}, ${stamp});`,
      message: () => "Comment added, listed beside the preview.",
    },
    {
      id: "resolve",
      icon: "check",
      group: "Review",
      title: "Accept or reject the changes",
      about: "Settle every tracked change at once.",
      args: [{ name: "action", value: "accept", options: ["accept", "reject"] }],
      code: (a) => (a.action === "reject" ? `const result = doc.rejectAll();` : `const result = doc.acceptAll();`),
      message: (n) => `${n} tracked changes settled.`,
    },
  ],
};
