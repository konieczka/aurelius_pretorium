// Comments inside a diff: a "+" in the gutter starts one, and each shows as a block under its line. What's shown comes
// from outside (`setInline`), so a list changing doesn't rebuild the diff, or lose the scroll position or a draft.
import { RangeSetBuilder, StateEffect, StateField, type Extension } from "@codemirror/state";
import { Decoration, EditorView, GutterMarker, WidgetType, gutter, type DecorationSet } from "@codemirror/view";

export type InlineComment =
  | { key: string; kind: "saved"; line: number; body: string; sent: boolean; onResolve: () => void; onDelete: () => void }
  | { key: string; kind: "draft"; line: number; text: () => string; onInput: (text: string) => void; onSave: () => void; onCancel: () => void };

/** Show these under their lines, replacing what's shown. */
export const setInline = StateEffect.define<InlineComment[]>();

const button = (text: string, label: string, onclick: () => void) => {
  const b = document.createElement("button");
  b.type = "button";
  b.textContent = text;
  b.setAttribute("aria-label", label);
  b.onclick = onclick;
  return b;
};

class CommentWidget extends WidgetType {
  constructor(readonly c: InlineComment) {
    super();
  }
  // The same comment keeps its DOM where it can. A draft's text is kept outside it (`text`, `onInput`), as the editor may
  // rebuild it anyway.
  eq(o: CommentWidget) {
    if (this.c.key !== o.c.key || this.c.kind !== o.c.kind) return false;
    return this.c.kind === "draft" || o.c.kind === "draft" || (this.c.body === o.c.body && this.c.sent === o.c.sent);
  }
  toDOM() {
    const box = document.createElement("div");
    box.className = `cm-inline-comment ${this.c.kind}`;
    const c = this.c;
    const acts = document.createElement("div");
    acts.className = "acts";
    if (c.kind === "saved") {
      const body = document.createElement("div");
      body.className = "body";
      body.textContent = c.body; // an agent's or a reviewer's text: never markup
      const state = document.createElement("span");
      state.className = "state";
      state.textContent = c.sent ? "Sent to agent" : "Not sent yet";
      acts.append(state, button("Resolve", "Resolve this comment", c.onResolve), button("Delete", "Delete this comment", c.onDelete));
      box.append(body, acts);
    } else {
      const text = document.createElement("textarea");
      text.rows = 3;
      text.placeholder = "What should change here?";
      text.setAttribute("aria-label", "Comment");
      text.value = c.text();
      text.oninput = () => c.onInput(text.value);
      text.onkeydown = (e) => {
        if (e.key === "Enter" && e.metaKey) c.onSave();
        if (e.key === "Escape") c.onCancel();
        e.stopPropagation(); // the editor's keys aren't for this box
      };
      acts.append(button("Save", "Save comment", c.onSave), button("Cancel", "Cancel comment", c.onCancel));
      box.append(text, acts);
      requestAnimationFrame(() => text.focus());
    }
    return box;
  }
  ignoreEvent() {
    return true; // typing and clicking in it belong to it, not the editor
  }
}

const inline = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(set, tr) {
    set = set.map(tr.changes);
    for (const e of tr.effects) {
      if (!e.is(setInline)) continue;
      const b = new RangeSetBuilder<Decoration>();
      for (const c of [...e.value].sort((x, y) => x.line - y.line)) {
        if (c.line < 1 || c.line > tr.state.doc.lines) continue;
        const end = tr.state.doc.line(c.line).to;
        b.add(end, end, Decoration.widget({ widget: new CommentWidget(c), block: true, side: 1 }));
      }
      set = b.finish();
    }
    return set;
  },
  provide: (f) => EditorView.decorations.from(f),
});

class Plus extends GutterMarker {
  toDOM() {
    const s = document.createElement("span");
    s.className = "cm-comment-plus";
    s.textContent = "+";
    return s;
  }
}
const plus = new Plus();

const theme = EditorView.theme({
  ".cm-comment-gutter": { width: "16px", cursor: "pointer" },
  ".cm-comment-plus": { display: "block", color: "var(--muted-foreground)", opacity: "0", textAlign: "center", transition: "opacity var(--dur-quick) var(--ease-standard)" },
  ".cm-comment-gutter .cm-gutterElement:hover .cm-comment-plus": { opacity: "1", color: "var(--foreground)" },
  ".cm-inline-comment": {
    margin: "4px 8px 4px 0",
    padding: "8px 10px",
    border: "1px solid var(--border)",
    borderRadius: "8px",
    background: "var(--muted)",
    color: "var(--foreground)",
    fontFamily: "var(--font-sans, system-ui)",
    fontSize: "12.5px",
    whiteSpace: "normal",
  },
  ".cm-inline-comment .body": { whiteSpace: "pre-wrap", overflowWrap: "anywhere" },
  ".cm-inline-comment textarea": { boxSizing: "border-box", width: "100%", padding: "6px 8px", border: "1px solid var(--input)", borderRadius: "6px", background: "var(--surface)", color: "inherit", font: "inherit", resize: "vertical" },
  ".cm-inline-comment .acts": { display: "flex", alignItems: "center", justifyContent: "flex-end", gap: "8px", marginTop: "6px" },
  ".cm-inline-comment .state": { flex: "1", color: "var(--muted-foreground)", fontSize: "11.5px" },
  ".cm-inline-comment button": { padding: "2px 8px", border: "1px solid var(--border-strong)", borderRadius: "6px", background: "none", color: "inherit", font: "inherit", fontSize: "11.5px", cursor: "pointer" },
});

/** Comments in a diff. `onAdd`: the "+" of a line was clicked: its number (from 1) and its text. */
export function commentExtension(onAdd: (line: number, text: string) => void): Extension {
  return [
    inline,
    theme,
    gutter({
      class: "cm-comment-gutter",
      lineMarker: () => plus,
      initialSpacer: () => plus,
      domEventHandlers: {
        mousedown(view, block) {
          const line = view.state.doc.lineAt(block.from);
          onAdd(line.number, line.text);
          return true;
        },
      },
    }),
  ];
}
