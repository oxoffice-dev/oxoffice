// One tab of the demo: the file, its edits, what it reads back, and what it makes of it (PDF, images, a saved file).
// Everything format-specific is in docx.js, pptx.js and xlsx.js; this file is the shared part.

// A page of a document, a slide or a printed sheet is drawn at this resolution, and only the first ones are shown:
// the demo draws on the page's own thread, and a long file would hold it for seconds.
const IMAGE_DPI = 96;
const MAX_IMAGES = 12;

// A change of the page is drawn at the next frame: wait for two, so that what was set (a spinner, a disabled button) is on
// the screen before a synchronous call of the module holds the thread. A hidden tab draws no frames: do not wait for it.
const paint = () =>
  Promise.race([
    new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
    new Promise((resolve) => setTimeout(resolve, 250)),
  ]);

export const escapeHtml = (text) =>
  String(text).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

export class Panel {
  constructor(format, app) {
    this.format = format;
    this.app = app;
    this.model = null;
    this.busy = false;
    this.ready = null;
    this.urls = [];
    this.source = "";

    const root = document.createElement("section");
    root.className = "panel";
    root.id = `panel-${format.id}`;
    root.setAttribute("role", "tabpanel");
    root.setAttribute("aria-labelledby", `tab-${format.id}`);
    root.hidden = true;
    root.dataset.format = format.id;
    root.innerHTML = `
      <p class="lead">${format.intro}</p>
      <div class="card">
        <h3><span class="step">1</span>Start from a file</h3>
        <div class="row">
          <button type="button" class="btn" data-role="sample" data-testid="${format.id}-sample">Make the sample</button>
          <label class="btn secondary" data-testid="${format.id}-open">Choose a ${escapeHtml(format.label)} file
            <input type="file" accept="${format.accept}" data-role="file" data-testid="${format.id}-file">
          </label>
        </div>
        <p class="note">Now working on: <strong data-role="source">loading&hellip;</strong>. A file you choose stays in this browser tab.</p>
      </div>
      <div class="card">
        <h3><span class="step">2</span>Edit</h3>
        ${format.editHtml}
      </div>
      <div class="card read">
        <h3><span class="step">3</span>Read</h3>
        ${format.readHtml}
      </div>
      <div class="card">
        <h3><span class="step">4</span>Convert, draw and save</h3>
        <div class="row">
          <button type="button" class="btn" data-role="pdf" data-testid="${format.id}-pdf">Convert to PDF</button>
          <button type="button" class="btn" data-role="images" data-testid="${format.id}-images">${escapeHtml(format.imagesLabel)}</button>
          <button type="button" class="btn secondary" data-role="save" data-testid="${format.id}-save">Download the .${format.ext} file</button>
        </div>
        <p class="status" role="status" data-role="status" data-testid="${format.id}-status"><span class="spinner" data-role="spinner" hidden></span><span data-role="status-text">&nbsp;</span></p>
        <div class="downloads" data-role="downloads"></div>
        <div data-role="pdf-out" hidden>
          <p class="out-note"><a class="btn secondary" data-role="pdf-link" data-testid="${format.id}-pdf-link">Download the PDF</a></p>
          <iframe class="pdf-frame" data-role="pdf-frame" data-testid="${format.id}-pdf-frame" title="PDF preview"></iframe>
        </div>
        <div class="gallery" data-role="gallery" data-testid="${format.id}-gallery"></div>
      </div>`;
    this.root = root;

    this.$("sample").addEventListener("click", (event) => this.useSample(event.currentTarget));
    this.$("file").addEventListener("change", (event) => this.openFile(event.target));
    this.$("pdf").addEventListener("click", (event) => this.convertToPdf(event.currentTarget));
    this.$("images").addEventListener("click", (event) => this.drawImages(event.currentTarget));
    this.$("save").addEventListener("click", (event) => this.save(event.currentTarget));
    format.bind(this);
  }

  $(role) {
    return this.root.querySelector(`[data-role="${role}"]`);
  }

