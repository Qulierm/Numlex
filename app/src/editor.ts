// The text and, beside every line, its answer.

import {
  deleteLine,
  history,
  historyKeymap,
  standardKeymap,
} from "@codemirror/commands";
import { type ChangeSet, EditorState, type Extension, Prec, RangeSet, RangeSetBuilder, StateEffect, StateField } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  drawSelection,
  EditorView,
  gutter,
  gutterLineClass,
  GutterMarker,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
  WidgetType,
} from "@codemirror/view";
import type { Row, Sheet, View } from "./backend.ts";
import { conversionPlan, totalPlan } from "./commands.ts";
import { addLinks, copiedRanges, identity, identityHistory, lineId, MARKER, sound } from "./identity.ts";
import { t } from "./strings.ts";

interface Shown {
  /** Rows by line ID, so they stay with their lines until the next answer. */
  rows: ReadonlyMap<string, Row>;
  decorations: DecorationSet;
  gutterHighlights: RangeSet<GutterMarker>;
  variableLinks: View["variableLinks"];
}

class HighlightGutterMarker extends GutterMarker {
  readonly color: string;
  constructor(color: string) {
    super();
    this.color = color;
    this.elementClass = `highlight-${color}`;
  }
  override eq(other: HighlightGutterMarker) {
    return this.color === other.color;
  }
}

function buildGutterHighlights(state: EditorState, view: View): RangeSet<GutterMarker> {
  const builder = new RangeSetBuilder<GutterMarker>();
  const markers = new Map<string, HighlightGutterMarker>();
  for (let n = 1; n <= state.doc.lines; n += 1) {
    const color = view.rows[n - 1]?.highlight;
    if (!color) continue;
    let marker = markers.get(color);
    if (!marker) {
      marker = new HighlightGutterMarker(color);
      markers.set(color, marker);
    }
    const line = state.doc.line(n);
    builder.add(line.from, line.from, marker);
  }
  return builder.finish();
}

const FORMAT = "input.type.format";
const setView = StateEffect.define<View>();
/** Rows with a new answer that was not drawn yet. */
const changed = new WeakSet<Row>();

class LinkWidget extends WidgetType {
  readonly text: string;
  readonly isBroken: boolean;
  /** The current line of the answer this link points at, when it exists. */
  readonly sourceLine: number | undefined;
  /** Not drawn yet since it was put in. */
  isNew: boolean;
  constructor(text: string, isBroken: boolean, isNew: boolean, sourceLine?: number) {
    super();
    this.text = text;
    this.isBroken = isBroken;
    this.isNew = isNew;
    this.sourceLine = sourceLine;
  }
  override eq(other: LinkWidget) {
    return other.text === this.text && other.isBroken === this.isBroken && other.sourceLine === this.sourceLine;
  }
  override toDOM() {
    const pill = document.createElement("span");
    pill.className = this.isBroken ? "link broken" : "link";
    pill.textContent = this.text;
    if (this.sourceLine !== undefined) {
      const answer = () =>
        pill.closest(".cm-editor")?.querySelector<HTMLElement>(`.answers .answer[data-line="${this.sourceLine}"]`);
      const show = () => answer()?.classList.add("source-hover");
      const hide = () => answer()?.classList.remove("source-hover");
      pill.addEventListener("mouseenter", show);
      pill.addEventListener("mouseleave", hide);
      pill.addEventListener("focus", show);
      pill.addEventListener("blur", hide);
    }
    if (this.isNew) pill.classList.add("new");
    this.isNew = false;
    return pill;
  }
  override ignoreEvent() {
    return false;
  }
}

const brokenText = (line: number) => t("lineNumber").replace("{n}", String(line));

