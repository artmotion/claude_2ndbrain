// Coloured text — `<span style="color: #hex">text</span>`.
//
// Markdown has no colour syntax of its own. Inline HTML is part of every
// Markdown dialect, and this exact form is what Obsidian (and most HTML-aware
// renderers) display as coloured text, so a vault stays portable: the colour
// is plain text in the `.md` file, reaches the Y.Text like any other edit and
// shows up wherever the note is opened. Renderers that drop inline HTML (e.g.
// GitHub) simply show the words uncoloured.
//
// Two halves:
//  - `setTextColor(hex | null)` — the command behind the editor's right-click
//    "Text color" submenu. It wraps the selection (or the word at the caret),
//    re-colours a span the selection is in, and merges the spans a selection
//    overlaps, so the document never collects nested or stacked spans.
//    `null` removes the colour.
//  - `textColorPreview` — the live-preview half: the inner text is drawn in
//    its colour and the tags fold away TOKEN-scoped (they unfold while the
//    selection touches that span), like `**` or `==`.
//
// Only a strict shape is recognised (`COLOR_SPAN_RE`): a hex colour or a plain
// CSS colour keyword, and no `<` inside. The style the editor applies is
// rebuilt from that validated value, never copied from the document.

import { EditorSelection, type ChangeSpec, type EditorState } from "@codemirror/state";
import { syntaxTree } from "@codemirror/language";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";
import { focusMoved, selectionTouches } from "./reveal";

export interface TextColor {
  key: string;
  label: string;
  hex: string;
}

/** The palette offered in the menu: readable on both themes except white. */
export const TEXT_COLORS: readonly TextColor[] = [
  { key: "white", label: "White", hex: "#ffffff" },
  { key: "blue", label: "Blue", hex: "#2f80ed" },
  { key: "green", label: "Green", hex: "#27ae60" },
  { key: "yellow", label: "Yellow", hex: "#e2b203" },
  { key: "orange", label: "Orange", hex: "#f2994a" },
  { key: "brown", label: "Brown", hex: "#9c6b3c" },
  { key: "red", label: "Red", hex: "#eb5757" },
];

const COLOR_VALUE = String.raw`#[0-9a-fA-F]{3,8}|[a-zA-Z]{3,20}`;
/** One coloured span on one line: group 1 = colour, group 2 = inner text. */
export const COLOR_SPAN_RE = new RegExp(
  String.raw`<span style="color:\s*(${COLOR_VALUE})\s*;?\s*">([^<\n]*?)</span>`,
  "g",
);
const SAFE_COLOR = new RegExp(`^(?:${COLOR_VALUE})$`);

export function openTag(hex: string): string {
  return `<span style="color: ${hex}">`;
}
export const CLOSE_TAG = "</span>";

export interface ColorSpan {
  /** Start of `<span …>`. */
  from: number;
  /** End of `</span>`. */
  to: number;
  /** First character of the coloured text (end of the open tag). */
  innerFrom: number;
  /** End of the coloured text (start of `</span>`). */
  innerTo: number;
  color: string;
}

/** Every coloured span in `text`, offsets shifted by `base`. */
export function findColorSpans(text: string, base = 0): ColorSpan[] {
  const out: ColorSpan[] = [];
  COLOR_SPAN_RE.lastIndex = 0;
  for (let m = COLOR_SPAN_RE.exec(text); m; m = COLOR_SPAN_RE.exec(text)) {
    const from = base + m.index;
    const to = from + m[0].length;
    const innerTo = to - CLOSE_TAG.length;
    const innerFrom = innerTo - m[2].length;
    out.push({ from, to, innerFrom, innerTo, color: m[1] });
  }
  return out;
}

/** A colour value the editor may put into a `style` attribute, or null. */
export function safeColor(value: string): string | null {
  return SAFE_COLOR.test(value) ? value : null;
}

/** The text between `from` and `to` with the tags of `spans` (all inside) dropped. */
function stripSpans(state: EditorState, from: number, to: number, spans: ColorSpan[]): string {
  let out = "";
  let pos = from;
  for (const s of spans) {
    out += state.sliceDoc(pos, s.from) + state.sliceDoc(s.innerFrom, s.innerTo);
    pos = s.to;
  }
  return out + state.sliceDoc(pos, to);
}

/** One line's share of a selection, trimmed like `toggleWrap` trims. */
function pieceOnLine(state: EditorState, from: number, to: number, empty: boolean) {
  if (empty) {
    const word = state.wordAt(from);
    return word ? { from: word.from, to: word.to } : { from, to };
  }
  const text = state.sliceDoc(from, to);
  const lead = text.length - text.trimStart().length;
  const trail = text.length - text.trimEnd().length;
  if (lead + trail >= text.length) return null;
  return { from: from + lead, to: to - trail };
}

