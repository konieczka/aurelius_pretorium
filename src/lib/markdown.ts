import { marked } from "marked";
import DOMPurify from "dompurify";
import { localLink } from "./localLinks";
import { app, openLinkedFile } from "./state.svelte";

// Previewed markdown comes from any repo (READMEs, skills) and is shown in a window that can run shell commands
// through the backend: sanitizing is mandatory, and nothing in it may navigate, submit or embed anything.
const FORBID_TAGS = ["form", "button", "input", "select", "textarea", "iframe", "frame", "object", "embed", "base", "meta", "link", "style", "area", "map"];
const FORBID_ATTR = ["style", "action", "formaction", "target"];

export const renderMarkdown = (text: string) => DOMPurify.sanitize(marked.parse(text, { async: false }), { FORBID_TAGS, FORBID_ATTR });

/** Click handler for a preview: links don't navigate (the window only ever shows the app). */
export const blockLinks = (ev: MouseEvent) => (ev.target as Element).closest("a, area") && ev.preventDefault();

// Keep file: links (and file:line, also treated as a scheme) as inert fragments. Never relax the URL policy
// for images or other attributes, or for Markdown that came from GitHub.
const local = DOMPurify();
local.addHook("uponSanitizeAttribute", (node, attr) => {
  if (node.localName === "a" && attr.attrName === "href" && localLink(attr.attrValue)) attr.attrValue = "#local:" + attr.attrValue;
});
export const renderLocalMarkdown = (text: string) => local.sanitize(marked.parse(text, { async: false }), { FORBID_TAGS, FORBID_ATTR });

export function documentLink(ev: MouseEvent, documentPath: string, from?: string) {
  const anchor = (ev.target as Element).closest("a, area");
  if (!anchor) return;
  ev.preventDefault();
  const href = anchor.getAttribute("href");
  if (!href?.startsWith("#local:")) return;
  const ref = localLink(href.slice(7));
  const dir = documentPath ? documentPath.slice(0, documentPath.lastIndexOf("/")) || "/" : app.workspace;
  if (ref) openLinkedFile(ev, ref, [dir], from);
}
