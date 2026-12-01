// Which build of the site this page is. scripts/js_site.py gives every file of a build a name that holds the build's
// id: the page's own files are requested as `app.js?v=<id>` (it rewrites the imports and the references to say so), the
// package is the folder `oxoffice-<id>/`, and the files that sit beside the page (sizes, samples) are requested with
// `?v=<id>` too. A browser that kept the files of an earlier build, because a server answered "not modified" for a file
// that had changed, or because it did not ask, can therefore never put a file of one build next to a file of another: a
// new build asks for new URLs. This module reads the id from its own URL.

export const BUILD = new URL(import.meta.url).searchParams.get("v") ?? "unversioned";

/** The URL of a file beside the page, with the build's id. */
export function asset(path) {
  const url = new URL(path, import.meta.url);
  url.searchParams.set("v", BUILD);
  return url;
}
