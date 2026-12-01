// The icons of the page: one inline SVG sprite (in index.html, `<symbol id="i-...">`), the same stroke style for all, no
// icon font and nothing fetched, so the content security policy needs nothing for them. An icon only decorates a text
// that already says what the control does (it is `aria-hidden`), so the accessible names are the words.

/** The markup of the icon called `name`, to put before the text of a button or a heading. */
export const icon = (name) => `<svg class="ic" aria-hidden="true" focusable="false"><use href="#i-${name}"/></svg>`;

// The icon of each format's tab and sample card.
export const formatIcon = { docx: "word", pptx: "slides", xlsx: "sheet" };

// The icon of each group of calls.
export const groupIcon = { Edit: "edit", Review: "comment", Calculate: "calc", Order: "order", Export: "export" };
