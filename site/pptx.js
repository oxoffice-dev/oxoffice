// The PowerPoint tab: what the page reads from a deck (info) and the calls it offers.

import { clip, empty, facts, numbers, propertyFacts, scriptFor, section, words } from "./common.js";
import { escapeHtml, literal } from "./workspace.js";

const DEFAULTS = {
  launch: { slide: "3", categories: "Q1, Q2, Q3, Q4", names: "Current, With launch", values: "3.2, 3.8, 4.1, 4.6; 3.2, 4.2, 5.6, 7.5", from: "5", to: "2", hide: "2" },
  quarter: { slide: "2", categories: "North, South, East, West", names: "Q2, Q3", values: "310, 280, 265, 245; 420, 330, 290, 270", from: "4", to: "2", hide: "3" },
};
const d = (ws, key, fallback = "") => DEFAULTS[ws.sampleId]?.[key] ?? fallback;

/** The text of a slide's first line: its title in the decks the page makes. */
const slideTitle = (deck, index) => deck.slideText(index).split(/\r?\n/).find((line) => line.trim()) ?? "(no text)";

/** "1, 2; 3, 4" as [[1, 2], [3, 4]]. */
const series = (text) => text.split(";").map((part) => numbers(part, "values"));

export default {
  id: "pptx",
  label: "PowerPoint",
  ext: "pptx",
  accept: ".pptx",
  mime: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
  pageName: "Slide",
  viewName: "Slides",
  modelName: "deck",
  className: "WasmPresentation",
  intro: "Build, change and reorder the slides of a <code>.pptx</code> deck from code.",

  open: (mod, bytes) => mod.WasmPresentation.fromBytes(bytes),
  save: (deck) => deck.toBytes(),
  pdf: (deck) => deck.toPdf(),
  pageCount: (deck) => deck.pageCount(),
  renderPage: (deck, index, dpi) => deck.renderPage(index, dpi),
  script: scriptFor({ module: "pptx", className: "WasmPresentation", modelName: "deck", ext: "pptx" }),

  async renderInfo(ws, box, bytes) {
    const deck = ws.model;
    const count = deck.slideCount();
    const rows = [];
    let hidden = 0;
    for (let index = 0; index < count; index++) {
      const isHidden = deck.slideHidden(index);
      if (isHidden) hidden++;
      rows.push(
        `<li><span class="num">${index + 1}</span> <span>${escapeHtml(clip(slideTitle(deck, index), 70))}</span>${isHidden ? ' <span class="tag hidden">hidden</span>' : ""}</li>`,
      );
    }
    box.innerHTML =
      section(
        "The deck",
        facts([
          ["Slides", String(count), "pptx-slides"],
          ["Hidden", String(hidden)],
          ["Layouts", String(deck.layoutCount())],
        ]) + (await propertyFacts(bytes)),
      ) + section("Slide titles", rows.length ? `<ol class="titles">${rows.join("")}</ol>` : empty("No slides."), "pptx-titles");
  },

  operations: [
    {
      id: "build",
      icon: "plus",
      group: "Edit",
      title: "Build a slide from data",
      about: "Add a slide with a title, some points and a chart.",
      args: [
        { name: "title", value: "Revenue by region" },
        { name: "points", value: "North leads, South is steady" },
        { name: "categories", value: "North, South, East, West" },
        { name: "values", value: "384, 301, 271, 262" },
      ],
      code: (a) => {
        const points = words(a.points);
        return [
          `const layout = Math.max(0, [...Array(deck.layoutCount()).keys()].findIndex((i) => /blank/i.test(deck.layoutName(i)))); // the blank layout, else the first`,
          `deck.addSlide(layout);`,
          `const slide = deck.slideCount() - 1;`,
          `deck.addTextBox(slide, ${literal(a.title)}, 0.8, 0.5, 11.7, 1);`,
          points.length ? `deck.addTextBox(slide, ${literal(points.map((p) => `• ${p}`).join("\n"))}, 0.8, 1.8, 5, 4.5);` : null,
          `deck.addChart(slide, "bar", ${literal(words(a.categories))}, ["Revenue"], [[${numbers(a.values, "values").join(", ")}]], 6.2, 1.8, 6.3, 4.8);`,
        ]
          .filter(Boolean)
          .join("\n");
      },
      message: (_, ws) => `Slide ${ws.model.slideCount()} added.`,
    },
    {
      id: "chart",
      icon: "chart",
      group: "Edit",
      title: "Change the chart's data",
      about: "Give the chart on a slide new numbers. Its formatting stays.",
      args: [
        { name: "slide", value: (ws) => d(ws, "slide", "1") },
        { name: "categories", value: (ws) => d(ws, "categories", "Q1, Q2, Q3, Q4") },
        { name: "names", value: (ws) => d(ws, "names", "Series 1, Series 2") },
        { name: "values", value: (ws) => d(ws, "values", "1, 2, 3, 4; 4, 3, 2, 1") },
      ],
      code: (a) => {
        const slide = Number(a.slide);
        if (!Number.isInteger(slide) || slide < 1) throw new Error("slide is a number from 1");
        return `deck.replaceChartData(${slide - 1}, ${literal(words(a.categories))}, ${literal(words(a.names))}, ${literal(series(a.values))});`;
      },
      message: () => "The chart has new data.",
    },
    {
      id: "reorder",
      icon: "order",
      group: "Order",
      title: "Reorder the slides",
      about: "Move a slide to another position; the thumbnails follow.",
      args: [
        { name: "from", value: (ws) => d(ws, "from", "2") },
        { name: "to", value: (ws) => d(ws, "to", "1") },
      ],
      code: (a) => {
        const from = Number(a.from);
        const to = Number(a.to);
        if (![from, to].every((n) => Number.isInteger(n) && n >= 1)) throw new Error("from and to are slide numbers, from 1");
        return `deck.moveSlide(${from - 1}, ${to - 1});`;
      },
      message: () => "The slide moved.",
    },
    {
      id: "hide",
      icon: "hide",
      group: "Order",
      title: "Hide a slide",
      about: "Keep a slide in the file but out of the slideshow.",
      args: [
        { name: "slide", value: (ws) => d(ws, "hide", "2") },
        { name: "hidden", value: "true", options: ["true", "false"] },
      ],
      code: (a) => {
        const slide = Number(a.slide);
        if (!Number.isInteger(slide) || slide < 1) throw new Error("slide is a number from 1");
        return `deck.setSlideHidden(${slide - 1}, ${a.hidden === "false" ? "false" : "true"});`;
      },
      message: () => "Done. A hidden slide is tagged in the list.",
    },
  ],
};
