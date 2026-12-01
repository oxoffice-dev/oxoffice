// The fonts every render needs, held once for the three formats. The bytes are read once (`loadFontsWith`), kept, and
// given to each format module as it starts (`attach`): the modules do not carry the fonts, each takes its copy into
// its own memory. Nothing here reads a file until `loadFonts()` is called, and an application that only opens, edits
// and saves never calls it.

const attached = new Set();
let loading;
let loaded;

/** A format module offers its `registerFonts`; it is given the fonts now if they are here, or when they come. */
export function attach(register) {
  if (attached.has(register)) return;
  attached.add(register);
  if (loaded) register(loaded.families, loaded.fonts);
}

/** Reads the manifest and the font files with `read(name)` (a promise of bytes), once, and hands them out. */
export function loadFontsWith(read) {
  if (loading) return loading;
  const run = (async () => {
    const manifest = JSON.parse(new TextDecoder().decode(await read("manifest.json")));
    const fonts = await Promise.all(manifest.fonts.map((font) => read(font.file)));
    loaded = { families: manifest.fonts.map((font) => font.family), fonts };
    for (const register of attached) register(loaded.families, loaded.fonts);
  })();
  loading = run;
  // A failed load can be tried again.
  run.catch(() => {
    if (loading === run) loading = undefined;
  });
  return run;
}
