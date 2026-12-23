// A small dialog that says one thing.

import { el } from "./dom.ts";
import { fadeOut } from "./motion.ts";
import { t } from "./strings.ts";

export function showMessage(title: string, text: string) {
  const dialog = el("dialog", { class: "message", "aria-label": title },
    el("h2", {}, title),
    el("p", {}, text),
    el("footer", {}, el("button", { class: "button primary", onclick: () => fadeOut(dialog) }, t("ok"))),
  );
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
}
