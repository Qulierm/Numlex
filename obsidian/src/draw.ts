// How a line and its answer look, in a rendered block and in the editor.

import type { Row } from "./engine.ts";

const notes: Record<string, string> = {
  ratesUnavailable: "Rates unavailable",
  weatherUnavailable: "Weather unavailable",
  locationUnavailable: "Location unavailable",
};

export function answerText(row: Row): string {
  return row.note ? notes[row.note.kind] ?? "" : row.text ?? "";
}

export function answerElement(row: Row, copied: () => void): HTMLElement {
  const text = answerText(row);
  const answer = document.createElement("span");
  answer.className = row.note ? "numlex-answer numlex-note" : "numlex-answer";
  answer.textContent = text;
  if (row.note || !text) return answer;
  const full = row.copy ?? text;
  answer.title = full;
  answer.setAttribute("role", "button");
  answer.setAttribute("aria-label", `Copy ${full}`);
  answer.addEventListener("mousedown", (event) => event.preventDefault());
  answer.addEventListener("click", (event) => {
    event.stopPropagation();
    navigator.clipboard.writeText(full).then(copied, (error) => console.error("Numlex: not copied", error));
  });
  return answer;
}

/** The rendered block: every line as it was typed, with its answer. */
export function sheetElement(content: string, rows: Row[], copied: () => void): HTMLElement {
  const sheet = document.createElement("div");
  sheet.className = "numlex-sheet";
  content.split("\n").forEach((line, index) => {
    const row = rows[index];
    const element = document.createElement("div");
    element.className = `numlex-row ${rowClass(row)}`.trim();
    const source = document.createElement("span");
    source.className = "numlex-source";
    source.append(...pieces(line, row?.spans ?? []));
    element.append(source);
    if (row) element.append(answerElement(row, copied));
    sheet.append(element);
  });
  return sheet;
}

export const rowClass = (row: Row | undefined) =>
  row?.isDivider ? "numlex-divider" : row?.isTotal ? "numlex-total" : "";

function pieces(line: string, spans: Row["spans"]): Node[] {
  const nodes: Node[] = [];
  let done = 0;
  for (const [role, from, to] of [...spans].sort((a, b) => a[1] - b[1])) {
    if (from < done) continue;
    if (from > done) nodes.push(document.createTextNode(line.slice(done, from)));
    const span = document.createElement("span");
    span.className = `numlex-${role}`;
    span.textContent = line.slice(from, to);
    nodes.push(span);
    done = to;
  }
  if (done < line.length) nodes.push(document.createTextNode(line.slice(done)));
  return nodes;
}
