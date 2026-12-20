// Print and save as PDF: options, then the native print dialog.
import * as backend from "./backend.ts";
import type { Row, Sheet, View } from "./backend.ts";
import { el } from "./dom.ts";
import type { Settings } from "./settings.ts";
import { t } from "./strings.ts";

function roleClass(role: string): string {
  return role;
}

function lineSpans(text: string, spans: Row["spans"], syntax: boolean, hideHash: boolean): (Node | string)[] {
  if (!syntax) return [text];
  if (hideHash && /^#/.test(text)) {
    return [el("span", { class: "heading" }, text.replace(/^#+\s?/, ""))];
  }
  const ordered = [...spans].sort((a, b) => a[1] - b[1]);
  const parts: (Node | string)[] = [];
  let at = 0;
  for (const [role, start, end] of ordered) {
    if (start < at || end < start || end > text.length) continue;
    if (start > at) parts.push(text.slice(at, start));
    parts.push(el("span", { class: roleClass(role) }, text.slice(start, end)));
    at = end;
  }
  if (at < text.length) parts.push(text.slice(at));
  return parts;
}

function rowText(row: Row | undefined): string {
  if (!row) return "";
  if (row.note?.kind === "ratesUnavailable") return t("ratesUnavailable");
  return row.text ?? row.copy ?? "";
}

/** Shows the print options; the caller closes the sheet afterward. */
export async function openPrintDialog(sheet: Sheet, view: View, settings: Settings) {
  const lines = sheet.content.split("\n");
  let families: string[] = [];
  try {
    families = (await backend.fonts()).map((family) => family.name);
  } catch {
    families = [];
  }
  const family = el("select", { class: "field", "aria-label": t("exportFontFamily") });
  family.append(el("option", { value: "" }, t("fontSystem")));
  for (const name of families) family.append(el("option", { value: name }, name));
  const size = el("input", {
    class: "field short", type: "number", min: "8", max: "48", value: String(settings.fontSize),
    "aria-label": t("exportSize"),
  });
  const syntax = el("input", { type: "checkbox", checked: true });
  const numbers = el("input", { type: "checkbox", checked: settings.lineNumbers });
  const total = el("input", { type: "checkbox", checked: settings.showTotal });
  const hideComments = el("input", { type: "checkbox" });
  const hideHash = el("input", { type: "checkbox" });
  const all = el("input", { type: "radio", name: "export-lines", value: "all", checked: true });
  const range = el("input", { type: "radio", name: "export-lines", value: "range" });
  const from = el("input", { class: "field short", type: "number", min: "1", max: String(lines.length), value: "1", "aria-label": t("exportFrom") });
  const to = el("input", { class: "field short", type: "number", min: "1", max: String(lines.length), value: String(lines.length), "aria-label": t("exportTo") });
  const status = el("p", { class: "export-status", role: "alert" });
  const checkbox = (label: string, box: HTMLInputElement) =>
    el("label", { class: "export-check" }, box, el("span", {}, label));
  const field = (label: string, control: HTMLElement) =>
    el("label", { class: "export-field" }, el("span", {}, label), control);
  const dialog = el("dialog", { class: "export-dialog", "aria-label": t("exportTitlePrint") },
    el("h2", {}, t("exportTitlePrint")),
    el("section", { class: "export-section" },
      el("h3", {}, t("exportFont")),
      el("div", { class: "export-line" },
        field(t("exportFontFamily"), family),
        field(t("exportSize"), size),
      ),
    ),
    el("section", { class: "export-section" },
      el("h3", {}, t("exportLines")),
      el("div", { class: "export-line" },
        el("label", { class: "export-check" }, all, el("span", {}, t("exportLinesAll"))),
        el("label", { class: "export-check" }, range, el("span", {}, t("exportLinesRange"))),
        field(t("exportFrom"), from),
        field(t("exportTo"), to),
      ),
    ),
    el("section", { class: "export-section" },
      el("h3", {}, t("exportTitlePrint")),
      checkbox(t("exportSyntax"), syntax),
      checkbox(t("exportLineNumbers"), numbers),
      checkbox(t("exportTotal"), total),
      checkbox(t("exportHideComments"), hideComments),
      checkbox(t("exportHideHash"), hideHash),
    ),
    status,
    el("footer", {},
      el("button", { class: "button", onclick: () => dialog.close() }, t("exportCancel")),
      el("button", { class: "button primary", onclick: () => printNow() }, t("exportConfirmPrint")),
    ),
  );
  const syncRange = () => {
    from.disabled = !range.checked;
    to.disabled = !range.checked;
  };
  all.addEventListener("change", syncRange);
  range.addEventListener("change", syncRange);
  syncRange();

  const makePage = (indices: number[]) => {
    const page = el("div", { class: "print-sheet" });
    if (family.value) page.style.fontFamily = `"${family.value.replaceAll('"', '\\"')}"`;
    const points = Number(size.value);
    page.style.fontSize = `${Number.isFinite(points) ? Math.max(8, Math.min(48, points)) : settings.fontSize}px`;
    page.append(el("h1", { class: "print-title" }, sheet.title));
    const body = el("div", { class: "print-lines" });
    for (const index of indices) {
      const line = lines[index];
      const row = view.rows[index];
      const raw = line ?? "";
      if (hideComments.checked && raw.trimStart().startsWith("//")) continue;
      const lineNode = el("pre", { class: "print-input" },
        ...lineSpans(raw, row?.spans ?? [], syntax.checked, hideHash.checked));
      const answerNode = el("pre", { class: "print-answer" }, rowText(row));
      const rowNode = el("div", { class: "print-row" },
        numbers.checked && el("span", { class: "print-number" }, String(index + 1)),
        lineNode,
        answerNode,
      );
      if (!numbers.checked) rowNode.classList.add("no-number");
      body.append(rowNode);
    }
    page.append(body);
    if (total.checked && (view.total || view.shortTotal)) {
      page.append(el("div", { class: "print-total" },
        el("span", {}, t("total")),
        el("strong", {}, view.total ?? view.shortTotal ?? "")));
    }
    return page;
  };

  const printNow = async () => {
    let indices: number[];
    if (range.checked) {
      const first = Number(from.value);
      const last = Number(to.value);
      if (!Number.isInteger(first) || !Number.isInteger(last) || first < 1 || last > lines.length || first > last) {
        status.textContent = t("exportInvalidRange").replace("%d", String(lines.length));
        return;
      }
      indices = Array.from({ length: last - first + 1 }, (_, i) => first - 1 + i);
    } else {
      indices = lines.map((_, index) => index);
    }
    document.querySelector(".print-sheet")?.remove();
    const page = makePage(indices);
    if (page.querySelectorAll(".print-row").length === 0) {
      status.textContent = t("exportEmptyRange");
      return;
    }
    document.body.append(page);
    dialog.close();
    try {
      await backend.printPage();
    } catch {
      page.remove();
    }
  };

  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
}
