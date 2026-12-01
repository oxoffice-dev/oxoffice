// The entry of a format for Node.js: it starts the module at once, from the bytes next to it, so that `await init()`
// is a no-op there and the same code runs in Node.js and in a browser.
import { readFileSync } from "node:fs";
import { initSync } from "./index.js";

initSync({ module: readFileSync(new URL("./glue_bg.wasm", import.meta.url)) });

export * from "./index.js";
export { default } from "./index.js";
