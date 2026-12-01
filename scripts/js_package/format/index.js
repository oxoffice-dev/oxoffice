// The entry of a format for browsers and bundlers (`oxoffice/docx`, `oxoffice/pptx`, `oxoffice/xlsx`): the module
// wasm-bindgen generated (glue.js), and the one thing it does not do, taking part in the shared fonts: once the module
// is started it is handed the fonts as soon as `loadFonts()` (oxoffice/fonts) has them.
import init, { initSync as startSync, registerFonts } from "./glue.js";
import { attach } from "../fonts/core.js";

export * from "./glue.js";

export default async function (input) {
  const started = await init(input);
  attach(registerFonts);
  return started;
}

export function initSync(module) {
  const started = startSync(module);
  attach(registerFonts);
  return started;
}
