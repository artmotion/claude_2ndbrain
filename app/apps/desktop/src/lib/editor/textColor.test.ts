// @vitest-environment jsdom
//
// Coloured text: the command behind the right-click "Text color" submenu and
// the live-preview half that draws it, through a real EditorView.

import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { beforeAll, describe, expect, it } from "vitest";
import { editorMenuItems } from "./contextMenu";
import { createEditorState } from "./index";
import { setFocused } from "./reveal";
import { colorAt, findColorSpans, safeColor, setTextColor } from "./textColor";

beforeAll(() => {
  Range.prototype.getBoundingClientRect = () => new DOMRect();
  Range.prototype.getClientRects = () =>
    ({ length: 0, item: () => null, [Symbol.iterator]: function* () {} }) as unknown as DOMRectList;
});

const BLUE = "#2f80ed";
const RED = "#eb5757";
const span = (hex: string, t: string) => `<span style="color: ${hex}">${t}</span>`;

function mount(doc: string, from: number, to = from): EditorView {
  const parent = document.createElement("div");
  document.body.appendChild(parent);
  const view = new EditorView({
    state: createEditorState({ doc, getTitles: () => [], onNavigate: () => {} } as never),
    parent,
  });
  view.dispatch({ selection: EditorSelection.range(from, to) });
  return view;
}

const text = (v: EditorView) => v.state.doc.toString();
const selected = (v: EditorView) => v.state.sliceDoc(v.state.selection.main.from, v.state.selection.main.to);

describe("setTextColor", () => {
  it("wraps the selection and keeps the words selected", () => {
    const v = mount("say hello world", 4, 9);
    setTextColor(BLUE)(v);
    expect(text(v)).toBe(`say ${span(BLUE, "hello")} world`);
    expect(selected(v)).toBe("hello");
  });

  it("colours the word at a bare caret", () => {
    const v = mount("say hello world", 6);
    setTextColor(RED)(v);
    expect(text(v)).toBe(`say ${span(RED, "hello")} world`);
  });

  it("re-colours a span instead of nesting a second one", () => {
    const doc = `say ${span(BLUE, "hello")} world`;
    const inner = doc.indexOf("hello");
    const v = mount(doc, inner + 2);
    setTextColor(RED)(v);
    expect(text(v)).toBe(`say ${span(RED, "hello")} world`);
  });

  it("merges the spans a selection overlaps into one", () => {
    const doc = `${span(BLUE, "a")} b ${span(RED, "c")}`;
    const v = mount(doc, 0, doc.length);
    setTextColor(RED)(v);
    expect(text(v)).toBe(span(RED, "a b c"));
  });

  it("removes the colour and leaves the words", () => {
    const doc = `say ${span(BLUE, "hello")} world`;
    const v = mount(doc, doc.indexOf("hello") + 1);
    setTextColor(null)(v);
    expect(text(v)).toBe("say hello world");
  });

  it("colours each line of a multi-line selection on its own", () => {
    const v = mount("one\ntwo", 0, 7);
    setTextColor(BLUE)(v);
    expect(text(v)).toBe(`${span(BLUE, "one")}\n${span(BLUE, "two")}`);
    expect(selected(v)).toBe(`one</span>\n<span style="color: ${BLUE}">two`);
  });

  it("never writes an unsafe colour", () => {
    const v = mount("hello", 0, 5);
    expect(setTextColor('red" onclick="x')(v)).toBe(false);
    expect(text(v)).toBe("hello");
    expect(safeColor("#abc")).toBe("#abc");
    expect(safeColor("expression(x)")).toBeNull();
  });
});

describe("text colour preview + menu", () => {
  it("draws the inner text in its colour and folds the tags when not being edited", () => {
    const v = mount(`x ${span(BLUE, "blue")} y`, 0);
    v.dispatch({ effects: setFocused.of(false) });
    const el = v.contentDOM.querySelector<HTMLElement>(".cm-text-color");
    expect(el?.textContent).toBe("blue");
    expect(el?.dataset.textColor).toBe(BLUE);
    expect(el?.style.color).toBe("rgb(47, 128, 237)");
    expect(v.contentDOM.textContent).toBe("x blue y");
  });

  it("finds only the strict shape", () => {
    expect(findColorSpans(`<span style="color:red;">r</span>`)).toHaveLength(1);
    expect(findColorSpans(`<span style="color: red" onclick="x">r</span>`)).toHaveLength(0);
    expect(findColorSpans(`<span style="color: #fff">a <b>b</b></span>`)).toHaveLength(0);
  });

  it("offers the palette with the current colour ticked", () => {
    const doc = `say ${span(BLUE, "hello")}`;
    const v = mount(doc, doc.indexOf("hello") + 1);
    expect(colorAt(v.state)).toBe(BLUE);
    const color = editorMenuItems(v, { plain: false }).find((i) => i.key === "color");
    const keys = color?.children?.map((c) => c.key);
    expect(keys).toEqual([
      "color-white", "color-blue", "color-green", "color-yellow", "color-orange", "color-brown", "color-red", "color-none",
    ]);
    expect(color?.children?.find((c) => c.key === "color-blue")?.checked).toBe(true);
    expect(editorMenuItems(v, { plain: true }).some((i) => i.key === "color")).toBe(false);
  });
});
