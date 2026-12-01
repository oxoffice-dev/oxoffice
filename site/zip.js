// The document properties (title, author) of an Office file: its `docProps/core.xml`, read from the zip with the
// browser's own decompression. A small reader for the one part the page wants; the library does the rest.

const u16 = (view, at) => view.getUint16(at, true);
const u32 = (view, at) => view.getUint32(at, true);

async function inflate(bytes) {
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

/** The bytes of one part of a zip, or null. */
async function readPart(bytes, wanted) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let end = bytes.length - 22;
  while (end >= 0 && u32(view, end) !== 0x06054b50) end--;
  if (end < 0) return null;
  let at = u32(view, end + 16);
  for (let entries = u16(view, end + 10); entries > 0; entries--) {
    if (u32(view, at) !== 0x02014b50) return null;
    const method = u16(view, at + 10);
    const size = u32(view, at + 20);
    const nameLength = u16(view, at + 28);
    const extra = u16(view, at + 30);
    const comment = u16(view, at + 32);
    const local = u32(view, at + 42);
    const name = new TextDecoder().decode(bytes.subarray(at + 46, at + 46 + nameLength));
    if (name === wanted) {
      const start = local + 30 + u16(view, local + 26) + u16(view, local + 28);
      const data = bytes.subarray(start, start + size);
      return method === 0 ? data : method === 8 ? inflate(data) : null;
    }
    at += 46 + nameLength + extra + comment;
  }
  return null;
}

const decode = (text) =>
  text.replace(/&(lt|gt|amp|quot|apos);/g, (_, name) => ({ lt: "<", gt: ">", amp: "&", quot: '"', apos: "'" })[name]);

/** `{ title, author }` of a .docx, .pptx or .xlsx (a missing one is an empty text). */
export async function documentProperties(bytes) {
  try {
    const part = await readPart(bytes, "docProps/core.xml");
    const xml = part ? new TextDecoder().decode(part) : "";
    const pick = (tag) => decode(new RegExp(`<${tag}[^>]*>([^<]*)</${tag}>`).exec(xml)?.[1] ?? "");
    return { title: pick("dc:title"), author: pick("dc:creator") };
  } catch {
    return { title: "", author: "" };
  }
}
