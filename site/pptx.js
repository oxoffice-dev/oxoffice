// The PowerPoint tab: a small deck made with the library, a replace, a new slide, the text of every slide.

// The layout to put a new slide on: the blank one if the template has it, else the last.
function blankLayout(deck) {
  const count = deck.layoutCount();
  for (let index = 0; index < count; index++) {
    if (/blank/i.test(deck.layoutName(index))) return index;
  }
  return count - 1;
}

function addTitled(deck, title, body) {
  deck.addSlide(blankLayout(deck));
  const slide = deck.slideCount() - 1;
  deck.addTextBox(slide, title, 1, 2.2, 11.3, 1);
  deck.addTextBox(slide, body, 1, 3.4, 11.3, 2);
}

export default {
  id: "pptx",
  label: "PowerPoint",
  ext: "pptx",
  accept: ".pptx",
  mime: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
  pageName: "Slide",
  imagesLabel: "Draw the slides as images",
  intro:
    "A <code>.pptx</code> deck: make one, replace a text on every slide, add a slide, read the text of each slide, " +
    "convert the deck to PDF and draw its slides.",

  editHtml: `
    <form class="row" data-role="replace-form">
      <label>Find <input type="text" name="find" value="{name}" autocomplete="off"></label>
      <label>Replace with <input type="text" name="value" value="Ada" autocomplete="off"></label>
      <button type="submit" class="btn" data-testid="pptx-replace">Replace on every slide</button>
    </form>
    <form class="row" data-role="add-form">
      <label>Text of a new slide <input type="text" name="text" value="A slide added in the browser." autocomplete="off"></label>
      <button type="submit" class="btn secondary" data-testid="pptx-add">Add a slide</button>
    </form>`,

  readHtml: `<div class="slides" data-role="read-out" data-testid="pptx-read"></div>`,

  make(mod) {
    const deck = new mod.WasmPresentation();
    addTitled(deck, "Hello {name}", "A deck made on this page, from WebAssembly.");
    addTitled(deck, "What it does", "Make, edit, read, render and save a .pptx. Nothing is uploaded.");
    addTitled(deck, "Thank you, {name}", "Questions?");
    return deck;
  },

  open: (mod, bytes) => mod.WasmPresentation.fromBytes(bytes),
  save: (deck) => deck.toBytes(),
  pdf: (deck) => deck.toPdf(),
  pageCount: (deck) => deck.pageCount(),
  renderPage: (deck, index, dpi) => deck.renderPage(index, dpi),

  bind(panel) {
    panel.onSubmit("replace-form", "Replacing", ({ find, value }) => {
      if (!find) throw new Error("Type the text to find.");
      const count = panel.model.replaceText(find, value);
      return count === 0 ? `"${find}" was not found.` : `Replaced ${count} time${count === 1 ? "" : "s"}.`;
    });
    panel.onSubmit("add-form", "Adding", ({ text }) => {
      const deck = panel.model;
      deck.addSlide(blankLayout(deck));
      deck.addTextBox(deck.slideCount() - 1, text, 1, 3, 11.3, 1.5);
      return `Slide ${deck.slideCount()} added.`;
    });
  },

  read(panel) {
    const deck = panel.model;
    const cards = [];
    for (let index = 0; index < deck.slideCount(); index++) {
      const card = document.createElement("article");
      const title = document.createElement("h4");
      title.textContent = `Slide ${index + 1}`;
      const text = document.createElement("pre");
      text.textContent = deck.slideText(index);
      card.append(title, text);
      cards.push(card);
    }
    panel.$("read-out").replaceChildren(...cards);
  },
};
