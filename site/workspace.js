// One tab of the demo. First a choice of sample files (or your own file); then the document, rendered, with what the
// library knows about it beside it; then the calls that change it. Every call is shown as the code that runs: the
// text of the card is what is executed, with the arguments of the form written into it, so what you read is what
// the page does. Nothing here edits a document by hand: the page calls the library, as a program would.
//
// What is specific to a format (the info, the calls) is in docx.js, pptx.js and xlsx.js.

import { asset } from "./build.js";
import { formatIcon, groupIcon, icon } from "./icons.js";

const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;

// A page of a document, a slide or a printed sheet is drawn at this resolution; only the first ones are drawn: the
// page runs the library on its own thread, and a long file would hold it for seconds.
const DPI = 110;
const MAX_IMAGES = 12;

// A change of the page is drawn at the next frame: wait for two, so that what was set (a spinner, a disabled button)
// is on the screen before a synchronous call of the library holds the thread. A hidden tab draws no frames: do not
// wait for it.
const paint = () =>
  Promise.race([
    new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
    new Promise((resolve) => setTimeout(resolve, 250)),
  ]);

export const escapeHtml = (text) =>
  String(text).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

const megabytes = (bytes) => (bytes / 1048576).toFixed(1);
const kilobytes = (bytes) => (bytes >= 1048576 ? `${megabytes(bytes)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`);

/** The text a snippet writes for a value: a string or a list of them, as JavaScript. */
export const literal = (value) => JSON.stringify(value);