  /** Runs `handler(form)` when the form of `role` is submitted, as an edit: the model changes, the outputs are stale. */
  onSubmit(role, label, handler) {
    const form = this.$(role);
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      this.run(
        label,
        async () => {
          const message = await handler(Object.fromEntries(new FormData(form)));
          this.changed();
          return message;
        },
        event.submitter,
      );
    });
  }

  setStatus(text, kind = "") {
    const status = this.$("status");
    this.$("status-text").textContent = text || "\u00a0";
    this.$("spinner").hidden = kind !== "work";
    status.dataset.kind = kind;
  }

  /**
   * A progress bar for one download, left on the page when it is done: returns `report(received, total)`, with
   * `total` null when the size is not known (the bar then only counts bytes).
   */
  download(name, label) {
    this.$("downloads").querySelector(`[data-name="${name}"]`)?.remove();
    const row = document.createElement("div");
    row.className = "dl";
    row.dataset.name = name;
    row.dataset.testid = `${this.format.id}-download-${name}`;
    row.innerHTML = `<div class="dl-line"><span>${escapeHtml(label)}</span><span data-role="count"></span></div>
      <progress max="100" aria-label="${escapeHtml(label)}"></progress>`;
    this.$("downloads").append(row);
    const bar = row.querySelector("progress");
    const count = row.querySelector('[data-role="count"]');
    const mb = (bytes) => (bytes / 1048576).toFixed(1);
    return (received, total) => {
      if (total) {
        // Rounded down: 100 % is only when every byte is here.
        const percent = Math.min(100, Math.floor((received / total) * 100));
        bar.value = percent;
        row.dataset.percent = String(percent);
        count.textContent = `${mb(received)} / ${mb(total)} MB (${percent} %)`;
        row.dataset.state = received >= total ? "done" : "loading";
      } else {
        bar.removeAttribute("value");
        delete row.dataset.percent;
        count.textContent = `${mb(received)} MB`;
        row.dataset.state = "loading";
      }
    };
  }

  setBusy(busy, trigger) {
    this.busy = busy;
    this.root.dataset.busy = String(busy);
    for (const control of this.root.querySelectorAll("button, input[type=file]")) control.disabled = busy;
    // The control that started the work shows a spinner of its own.
    if (trigger) {
      if (busy) trigger.setAttribute("aria-busy", "true");
      else trigger.removeAttribute("aria-busy");
    }
  }

  /**
   * One thing at a time: shows `label` and a spinner (on `trigger`, the control that was used, and by the status),
   * waits until that is on the screen, runs `work`, shows what it returns, or the message of the error it threw.
   * The calls of the module are synchronous and hold the page while they run: they are not started before the
   * spinner is drawn. A worker would keep the page alive during a long one, and the model would have to live in it;
   * the sample runs in milliseconds, and the spinner (a CSS animation on the compositor) goes on turning anyway.
   */
  async run(label, work, trigger) {
    if (this.busy) return;
    this.setBusy(true, trigger);
    this.setStatus(`${label}\u2026`, "work");
    await paint();
    try {
      const message = await work();
      this.setStatus(message || "Done.", "ok");
    } catch (error) {
      this.setStatus(error instanceof Error ? error.message : String(error), "error");
    } finally {
      this.setBusy(false, trigger);
    }
  }

  /** The module is loaded and the sample made, once, the first time the tab is shown. */
  show() {
    this.ready ??= this.run(`Loading the ${this.format.label} module`, async () => {
      const report = this.download("module", `${this.format.label} module`);
      this.mod = await this.app.loadFormat(this.format.id, report);
      this.model = this.format.make(this.mod);
      this.setSource("a sample made on this page, with the library");
      this.changed();
      return `The ${this.format.label} module is ready (version ${this.app.version}).`;
    }).then(() => {
      // A failed load can be tried again by showing the tab once more.
      if (!this.model) this.ready = null;
    });
    return this.ready;
  }

  setSource(name) {
    this.source = name;
    this.$("source").textContent = name;
  }

  useSample(trigger) {
    this.run("Making the sample", async () => {
      this.model?.free?.();
      this.model = this.format.make(this.mod);
      this.setSource("a sample made on this page, with the library");
      this.changed();
      return "The sample is ready.";
    }, trigger);
  }

  openFile(input) {
    const file = input.files[0];
    input.value = "";
    if (!file) return;
    this.run(`Opening ${file.name}`, async () => {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const model = this.format.open(this.mod, bytes);
      this.model?.free?.();
      this.model = model;
      this.setSource(file.name);
      this.changed();
      return `${file.name} is open (${(bytes.length / 1024).toFixed(0)} KB).`;
    }, input.closest("label"));
  }

  /** The model changed: read it again, and drop the PDF and the images made from the earlier one. */
  changed() {
    this.clearOutputs();
    this.format.read(this);
  }

  clearOutputs() {
    for (const url of this.urls) URL.revokeObjectURL(url);
    this.urls = [];
    this.$("pdf-out").hidden = true;
    this.$("pdf-frame").removeAttribute("src");
    this.$("gallery").replaceChildren();
  }

  blobUrl(bytes, type) {
    const url = URL.createObjectURL(new Blob([bytes], { type }));
    this.urls.push(url);
    return url;
  }

  /** The fonts a render needs, downloaded the first time with a progress bar, then the status goes back to the work. */
  async withFonts(label) {
    if (!this.app.fontsReady) {
      const report = this.download("fonts", "Fonts, shared by the three formats");
      await this.app.ensureFonts((received, total) => {
        report(received, total);
        this.setStatus("Downloading the fonts\u2026", "work");
      });
      this.setStatus(`${label}\u2026`, "work");
      await paint();
    }
  }

  convertToPdf(trigger) {
    this.run("Converting to PDF", async () => {
      await this.withFonts("Converting to PDF");
      const started = performance.now();
      const pdf = this.format.pdf(this.model);
      const seconds = ((performance.now() - started) / 1000).toFixed(2);
      const url = this.blobUrl(pdf, "application/pdf");
      const link = this.$("pdf-link");
      link.href = url;
      link.download = `${this.baseName()}.pdf`;
      const frame = this.$("pdf-frame");
      frame.dataset.bytes = String(pdf.length);
      frame.src = url;
      this.$("pdf-out").hidden = false;
      return `PDF made in ${seconds} s (${(pdf.length / 1024).toFixed(0)} KB). It is shown below and can be downloaded.`;
    }, trigger);
  }

  drawImages(trigger) {
    this.run("Drawing the pages", async () => {
      await this.withFonts("Drawing the pages");
      const started = performance.now();
      const total = this.format.pageCount(this.model);
      const shown = Math.min(total, MAX_IMAGES);
      const figures = [];
      for (let index = 0; index < shown; index++) {
        const png = this.format.renderPage(this.model, index, IMAGE_DPI);
        const figure = document.createElement("figure");
        const image = document.createElement("img");
        image.src = this.blobUrl(png, "image/png");
        image.alt = `${this.format.pageName} ${index + 1}`;
        const caption = document.createElement("figcaption");
        caption.textContent = `${this.format.pageName} ${index + 1}`;
        figure.append(image, caption);
        figures.push(figure);
      }
      this.$("gallery").replaceChildren(...figures);
      const seconds = ((performance.now() - started) / 1000).toFixed(2);
      const more = total > shown ? ` of ${total}` : "";
      return `${shown}${more} image${shown === 1 ? "" : "s"} drawn in ${seconds} s.`;
    }, trigger);
  }

  save(trigger) {
    this.run("Saving", async () => {
      const bytes = this.format.save(this.model);
      const link = document.createElement("a");
      link.href = this.blobUrl(bytes, this.format.mime);
      link.download = `${this.baseName()}-edited.${this.format.ext}`;
      document.body.append(link);
      link.click();
      link.remove();
      return `${link.download} saved (${(bytes.length / 1024).toFixed(0)} KB).`;
    }, trigger);
  }

  baseName() {
    const name = this.source.endsWith(`.${this.format.ext}`) ? this.source.slice(0, -this.format.ext.length - 1) : this.format.id;
    return name.replace(/[^\w.-]+/g, "-");
  }
}
