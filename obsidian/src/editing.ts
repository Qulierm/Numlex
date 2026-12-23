// Answers beside the lines of a block while it is being typed.

import type { Extension, Range, Text } from "@codemirror/state";
import { Decoration, ViewPlugin, WidgetType } from "@codemirror/view";
import type { DecorationSet, EditorView, ViewUpdate } from "@codemirror/view";
import { type Block, findBlocks } from "./blocks.ts";
import { answerElement, answerText, rowClass } from "./draw.ts";
import type { Row } from "./engine.ts";

export interface Host {
  /** The answers of a block, or nothing while the engine cannot give them. */
  rows(view: EditorView, order: number, content: string): Row[] | undefined;
  copied(): void;
  /** Goes up when the same text can have other answers. */
  revision(): number;
}

class Answer extends WidgetType {
  readonly row: Row;
  readonly copied: () => void;
  constructor(row: Row, copied: () => void) {
    super();
    this.row = row;
    this.copied = copied;
  }
  override eq(other: Answer) {
    return answerText(this.row) === answerText(other.row) && this.row.copy === other.row.copy;
  }
  override toDOM() {
    return answerElement(this.row, this.copied);
  }
}

export function answersWhileTyping(host: Host): Extension {
  return ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      blocks: Block[];
      revision = host.revision();
      constructor(view: EditorView) {
        this.blocks = findBlocks(view.state.doc.iterLines());
        this.decorations = decorate(view, this.blocks, host);
      }
      update(update: ViewUpdate) {
        const revision = host.revision();
        if (!update.docChanged && !update.viewportChanged && revision === this.revision) return;
        this.revision = revision;
        if (update.docChanged) this.blocks = findBlocks(update.state.doc.iterLines());
        this.decorations = decorate(update.view, this.blocks, host);
      }
    },
    { decorations: (plugin) => plugin.decorations },
  );
}

function decorate(view: EditorView, blocks: Block[], host: Host): DecorationSet {
  const { doc } = view.state;
  const ranges: Range<Decoration>[] = [];
  blocks.forEach((block, order) => {
    if (block.from >= block.to) return;
    const [start, end] = [doc.line(block.from + 1).from, doc.line(block.to).to];
    if (end < view.viewport.from || start > view.viewport.to) return;
    const rows = host.rows(view, order, contentOf(doc, block));
    rows?.forEach((row, index) => {
      const line = doc.line(block.from + 1 + index);
      if (line.to < view.viewport.from || line.from > view.viewport.to) return;
      ranges.push(Decoration.line({ class: `numlex-line ${rowClass(row)}`.trim() }).range(line.from));
      for (const [role, from, to] of row.spans) {
        if (to > from) ranges.push(Decoration.mark({ class: `numlex-${role}` }).range(line.from + from, line.from + to));
      }
      if (answerText(row)) {
        ranges.push(Decoration.widget({ widget: new Answer(row, host.copied), side: 1 }).range(line.to));
      }
    });
  });
  return Decoration.set(ranges, true);
}

/** With `\n` between the lines, whatever the file uses. */
const contentOf = (doc: Text, block: Block) => doc.sliceString(doc.line(block.from + 1).from, doc.line(block.to).to, "\n");