/**
 * Colour the selection with `hex`, or remove its colour with `null`. Works per
 * line (an inline span cannot cross a paragraph break) and per selection range.
 */
export function setTextColor(hex: string | null) {
  return (view: EditorView): boolean => {
    const { state } = view;
    if (state.readOnly) return false;
    if (hex !== null && !safeColor(hex)) return false;
    const tr = state.changeByRange((range) => {
      const changes: ChangeSpec[] = [];
      let delta = 0;
      let selFrom: number | null = null;
      let selTo = range.to;
      const firstLine = state.doc.lineAt(range.from).number;
      const lastLine = state.doc.lineAt(range.to).number;
      for (let n = firstLine; n <= lastLine; n++) {
        const line = state.doc.line(n);
        const spans = findColorSpans(line.text, line.from);
        const caret = range.empty ? range.head : null;
        // A caret inside a coloured span acts on that span, not just a word.
        const holder = caret === null ? undefined : spans.find((s) => s.innerFrom <= caret && caret <= s.innerTo);
        const piece = holder
          ? { from: holder.innerFrom, to: holder.innerTo }
          : pieceOnLine(state, Math.max(range.from, line.from), Math.min(range.to, line.to), range.empty);
        if (!piece) continue;
        // Spans the piece overlaps are absorbed: their tags go, their extent joins.
        const hit = spans.filter(
          (s) =>
            (s.from < piece.to && piece.from < s.to) ||
            (piece.from === piece.to && s.innerFrom <= piece.from && piece.from <= s.innerTo),
        );
        const from = Math.min(piece.from, ...hit.map((s) => s.from));
        const to = Math.max(piece.to, ...hit.map((s) => s.to));
        const inner = stripSpans(state, from, to, hit);
        if (hex === null && hit.length === 0) continue;
        const insert = hex === null ? inner : openTag(hex) + inner + CLOSE_TAG;
        changes.push({ from, to, insert });
        const innerStart = from + delta + (hex === null ? 0 : openTag(hex).length);
        if (selFrom === null) selFrom = innerStart;
        selTo = innerStart + inner.length;
        delta += insert.length - (to - from);
      }
      if (selFrom === null) return { range };
      return {
        changes,
        range: range.empty && selFrom === selTo ? EditorSelection.cursor(selFrom) : EditorSelection.range(selFrom, selTo),
      };
    });
    if (!tr.changes.empty) {
      view.dispatch(state.update(tr, { scrollIntoView: true, userEvent: "input.format" }));
    }
    return true;
  };
}

/** The colour of the span the caret/selection start sits in (for the menu tick). */
export function colorAt(state: EditorState): string | null {
  const pos = state.selection.main.from;
  const line = state.doc.lineAt(pos);
  const s = findColorSpans(line.text, line.from).find((x) => x.innerFrom <= pos && pos <= x.innerTo);
  return s ? s.color.toLowerCase() : null;
}

const CODE_NODES = /^(InlineCode|CodeText|FencedCode|CodeBlock|CodeMark|HTMLBlock|OfmComment)/;

function inCode(state: EditorState, pos: number): boolean {
  for (let n: ReturnType<typeof syntaxTree>["topNode"] | null = syntaxTree(state).resolveInner(pos, 1); n; n = n.parent) {
    if (CODE_NODES.test(n.name)) return true;
  }
  return false;
}

const hideTag = Decoration.replace({});

function buildColorDecorations(view: EditorView): DecorationSet {
  const { state } = view;
  const touches = selectionTouches(state);
  const decos = [];
  for (const { from, to } of view.visibleRanges) {
    let pos = from;
    while (pos <= to) {
      const line = state.doc.lineAt(pos);
      if (line.text.includes("<span")) {
        for (const s of findColorSpans(line.text, line.from)) {
          const color = safeColor(s.color);
          if (!color || inCode(state, s.from)) continue;
          if (s.innerTo > s.innerFrom) {
            decos.push(
              Decoration.mark({
                class: "cm-text-color",
                attributes: { style: `color: ${color}`, "data-text-color": color.toLowerCase() },
              }).range(s.innerFrom, s.innerTo),
            );
          }
          if (!touches(s.from, s.to)) {
            decos.push(hideTag.range(s.from, s.innerFrom), hideTag.range(s.innerTo, s.to));
          }
        }
      }
      pos = line.to + 1;
    }
  }
  return Decoration.set(decos, true);
}

/** Live preview for coloured spans (see the header). Markdown notes only. */
export const textColorPreview = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = buildColorDecorations(view);
    }
    update(u: ViewUpdate) {
      if (u.docChanged || u.viewportChanged || u.selectionSet || focusMoved(u)) {
        this.decorations = buildColorDecorations(u.view);
      }
    }
  },
  { decorations: (v) => v.decorations },
);