function decorate(state: EditorState, view: View, before: DecorationSet): DecorationSet {
  const builder = new RangeSetBuilder<Decoration>();
  const links = new Map(view.links.map((link) => [link.location, link]));
  for (let n = 1; n <= state.doc.lines; n++) {
    const line = state.doc.line(n);
    const ranges = (view.rows[n - 1]?.spans ?? []).map(([role, start, end]) => ({
      from: line.from + start,
      to: line.from + end,
      decoration: Decoration.mark({ class: role }),
    }));
    const ids = state.field(identity);
    for (let at = line.text.indexOf(MARKER); at >= 0; at = line.text.indexOf(MARKER, at + 1)) {
      const location = line.from + at;
      const link = links.get(location);
      const text = link?.text ?? brokenText(link?.line ?? 0);
      let isNew = before !== Decoration.none;
      before.between(location, location + 1, (_from, _to, { spec }) => {
        if (spec.widget) isNew = false;
      });
      const source = ids.links.find((candidate) => candidate.location === location)?.source;
      const sourceIndex = source === undefined ? -1 : ids.lineIds.indexOf(source);
      const widget = new LinkWidget(link ? text : "?", !link?.text, isNew, sourceIndex >= 0 ? sourceIndex + 1 : undefined);
      ranges.push({
        from: line.from + at,
        to: line.from + at + 1,
        decoration: Decoration.replace({ widget }),
      });
    }
    const highlight = view.rows[n - 1]?.highlight;
    if (highlight) builder.add(line.from, line.from, Decoration.line({ class: `highlight-${highlight}` }));
    ranges.sort((a, b) => a.from - b.from || a.decoration.startSide - b.decoration.startSide);
    if (/^\s*\/\//.test(line.text)) builder.add(line.from, line.to, Decoration.mark({ class: "comment" }));
    for (const { from, to, decoration } of ranges) builder.add(from, to, decoration);
  }
  return builder.finish();
}

const shown = StateField.define<Shown>({
  create: () => ({ rows: new Map(), decorations: Decoration.none, gutterHighlights: RangeSet.empty, variableLinks: [] }),
  update(value, tr) {
    for (const effect of tr.effects) {
      if (!effect.is(setView)) continue;
      const ids = tr.state.field(identity).lineIds;
      const rows = new Map(effect.value.rows.map((row, i) => [ids[i] ?? "", row]));
      for (const [id, row] of rows) if (value.rows.get(id)?.text !== row.text) changed.add(row);
      return {
        rows,
        decorations: decorate(tr.state, effect.value, value.decorations),
        gutterHighlights: buildGutterHighlights(tr.state, effect.value),
        variableLinks: effect.value.variableLinks ?? [],
      };
    }
    if (!tr.docChanged) return value;
    return {
      ...value,
      decorations: value.decorations.map(tr.changes),
      gutterHighlights: value.gutterHighlights.map(tr.changes),
      variableLinks: [],
    };
  },
  provide: (field) => [
    EditorView.decorations.from(field, (value) => value.decorations),
    gutterLineClass.from(field, (value) => value.gutterHighlights),
  ],
});

export function rowAt(state: EditorState, line: number): Row | undefined {
  return state.field(shown).rows.get(lineId(state, line));
}

const setDefinition = StateEffect.define<{ from: number; to: number } | null>();
const definitionMark = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    for (const effect of tr.effects) {
      if (!effect.is(setDefinition)) continue;
      const range = effect.value;
      return range
        ? Decoration.set([Decoration.mark({ class: "definition-hover" }).range(range.from, range.to)])
        : Decoration.none;
    }
    return tr.docChanged ? Decoration.none : value.map(tr.changes);
  },
  provide: (field) => EditorView.decorations.from(field),
});

class AnswerMarker extends GutterMarker {
  readonly row: Row;
  readonly line: number;
  constructor(row: Row, line: number) {
    super();
    this.row = row;
    this.line = line;
    this.elementClass = row.isDivider ? "divider-row" : row.isTotal ? "total-row" : "";
  }
  override eq(other: AnswerMarker) {
    return JSON.stringify([this.row.text, this.row.short, this.row.note, this.elementClass, this.row.highlight, this.line])
      === JSON.stringify([other.row.text, other.row.short, other.row.note, other.elementClass, other.row.highlight, other.line]);
  }
  override toDOM() {
    const answer = document.createElement("div");
    const text = answerText(this.row);
    answer.className = this.row.note ? "answer note" : "answer";
    answer.dataset.line = String(this.line);
    answer.textContent = text;
    if (changed.delete(this.row)) answer.classList.add("new");
    if (text) answer.title = this.row.copy ?? text;
    if (this.row.short) Object.assign(answer.dataset, { full: text, short: this.row.short });
    return answer;
  }
}

export function answerText(row: Row | undefined): string {
  if (!row) return "";
  if (row.note?.kind === "ratesUnavailable") return t("ratesUnavailable");
  if (row.note?.kind === "weatherUnavailable") return t("weatherUnavailable");
  if (row.note?.kind === "locationUnavailable") return t("locationUnavailable");
  if (row.note?.kind === "broken") return brokenText(row.note.line);
  return row.text ?? "";
}

