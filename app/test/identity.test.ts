import assert from "node:assert/strict";
import { test } from "node:test";
import { history, undo, redo } from "@codemirror/commands";
import { EditorState, type TransactionSpec } from "@codemirror/state";
import { addLinks, copiedRanges, identity, identityHistory, MARKER } from "../src/identity.ts";

const start = (doc: string, location?: number) => {
  const lineIds = doc.split("\n").map((_, i) => `l${i + 1}`);
  const links = location === undefined ? [] : [{ source: "l1", labelLine: 1, location }];
  return EditorState.create({
    doc,
    extensions: [history(), identity.init(() => ({ lineIds, links })), identityHistory],
  });
};

/** The IDs after an edit; `+` is a new one. */
const ids = (state: EditorState) =>
  state.field(identity).lineIds.map((id) => (id.startsWith("l") ? id : "+")).join(" ");

const edited = (doc: string, spec: TransactionSpec) => ids(start(doc).update(spec).state);

test("typing keeps every line", () => {
  assert.equal(edited("a\nb\nc", { changes: { from: 2, to: 3, insert: "xyz" } }), "l1 l2 l3");
});

test("Enter at the end adds a line below, at the start pushes the line down", () => {
  assert.equal(edited("a\nb", { changes: { from: 1, insert: "\n" } }), "l1 + l2");
  assert.equal(edited("a\nb", { changes: { from: 2, insert: "\n" } }), "l1 + l2");
  assert.equal(edited("a\nbc", { changes: { from: 3, insert: "\n" } }), "l1 l2 +");
});

test("whole lines pasted above push the line down", () => {
  assert.equal(edited("a\n", { changes: { from: 2, insert: "x\ny\n" } }), "l1 + + l2");
});

test("deleting lines removes only their IDs", () => {
  assert.equal(edited("a\nb\nc", { changes: { from: 2, to: 4 } }), "l1 l3");
  assert.equal(edited("a\nb\nc", { changes: { from: 1, to: 3 } }), "l1 l3");
  assert.equal(edited("a\nb\nc", { changes: { from: 1, to: 2 } }), "l1 l3");
});

test("replacing everything keeps unchanged lines", () => {
  assert.equal(edited("a\nb\nc", { changes: { from: 0, to: 5, insert: "a\nx\ny\nc" } }), "l1 + + l3");
});

test("several edits at once", () => {
  const changes = [{ from: 1, insert: "\n" }, { from: 2, to: 4 }, { from: 5, insert: "\nz" }];
  assert.equal(edited("a\nb\nc", { changes }), "l1 + l3 +");
});

test("a link moves with its marker and goes with it", () => {
  const doc = `5\n2 + ${MARKER}`;
  const links = (spec: TransactionSpec) => start(doc, 6).update(spec).state.field(identity).links;
  assert.equal(links({ changes: { from: 0, insert: "12" } })[0]?.location, 8);
  assert.equal(links({ changes: { from: 6, insert: "3" } })[0]?.location, 7);
  assert.deepEqual(links({ changes: { from: 5, to: 7 } }), []);
});

test("a dragged link keeps its source", () => {
  const state = start(`5\n2 + ${MARKER}\n`, 6);
  const moved = state.update({ changes: [{ from: 6, to: 7 }, { from: 8, insert: MARKER }] }).state;
  assert.equal(moved.doc.toString(), `5\n2 + \n${MARKER}`);
  assert.deepEqual(moved.field(identity).links, [{ source: "l1", labelLine: 1, location: 7 }]);
});

test("undo and redo bring links and IDs back", () => {
  let state = start("5\n", undefined);
  const run = (command: typeof undo) =>
    command({ state, dispatch: (tr) => (state = tr.state) });
  const link = { source: "l1", labelLine: 1, location: 2 };
  state = state.update({ changes: { from: 2, insert: MARKER }, effects: addLinks.of([link]) }).state;
  state = state.update({ changes: { from: 3, insert: "\n7" } }).state;
  state = state.update({ changes: { from: 0, to: 5 } }).state;
  const emptied = state.field(identity);
  assert.deepEqual(emptied.links, []);
  while (undo({ state, dispatch: (tr) => (state = tr.state) }));
  assert.equal(state.doc.toString(), "5\n");
  assert.equal(ids(state), "l1 l2");
  run(redo);
  while (run(redo));
  assert.deepEqual(state.field(identity), emptied);
});

test("without a selection the whole line is copied, with its links", () => {
  const doc = `5\n${MARKER} * 2\n7`;
  const at = (anchor: number, head = anchor) => EditorState.create({ doc, selection: { anchor, head } });
  assert.deepEqual(copiedRanges(at(5)), [{ from: 2, to: 7 }]);
  assert.deepEqual(copiedRanges(at(3, 5)), [{ from: 3, to: 5 }]);
});
