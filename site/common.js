// Helpers the three formats share: the text of a script, numbers read from a field, the pieces of the info panel.

import { escapeHtml } from "./workspace.js";
import { documentProperties } from "./zip.js";

/**
 * The script a user would write for one call: import the package, open the file, the call, save the file. Only the
 * middle is what the card runs; the rest is what any program around it does.
 */
export function scriptFor({ module, className, modelName, ext }) {
  return (code, fileName) =>
    [
      `import init, { ${className} } from "oxoffice/${module}";`,
      `import { loadFonts } from "oxoffice/fonts"; // only a render needs the fonts`,
      `import { readFile, writeFile } from "node:fs/promises";`,
      ``,
      `await init();`,
      `const ${modelName} = ${className}.fromBytes(await readFile(${JSON.stringify(fileName)}));`,
      ``,
      code,
      ``,
      `await writeFile("edited.${ext}", ${modelName}.toBytes());`,
    ].join("\n");
}

/** "210, 260, 300" as [210, 260, 300]; a text that is not a list of numbers is an error the card shows. */
export function numbers(text, what) {
  const list = String(text)
    .split(/[,;\s]+/)
    .filter(Boolean)
    .map(Number);
  if (!list.length || list.some((n) => !Number.isFinite(n))) throw new Error(`${what} is a list of numbers, such as 210, 260, 300`);
  return list;
}

/** "Q1, Q2" as ["Q1", "Q2"]. */
export const words = (text) =>
  String(text)
    .split(",")
    .map((word) => word.trim())
    .filter(Boolean);

/** A line of what the library says about the document: a label and a value, the value as text. */
export function facts(rows) {
  return `<dl class="facts">${rows
    .map(([label, value, id]) => `<div><dt>${escapeHtml(label)}</dt><dd${id ? ` data-testid="${id}"` : ""}>${escapeHtml(value)}</dd></div>`)
    .join("")}</dl>`;
}

export function section(title, body, id) {
  return `<section class="info-section"${id ? ` data-testid="${id}"` : ""}><h4>${escapeHtml(title)}</h4>${body}</section>`;
}

export const empty = (text) => `<p class="muted">${escapeHtml(text)}</p>`;

export const clip = (text, length = 110) => (text.length > length ? `${text.slice(0, length - 1)}…` : text);

/** The title and author of the file, as a list of facts. */
export async function propertyFacts(bytes) {
  const { title, author } = await documentProperties(bytes);
  return facts([
    ["Title", title || "(none)"],
    ["Author", author || "(none)"],
  ]);
}

export const lines = (text) => text.split(/\r?\n/);

/** A card's note when it needs a document the visitor has not loaded. */
export const needs = (ws, ids, hint) => (ids.includes(ws.sampleId) ? true : hint);
