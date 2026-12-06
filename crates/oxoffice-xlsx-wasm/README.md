# oxoffice-xlsx-wasm

`oxoffice-xlsx-wasm` is the Excel module of the `oxoffice` JavaScript package
(`oxoffice/xlsx`). It creates or opens workbooks from bytes, reads and writes
cell values and formulas, calculates, renders to PDF and to one image per page,
and saves, in a browser or in Node.js.

## Capabilities

- Create a workbook or open XLSX bytes; serialize it without loss.
- List and add sheets; read and write the value or the formula of a cell; read
  a cell as Excel displays it; find the used range; write a sheet as CSV.
- Calculate the formulas (`recalculate`); the page's clock feeds `TODAY`,
  `NOW` and `RAND`. Read and set when they are calculated (`calculation`,
  `setCalculation`): a file saved manual opens manual, and the mode set is
  saved.
- Render a PDF and PNG images with the bundled fonts.

## Use it when

Use the package, not this crate: `scripts/build_js_package.py` builds it, and
each release attaches it. See
[specs/2026-12-01-javascript-package-and-demo.md](../../specs/2026-12-01-javascript-package-and-demo.md).
The crate is deliberately unpublished to crates.io.

## Fonts

The module is built without the bundled fonts (`oxoffice-layout` without its `bundled-fonts` feature). They are
files of the package, loaded once for every format by `loadFonts()` from `oxoffice/fonts`, which calls the
module's `registerFonts`; a render before that throws an `Error` that says so.

## Relationship

The wrapper owns a real `oxoffice_xlsx::Workbook` and only calls its facade;
an error reaches JavaScript as an `Error` with the facade's message.

## Example

```javascript
import init, { WasmWorkbook } from "oxoffice/xlsx";
import { loadFonts } from "oxoffice/fonts";

await init();
await loadFonts(); // the fonts are not in the module: a render needs them
const book = new WasmWorkbook();
book.setValue("Sheet1", "A1", 40);
book.setFormula("Sheet1", "A2", "A1+2");
book.recalculate();
book.getValue("Sheet1", "A2"); // 42
```
