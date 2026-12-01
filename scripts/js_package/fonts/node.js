// `oxoffice/fonts` for Node.js: the fonts are files next to this module, read from the disk, once.
import { loadFontsWith } from "./core.js";

async function read(name) {
  const { default: fs } = await import("node:fs/promises");
  return new Uint8Array(await fs.readFile(new URL(name, import.meta.url)));
}

/**
 * Loads the fonts the renders use, once for every format, and gives them to the format modules that are started
 * now or later. Call it, and wait for it, before the first render; it is a no-op afterwards.
 */
export function loadFonts() {
  return loadFontsWith(read);
}
