/**
 * Loads the fonts the renders use, once for every format, and gives them to the format modules that are started
 * now or later. Call it, and wait for it, before the first render; it is a no-op afterwards.
 */
export function loadFonts(): Promise<void>;
