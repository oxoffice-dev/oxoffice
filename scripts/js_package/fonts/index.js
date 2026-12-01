// `oxoffice/fonts` for browsers and bundlers: the fonts are files next to this module, fetched by a URL relative to
// it, once.
import { loadFontsWith } from "./core.js";

async function read(name) {
  const response = await fetch(new URL(name, import.meta.url));
  if (!response.ok) throw new Error(`could not load the font file ${name}: ${response.status} ${response.statusText}`);
  return new Uint8Array(await response.arrayBuffer());
}

/**
 * Loads the fonts the renders use, once for every format, and gives them to the format modules that are started
 * now or later. Call it, and wait for it, before the first render; it is a no-op afterwards.
 */
export function loadFonts() {
  return loadFontsWith(read);
}