/** Links to the answer of `line`, at the caret or else on a new line below it. */
export function insertLink(view: EditorView, line: number) {
  const { state } = view;
  if (!rowAt(state, line)?.isLinkable) return;
  const source = state.doc.line(line);
  const { main } = state.selection;
  const caretLine = state.doc.lineAt(main.from);
  let from = main.from;
  let to = main.to;
  let insert = MARKER;
  // An answer is only known to the lines below it.
  if (caretLine.number <= line || to > caretLine.to) {
    from = to = source.to;
    insert = `\n${MARKER}`;
  } else if (main.empty && continuesCalculation(state, caretLine.text, from - caretLine.from)) {
    insert = `${/\s$/.test(caretLine.text.slice(0, from - caretLine.from)) ? "" : " "}+ ${MARKER}`;
  }
  const location = from + insert.length - 1;
  const link = { source: lineId(state, line), labelLine: line, location };
  view.dispatch({
    changes: { from, to, insert },
    effects: addLinks.of([link]),
    selection: { anchor: location + 1 },
    userEvent: "input.link",
    scrollIntoView: true,
  });
  view.focus();
}

/** A link after a finished calculation is added to it. */
function continuesCalculation(state: EditorState, text: string, caret: number): boolean {
  const row = rowAt(state, state.doc.lineAt(state.selection.main.from).number);
  const before = text.slice(0, caret).trimEnd();
  return Boolean(row?.isAmount)
    && !text.slice(caret).trim()
    && !/#|\/\//.test(text)
    && /[^+\-*/×÷−^=<>!&|,;(`]$/.test(before);
}

/** An operator on an empty line continues from the answer above. */
const continueFromAnswer = (isOn: () => boolean) => EditorView.inputHandler.of((view, from, to, text) => {
  if (!isOn()) return false;
  const { state } = view;
  const line = state.doc.lineAt(from);
  if (!/^[+\-*/×÷−]$/.test(text) || from !== to || line.text.trim() || view.composing) return false;
  for (let n = line.number - 1; n > 0; n--) {
    if (!rowAt(state, n)?.isAmount) continue;
    const insert = `${MARKER} ${text} `;
    view.dispatch({
      changes: { from, insert },
      effects: addLinks.of([{ source: lineId(state, n), labelLine: n, location: from }]),
      selection: { anchor: from + insert.length },
      userEvent: "input.type",
      scrollIntoView: true,
    });
    return true;
  }
  return false;
});

/** Links only mean something in their own sheet: elsewhere they are numbers. */
const clipboard = [
  EditorView.clipboardInputFilter.of((text) => text.replaceAll(MARKER, "")),
  EditorView.clipboardOutputFilter.of((text, state) => {
    if (!text.includes(MARKER)) return text;
    const texts: string[] = [];
    for (const { from, to } of copiedRanges(state)) {
      state.field(shown).decorations.between(from, to, (start, end, { spec }) => {
        // `between` also gives what only touches the range.
        if (spec.widget instanceof LinkWidget && start >= from && end <= to) texts.push(spec.widget.text);
      });
    }
    return text.replaceAll(MARKER, () => texts.shift() ?? "");
  }),
];

export interface Callbacks {
  edited(): void;
  moved(): void;
  /** Whether an operator on an empty line takes the answer above. */
  continuesAnswers(): boolean;
  /** Converts pasted text; nothing when it goes in as it is. */
  converted(text: string): Promise<string> | undefined;
  answerMenu(line: number, event: MouseEvent): void;
}

/** Whether the state still is the sheet's text. */
function holds(state: EditorState, { content, lineIds, links }: Sheet) {
  const own = state.field(identity);
  return state.doc.toString() === content
    && JSON.stringify([own.lineIds, own.links]) === JSON.stringify([lineIds, links]);
}

export class Editor {
  readonly view: EditorView;
  readonly #callbacks: Callbacks;
  /** Every sheet keeps its undo history and caret while the app runs. */
  readonly #states = new Map<string, EditorState>();
  #sheet = "";
  /** IDs of the lines typed since they were last formatted. */
  #typed = new Set<string>();
  #fitting = 0;
  #hoveredDefinition = "";
  #extensions: Extension;

  constructor(parent: HTMLElement, callbacks: Callbacks) {
    this.#callbacks = callbacks;
    this.#extensions = this.#build();
    this.view = new EditorView({ parent });
  }

  #build(): Extension {
    const answers = gutter({
      class: "answers",
      side: "after",
      renderEmptyElements: true,
      lineMarker: (view, block) => {
        const line = view.state.doc.lineAt(block.from).number;
        const row = rowAt(view.state, line);
        return row ? new AnswerMarker(row, line) : null;
      },
      lineMarkerChange: (update) =>
        update.docChanged || update.startState.field(shown).rows !== update.state.field(shown).rows,
      domEventHandlers: {
        mousedown: (_view, _block, event) => {
          event.preventDefault();
          return true;
        },
        dblclick: (view, block) => {
          const line = view.state.doc.lineAt(block.from).number;
          if (rowAt(view.state, line)?.isLinkable) insertLink(view, line);
          else this.addSubtotal(false, line);
          return true;
        },
        contextmenu: (view, block, event) => {
          event.preventDefault();
          this.#callbacks.answerMenu(
            view.state.doc.lineAt(block.from).number,
            event as MouseEvent,
          );
          return true;
        },
      },
    });
    return [
      identityHistory,
      // Undo takes back what was typed together with its formatting.
      history({ joinToEvent: (tr, isAdjacent) => isAdjacent || tr.isUserEvent(FORMAT) }),
      shown,
      definitionMark,
      lineNumbers(),
      highlightActiveLineGutter(),
      answers,
      drawSelection(),
      EditorView.lineWrapping,
      EditorView.contentAttributes.of({ spellcheck: "false", autocorrect: "off", autocapitalize: "off" }),
      Prec.high(continueFromAnswer(() => this.#callbacks.continuesAnswers())),
      EditorView.domEventHandlers({
        paste: (event, view) => this.#paste(event, view),
        mousemove: (event, view) => {
          const pos = view.posAtCoords({ x: (event as MouseEvent).clientX, y: (event as MouseEvent).clientY });
          const link = pos === null
            ? undefined
            : view.state.field(shown).variableLinks.find(({ usage }) => pos >= usage[0] && pos <= usage[1]);
          this.#showDefinition(link?.definition ?? null, view);
          return false;
        },
        mouseleave: (_event, view) => {
          this.#showDefinition(null, view);
          return false;
        },
      }),
      clipboard,
      keymap.of([...standardKeymap, ...historyKeymap]),
      EditorView.updateListener.of((update) => {
        for (const tr of update.transactions) {
          const isTyped = tr.docChanged && tr.isUserEvent("input") && !tr.isUserEvent(FORMAT);
          if (isTyped && !tr.isUserEvent("input.link")) this.#noteTyped(tr.state, tr.changes);
        }
        const isAnswered = update.transactions.some((tr) => tr.effects.some((effect) => effect.is(setView)));
        if (isAnswered || update.viewportChanged || update.geometryChanged) this.#fitAnswers();
        if (update.docChanged) {
          this.#hoveredDefinition = "";
          this.#callbacks.edited();
        } else if (update.selectionSet) this.#callbacks.moved();
      }),
    ];
  }

  show(sheet: Sheet) {
    if (this.#sheet) this.#states.set(this.#sheet, this.view.state);
    this.#sheet = sheet.id;
    this.#typed.clear();
    const state = this.#states.get(sheet.id);
    if (state && holds(state, sheet)) {
      this.view.setState(state);
    } else {
      // Another window changed the text, so its undo history starts over.
      const { scrollTop } = this.view.scrollDOM;
      this.view.setState(this.#create(sheet, state?.selection.main.head));
      if (state) requestAnimationFrame(() => { this.view.scrollDOM.scrollTop = scrollTop; });
    }
    this.#callbacks.edited();
  }

  #create(sheet: Sheet, caret = Infinity): EditorState {
    const start = sound(sheet.content, sheet);
    return EditorState.create({
      doc: sheet.content,
      selection: { anchor: Math.min(caret, sheet.content.length) },
      extensions: [identity.init(() => start), this.#extensions],
    });
  }

  forget(sheet: string) {
    this.#states.delete(sheet);
    if (this.#sheet === sheet) this.#sheet = "";
  }

  /** Texts changed their language; undo histories start over. */
  rebuild(sheet: Sheet) {
    this.#extensions = this.#build();
    this.#states.clear();
    this.#sheet = "";
    this.show(sheet);
  }

  get content() {
    return this.view.state.doc.toString();
  }

  get identity() {
    return this.view.state.field(identity);
  }

  /** Answers that are cut off lose decimals instead. */
  #fitAnswers() {
    cancelAnimationFrame(this.#fitting);
    this.#fitting = requestAnimationFrame(() => {
      const answers = [...this.view.dom.querySelectorAll<HTMLElement>(".answer[data-short]")];
      for (const answer of answers) answer.textContent = answer.dataset.full!;
      const cut = answers.filter((answer) => answer.scrollWidth > answer.clientWidth);
      for (const answer of cut) answer.textContent = answer.dataset.short!;
    });
  }

  /** The font or the width of the answers changed. */
  restyled() {
    this.view.requestMeasure();
    // The caret is only placed again when the selection is set.
    const { selection } = this.view.state;
    requestAnimationFrame(() => {
      if (this.view.state.selection === selection) this.view.dispatch({ selection });
    });
    this.#fitAnswers();
  }

  #noteTyped(state: EditorState, changes: ChangeSet) {
    changes.iterChangedRanges((_fromA, _toA, from, to) => {
      const last = state.doc.lineAt(to).number;
      for (let n = state.doc.lineAt(from).number; n <= last; n++) this.#typed.add(lineId(state, n));
    });
  }

  /** The lines to format, counted from 0. */
  get typedLines(): number[] {
    const { state } = this.view;
    if (this.#typed.size === 0 || this.view.composing) return [];
    const { head } = state.selection.main;
    const line = state.doc.lineAt(head);
    // A space at the caret is the start of the next word.
    const waiting = /\s$/.test(line.text.slice(0, head - line.from)) ? line.number - 1 : -1;
    return this.identity.lineIds.flatMap((id, i) => (this.#typed.has(id) && i !== waiting ? [i] : []));
  }

  /** Shows the answers to the current text, `typed` being the lines formatted with it. */
  answer(view: View, typed: number[]) {
    this.view.dispatch({ effects: setView.of(view) });
    if (this.view.composing) return;
    for (const line of typed) this.#typed.delete(this.identity.lineIds[line] ?? "");
    if (view.edits.length > 0) this.view.dispatch({ changes: view.edits, userEvent: FORMAT });
  }

  #paste(event: ClipboardEvent, view: EditorView): boolean {
    const text = event.clipboardData?.getData("text/plain").replaceAll(MARKER, "");
    const converted = text && this.#callbacks.converted(text);
    if (!converted) return false;
    event.preventDefault();
    void converted.catch(() => text).then((result) => {
      view.dispatch(view.state.replaceSelection(result), { userEvent: "input.paste", scrollIntoView: true });
    });
    return true;
  }

  #showDefinition(range: [number, number] | null, view: EditorView) {
    const key = range ? `${range[0]}:${range[1]}` : "";
    if (key === this.#hoveredDefinition) return;
    this.#hoveredDefinition = key;
    view.dispatch({ effects: setDefinition.of(range ? { from: range[0], to: range[1] } : null) });
  }

  /** The stable identity of a line, counted from 1. */
  lineId(line: number): string | undefined {
    return this.identity.lineIds[line - 1];
  }

  deleteLine(line: number) {
    this.view.dispatch({ selection: { anchor: this.view.state.doc.line(line).from } });
    deleteLine(this.view);
    this.view.focus();
  }

  /** Turns an empty line or empty assignment into a subtotal command. */
  addSubtotal(grand = false, target?: number): boolean {
    const { state } = this.view;
    const lineNumber = target ?? state.doc.lineAt(state.selection.main.head).number;
    if (grand) {
      let subtotals = 0;
      for (let n = 1; n < lineNumber; n++) {
        const row = rowAt(state, n);
        if (row?.isSubtotal && row.text !== undefined) subtotals++;
      }
      if (subtotals < 2) return false;
    }
    const line = state.doc.line(lineNumber);
    const plan = totalPlan(line.text, grand ? "grand total" : "subtotal");
    if (!plan) return false;
    this.view.dispatch({
      changes: { from: line.from + plan.from, to: line.from + plan.to, insert: plan.insert },
      selection: { anchor: line.from + plan.caret },
      userEvent: "input.command",
      scrollIntoView: true,
    });
    this.view.focus();
    return true;
  }

  /** Replaces a subtotal or grand-total command with its literal value. */
  convertTotal(lineNumber: number): boolean {
    const { state } = this.view;
    const row = rowAt(state, lineNumber);
    if (!row || !(row.isSubtotal || row.isGrandTotal) || !row.literal) return false;
    const line = state.doc.line(lineNumber);
    const plan = conversionPlan(line.text, row.literal);
    if (!plan) return false;
    this.view.dispatch({
      changes: { from: line.from + plan.from, to: line.from + plan.to, insert: plan.insert },
      selection: { anchor: line.from + plan.caret },
      userEvent: "input.command",
      scrollIntoView: true,
    });
    this.view.focus();
    return true;
  }
}