export class Workspace {
  constructor(format, app) {
    this.format = format;
    this.app = app;
    this.model = null;
    this.mod = null;
    this.busy = false;
    this.sampleId = null;
    this.fileName = "";
    this.bytesLength = 0;
    this.pages = [];
    this.current = 0;
    this.view = "pages";
    this.urls = [];
    this.pdfUrl = null;
    this.operations = format.operations;

    const id = format.id;
    const root = document.createElement("section");
    root.className = "panel";
    root.id = `panel-${id}`;
    root.setAttribute("role", "tabpanel");
    root.setAttribute("aria-labelledby", `tab-${id}`);
    root.hidden = true;
    root.dataset.format = id;
    root.dataset.loaded = "false";
    root.innerHTML = `
      <p class="lead">${format.intro}</p>
      <p class="status" role="status" data-role="status" data-testid="${id}-status"><span class="spinner" data-role="spinner" hidden></span><span data-role="status-text">&nbsp;</span></p>

      <section class="picker" data-role="picker">
        <h2 class="step-title">${icon(formatIcon[id])}Start with a ${escapeHtml(format.label)} file</h2>
        <div class="samples" data-role="samples"></div>
        <label class="drop" data-role="drop" data-testid="${id}-drop">
          <input type="file" accept="${format.accept}" data-role="file" data-testid="${id}-file">
          ${icon("upload")}<strong>Drop your own file here</strong>
          <span>or choose one. It stays in your browser.</span>
        </label>
      </section>

      <section class="workspace" data-role="workspace" hidden>
        <div class="filebar">
          <div class="filename"><strong data-role="name" data-testid="${id}-name"></strong> <span class="muted" data-role="size"></span></div>
          <div class="filebar-actions">
            <button type="button" class="btn small" data-role="save" data-testid="${id}-save">${icon("download")}Download edited file</button>
            <button type="button" class="btn small secondary" data-role="pdf" data-testid="${id}-pdf">${icon("pdf")}Download PDF</button>
            <button type="button" class="btn small secondary" data-role="change" data-testid="${id}-change">${icon("folder")}Change file</button>
          </div>
        </div>
        <div class="stage">
          <div class="preview" data-role="preview" data-testid="${id}-preview">
            <div class="preview-bar">
              <div class="seg" role="group" aria-label="View">
                <button type="button" class="seg-btn" data-role="view-pages" data-testid="${id}-view-pages" aria-pressed="true">${escapeHtml(format.viewName)}</button>
                <button type="button" class="seg-btn" data-role="view-pdf" data-testid="${id}-view-pdf" aria-pressed="false">PDF</button>
              </div>
              <div class="pager" data-role="pager">
                <button type="button" class="seg-btn" data-role="prev" aria-label="Previous">&lsaquo;</button>
                <span data-role="where" data-testid="${id}-where"></span>
                <button type="button" class="seg-btn" data-role="next" aria-label="Next">&rsaquo;</button>
              </div>
            </div>
            <div class="canvas" data-role="canvas">
              <img class="page" alt="" data-role="page" data-testid="${id}-page" draggable="false" hidden>
              <iframe class="pdf-frame" title="PDF preview" data-role="frame" data-testid="${id}-frame" hidden></iframe>
              <div class="loading" data-role="loading" data-testid="${id}-loading" hidden>
                <div class="loading-line"><span class="spinner"></span><span data-role="loading-text"></span></div>
                <progress max="100" data-role="loading-bar"></progress>
                <div class="loading-detail" data-role="loading-detail"></div>
              </div>
            </div>
            <div class="thumbs" data-role="thumbs" data-testid="${id}-thumbs"></div>
          </div>

          <aside class="side">
            <div class="seg side-tabs" role="tablist">
              <button type="button" class="seg-btn" role="tab" data-role="tab-info" data-testid="${id}-tab-info" aria-selected="true">Info</button>
              <button type="button" class="seg-btn" role="tab" data-role="tab-result" data-testid="${id}-tab-result" aria-selected="false">Result</button>
            </div>
            <div class="info" data-role="info" data-testid="${id}-info"></div>
            <div class="result" data-role="result" data-testid="${id}-result" hidden>
              <div class="muted" data-role="result-title"></div>
              <pre data-role="result-text"></pre>
            </div>
          </aside>
        </div>

        <section class="ops" data-role="ops"></section>
      </section>`;
    this.root = root;

    this.renderSamples();
    this.renderOperations();

    this.$("file").addEventListener("change", (event) => {
      const file = event.target.files[0];
      event.target.value = "";
      if (file) this.openFile(file);
    });
    const drop = this.$("drop");
    for (const type of ["dragenter", "dragover"]) {
      drop.addEventListener(type, (event) => {
        event.preventDefault();
        drop.classList.add("over");
      });
    }
    for (const type of ["dragleave", "drop"]) drop.addEventListener(type, () => drop.classList.remove("over"));
    drop.addEventListener("drop", (event) => {
      event.preventDefault();
      const file = event.dataTransfer?.files?.[0];
      if (file) this.openFile(file);
    });
    this.$("save").addEventListener("click", (event) => this.download(event.currentTarget));
    this.$("pdf").addEventListener("click", (event) => this.downloadPdf(event.currentTarget));
    this.$("change").addEventListener("click", () => this.togglePicker());
    this.$("view-pages").addEventListener("click", () => this.setView("pages"));
    this.$("view-pdf").addEventListener("click", () => this.setView("pdf"));
    this.$("prev").addEventListener("click", () => this.select(this.current - 1));
    this.$("next").addEventListener("click", () => this.select(this.current + 1));
    this.$("tab-info").addEventListener("click", () => this.showSide("info"));
    this.$("tab-result").addEventListener("click", () => this.showSide("result"));
  }

  $(role) {
    return this.root.querySelector(`[data-role="${role}"]`);
  }

  // ------------------------------------------------------------------ the choice of a file

  renderSamples() {
    const id = this.format.id;
    const box = this.$("samples");
    for (const sample of this.app.samples?.[id] ?? []) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "sample";
      button.dataset.testid = `${id}-sample-${sample.file.replace(/\.\w+$/, "")}`;
      button.innerHTML = `<span class="sample-title">${icon("play")}${escapeHtml(sample.title)}</span><span class="sample-about">${escapeHtml(sample.about)}</span>`;
      button.addEventListener("click", () => this.loadSample(sample, button));
      box.append(button);
    }
  }

  togglePicker() {
    this.$("picker").hidden = !this.$("picker").hidden;
  }

  /** The module is started once, the first time a file is chosen. */
  async ensureModule() {
    if (this.mod) return;
    const label = `the ${this.format.label} module`;
    this.setLoading("module", `Downloading ${label}`, 0, null);
    this.mod = await this.app.loadFormat(this.format.id, (received, total) => this.setLoading("module", `Downloading ${label}`, received, total));
  }

  /** The fonts a render needs, downloaded once for the page, the first time. */
  async ensureFonts() {
    if (this.app.fontsReady) return;
    await this.app.ensureFonts((received, total) => this.setLoading("fonts", "Downloading the fonts", received, total));
  }

  async loadSample(sample, trigger) {
    await this.load(sample.title, async () => {
      const response = await fetch(asset(`./samples/${sample.file}`));
      if (!response.ok) throw new Error(`could not load the sample ${sample.file}: ${response.status} ${response.statusText}`);
      return new Uint8Array(await response.arrayBuffer());
    }, sample.file.replace(/\.\w+$/, ""), trigger, sample.file);
  }

  async openFile(file) {
    await this.load(file.name, async () => new Uint8Array(await file.arrayBuffer()), null, this.$("drop"), file.name);
  }

  /** Loads a document: the module, the bytes, the fonts, the first render. `getBytes` gives the file. */
  async load(title, getBytes, sampleId, trigger, fileName) {
    await this.run(`Opening ${title}`, async () => {
      this.$("workspace").hidden = false;
      this.$("picker").hidden = true;
      this.$("canvas").dataset.empty = this.model ? "false" : "true";
      await this.ensureModule();
      this.setLoading("open", `Opening ${title}`, 0, null);
      const bytes = await getBytes();
      const model = this.format.open(this.mod, bytes);
      this.model?.free?.();
      this.model = model;
      this.sampleId = sampleId;
      this.fileName = fileName;
      this.bytesLength = bytes.length;
      this.root.dataset.loaded = "true";
      this.root.dataset.sample = sampleId ?? "";
      await this.ensureFonts();
      await this.refresh();
      this.renderOperations();
      return `${title} is open.`;
    }, trigger).then(() => {
      // A file that did not open leaves the choice where it was.
      if (!this.model) {
        this.$("workspace").hidden = true;
        this.$("picker").hidden = false;
      }
    });
  }

  // ------------------------------------------------------------------ work, with a spinner

  say(text, kind = "") {
    this.$("status-text").textContent = text || " ";
    this.$("spinner").hidden = kind !== "work";
    this.$("status").dataset.kind = kind;
  }

  /** A line above the status, with a button: what the visitor should know, and what to do. */
  notice(text, label, action) {
    let box = this.$("notice");
    if (!box) {
      box = document.createElement("p");
      box.className = "notice";
      box.dataset.role = "notice";
      box.dataset.testid = `${this.format.id}-notice`;
      this.$("status").before(box);
    }
    const button = document.createElement("button");
    button.type = "button";
    button.className = "btn small";
    button.textContent = label;
    button.addEventListener("click", action);
    box.replaceChildren(document.createTextNode(`${text} `), button);
  }

  setBusy(busy, trigger) {
    this.busy = busy;
    this.root.dataset.busy = String(busy);
    for (const control of this.root.querySelectorAll("button, input")) control.disabled = busy;
    if (!busy) this.syncControls();
    if (trigger) {
      if (busy) trigger.setAttribute("aria-busy", "true");
      else trigger.removeAttribute("aria-busy");
    }
  }

  /** The controls that are off for a reason other than the work in progress: the end of the pages, a card that needs another file. */
  syncControls() {
    if (this.pages.length) {
      this.$("prev").disabled = this.current === 0;
      this.$("next").disabled = this.current === this.pages.length - 1;
    }
    for (const button of this.root.querySelectorAll('[data-unavailable="true"] button')) button.disabled = true;
  }

  /** The progress of one task in the preview: a download with its bytes, or a wait. `total` is null when unknown. */
  setLoading(task, text, received, total) {
    const box = this.$("loading");
    box.hidden = false;
    box.dataset.task = task;
    this.$("loading-text").textContent = text;
    const bar = this.$("loading-bar");
    bar.setAttribute("aria-label", text);
    const detail = this.$("loading-detail");
    if (total) {
      // Rounded down: 100 % is when every byte is here.
      const percent = Math.min(100, Math.floor((received / total) * 100));
      bar.value = percent;
      box.dataset.percent = String(percent);
      detail.textContent = `${megabytes(received)} / ${megabytes(total)} MB · ${percent} %`;
    } else {
      bar.removeAttribute("value");
      delete box.dataset.percent;
      detail.textContent = received ? `${megabytes(received)} MB` : "";
    }
  }

  hideLoading() {
    this.$("loading").hidden = true;
    delete this.$("loading").dataset.percent;
  }

  /**
   * One thing at a time: shows `label`, a spinner on `trigger` (the control that was used) and by the status, waits
   * until that is on the screen, runs `work`, shows what it returns, or the message of the error it threw. The calls
   * of the library are synchronous and hold the page while they run, so none is started before the spinner is drawn.
   * A worker would keep the page alive during a long one, and the document would have to live in it; the samples run
   * in milliseconds, and the spinner (a CSS animation on the compositor) goes on turning anyway.
   */
  async run(label, work, trigger) {
    if (this.busy) return;
    this.setBusy(true, trigger);
    this.say(`${label}…`, "work");
    await paint();
    try {
      const message = await work();
      this.say(message || "Done.", "ok");
    } catch (error) {
      this.say(error instanceof Error ? error.message : String(error), "error");
    } finally {
      this.hideLoading();
      this.setBusy(false, trigger);
    }
  }

  // ------------------------------------------------------------------ the document: preview and info

  /** The document changed (or was just opened): draw it again and read it again. */
  async refresh() {
    this.invalidatePdf();
    this.format.prepare?.(this.model);
    this.setLoading("render", `Drawing the ${this.format.pageName.toLowerCase()}s`, 0, null);
    await paint();
    this.renderPreview();
    await this.renderInfo();
  }

  renderPreview() {
    for (const url of this.urls) URL.revokeObjectURL(url);
    this.urls = [];
    const total = this.format.pageCount(this.model);
    const shown = Math.min(total, MAX_IMAGES);
    this.total = total;
    this.pages = [];
    const thumbs = [];
    for (let index = 0; index < shown; index++) {
      const url = this.blobUrl(this.format.renderPage(this.model, index, DPI), "image/png");
      this.pages.push(url);
      const button = document.createElement("button");
      button.type = "button";
      button.className = "thumb";
      button.setAttribute("aria-label", `${this.format.pageName} ${index + 1}`);
      button.dataset.testid = `${this.format.id}-thumb`;
      const image = document.createElement("img");
      image.src = url;
      image.alt = "";
      image.draggable = false;
      const number = document.createElement("span");
      number.textContent = String(index + 1);
      button.append(image, number);
      button.addEventListener("click", () => this.select(index));
      thumbs.push(button);
    }
    this.$("thumbs").replaceChildren(...thumbs);
    this.$("thumbs").hidden = shown < 2;
    this.$("pager").hidden = shown < 2;
    this.select(Math.min(this.current, shown - 1));
  }

  select(index) {
    if (!this.pages.length) return;
    this.current = Math.max(0, Math.min(this.pages.length - 1, index));
    const page = this.$("page");
    page.src = this.pages[this.current];
    page.alt = `${this.format.pageName} ${this.current + 1}`;
    if (this.view === "pages") page.hidden = false;
    const more = this.total > this.pages.length ? ` of ${this.total}` : ` / ${this.pages.length}`;
    this.$("where").textContent = `${this.format.pageName} ${this.current + 1}${more}`;
    this.$("prev").disabled = this.current === 0;
    this.$("next").disabled = this.current === this.pages.length - 1;
    for (const [at, thumb] of [...this.$("thumbs").children].entries()) thumb.setAttribute("aria-current", String(at === this.current));
  }

  setView(view) {
    this.view = view;
    this.$("view-pages").setAttribute("aria-pressed", String(view === "pages"));
    this.$("view-pdf").setAttribute("aria-pressed", String(view === "pdf"));
    this.$("page").hidden = view !== "pages";
    this.$("frame").hidden = view !== "pdf";
    this.$("pager").hidden = view !== "pages" || this.pages.length < 2;
    this.$("thumbs").hidden = view !== "pages" || this.pages.length < 2;
    if (view === "pdf") {
      this.pdfUrl ??= this.blobUrl(this.format.pdf(this.model), "application/pdf");
      this.$("frame").src = this.pdfUrl;
    }
  }

  invalidatePdf() {
    this.pdfUrl = null;
    this.$("frame").removeAttribute("src");
    if (this.view === "pdf") this.view = "pages";
    this.$("view-pages").setAttribute("aria-pressed", "true");
    this.$("view-pdf").setAttribute("aria-pressed", "false");
    this.$("frame").hidden = true;
  }

  blobUrl(bytes, type) {
    const url = URL.createObjectURL(new Blob([bytes], { type }));
    this.urls.push(url);
    return url;
  }

  async renderInfo() {
    const bytes = this.format.save(this.model);
    this.bytesLength = bytes.length;
    this.$("name").textContent = this.fileName;
    this.$("size").textContent = kilobytes(bytes.length);
    const info = this.$("info");
    info.replaceChildren();
    await this.format.renderInfo(this, info, bytes);
  }

  showSide(tab) {
    this.$("info").hidden = tab !== "info";
    this.$("result").hidden = tab !== "result";
    this.$("tab-info").setAttribute("aria-selected", String(tab === "info"));
    this.$("tab-result").setAttribute("aria-selected", String(tab === "result"));
  }

  // ------------------------------------------------------------------ the calls

  /** The full script a user would write to do what the card does: the package, the file, the call, the save. */
  script(code) {
    return this.format.script(code, this.fileName || `sample.${this.format.ext}`);
  }

  renderOperations() {
    const id = this.format.id;
    const root = this.$("ops");
    root.replaceChildren();
    const intro = document.createElement("div");
    intro.className = "ops-head";
    intro.innerHTML = `<h2 class="step-title">${icon("edit")}What a program can do with it</h2>
      <p class="muted">Each card is a call of the library. The code is what runs; the arguments are the fields.</p>`;
    root.append(intro);
    let group = null;
    let grid = null;
    for (const op of this.operations) {
      if (op.group !== group) {
        group = op.group;
        const title = document.createElement("h3");
        title.className = "group";
        title.innerHTML = `${icon(groupIcon[group] ?? "edit")}${escapeHtml(group)}`;
        grid = document.createElement("div");
        grid.className = "op-grid";
        root.append(title, grid);
      }
      grid.append(this.operationCard(op, id));
    }
  }

  operationCard(op, id) {
    const card = document.createElement("article");
    card.className = "op";
    card.dataset.op = op.id;
    const args = op.args ?? [];
    const available = op.applies ? op.applies(this) : true;
    card.innerHTML = `
      <h4>${icon(op.icon ?? "edit")}${escapeHtml(op.title)}</h4>
      <p class="op-about">${escapeHtml(op.about)}</p>
      <form class="op-form" data-role="form" autocomplete="off">
        ${args
          .map((arg) => {
            const value = typeof arg.value === "function" ? arg.value(this) : arg.value ?? "";
            const field =
              arg.options
                ? `<select name="${arg.name}">${arg.options.map((o) => `<option value="${escapeHtml(o)}"${o === value ? " selected" : ""}>${escapeHtml(o)}</option>`).join("")}</select>`
                : `<input type="text" name="${arg.name}" value="${escapeHtml(value)}" spellcheck="false">`;
            return `<label><code>${escapeHtml(arg.name)}</code>${field}</label>`;
          })
          .join("")}
        <button type="submit" class="btn" data-testid="${id}-op-${op.id}">${icon("play")}Run</button>
      </form>
      <div class="code">
        <pre><code data-role="code"></code></pre>
        <button type="button" class="copy" data-role="copy" data-testid="${id}-copy-${op.id}">${icon("copy")}<span data-role="copy-label">Copy code</span></button>
      </div>
      <p class="op-note" data-role="note" hidden></p>`;
    const form = card.querySelector("form");
    const code = card.querySelector('[data-role="code"]');
    const note = card.querySelector('[data-role="note"]');
    const values = () => Object.fromEntries(new FormData(form));
    const show = () => {
      try {
        code.textContent = op.code(values(), this);
        code.dataset.error = "false";
      } catch (error) {
        code.textContent = `// ${error.message}`;
        code.dataset.error = "true";
      }
    };
    show();
    form.addEventListener("input", show);
    if (available !== true) {
      note.hidden = false;
      note.textContent = available;
      form.querySelector("button").disabled = true;
      card.dataset.unavailable = "true";
    }
    card.querySelector('[data-role="copy"]').addEventListener("click", async (event) => {
      const label = event.currentTarget.querySelector('[data-role="copy-label"]');
      try {
        await navigator.clipboard.writeText(this.script(op.code(values(), this)));
        label.textContent = "Copied";
      } catch {
        label.textContent = "Select the code to copy it";
      }
      setTimeout(() => (label.textContent = "Copy code"), 1800);
    });
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      this.runOperation(op, values(), event.submitter, card);
    });
    return card;
  }

  async runOperation(op, args, trigger) {
    await this.run(op.title, async () => {
      const code = op.code(args, this);
      const scope = { [this.format.modelName]: this.model, [this.format.className]: this.mod[this.format.className] };
      // The code of the card, run as it is shown; a `result` it declares is what it gives back.
      const body = `${code}\n;return typeof result === "undefined" ? undefined : result;`;
      let result;
      try {
        result = await new AsyncFunction(...Object.keys(scope), body)(...Object.values(scope));
      } catch (error) {
        // The calls before the one that failed did change the document: show it as it is now, then the error.
        await this.refresh().catch(() => {});
        throw error;
      }
      await this.refresh();
      if (typeof result === "string" && op.showsResult) {
        this.showResult(op.title, result);
        return `${op.title}: ${result.length.toLocaleString("en")} characters, shown beside the preview.`;
      }
      this.showSide("info");
      return op.message ? op.message(result, this) : `${op.title}: done.`;
    }, trigger);
  }

  showResult(title, text) {
    this.$("result-title").textContent = title;
    this.$("result-text").textContent = text;
    this.showSide("result");
  }

  // ------------------------------------------------------------------ the files

  download(trigger) {
    this.run("Saving", async () => {
      const bytes = this.format.save(this.model);
      this.saveBytes(bytes, this.format.mime, `${this.baseName()}-edited.${this.format.ext}`);
      return `${this.baseName()}-edited.${this.format.ext} saved (${kilobytes(bytes.length)}).`;
    }, trigger);
  }

  downloadPdf(trigger) {
    this.run("Making the PDF", async () => {
      const bytes = this.format.pdf(this.model);
      this.saveBytes(bytes, "application/pdf", `${this.baseName()}.pdf`);
      return `${this.baseName()}.pdf saved (${kilobytes(bytes.length)}).`;
    }, trigger);
  }

  saveBytes(bytes, type, name) {
    const link = document.createElement("a");
    link.href = this.blobUrl(bytes, type);
    link.download = name;
    document.body.append(link);
    link.click();
    link.remove();
  }

  baseName() {
    const base = this.fileName.replace(/\.\w+$/, "") || this.format.id;
    return base.replace(/[^\w.-]+/g, "-");
  }

  /** Shows the tab: the module is not loaded before a file is chosen. */
  show() {
    this.root.hidden = false;
  }
}
