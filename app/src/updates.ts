// The dialog that offers a new version, downloads it and starts it.

import * as backend from "./backend.ts";
import type { UpdateInfo } from "./backend.ts";
import { el } from "./dom.ts";
import { showMessage } from "./message.ts";
import { fadeOut } from "./motion.ts";
import { t } from "./strings.ts";

let notified = "";

/** Checks the update feed; a silent background check only speaks when an update exists. */
export async function checkForUpdates(silent = false) {
  if (!backend.inApp) {
    if (!silent) showMessage(t("updatesCheckTitle"), t("updatesUnavailable"));
    return;
  }
  try {
    const info = await backend.checkUpdates();
    if (!info.available) {
      if (!silent) showMessage(t("updatesCheckTitle"), t("updatesUpToDate"));
      return;
    }
    if (silent && notified === info.version) return;
    notified = info.version;
    if (!document.querySelector("dialog.update[open]")) offer(info);
  } catch {
    if (!silent) showMessage(t("updatesCheckTitle"), t("updatesCheckFailed"));
  }
}

function offer(info: UpdateInfo) {
  const { version, url } = info;
  const title = el("h2", {}, t("updatesAvailableTitle"));
  const text = el("p", { "aria-live": "polite" });
  const bar = el("div", { class: "progress", role: "progressbar", "aria-valuemin": "0", "aria-valuemax": "100" }, el("i"));
  const footer = el("footer");
  const dialog = el("dialog", { class: "message update", "aria-label": t("updatesAvailableTitle") },
    title, text, bar, footer);
  /** What closing the dialog means now: the installation cannot be stopped. */
  let state: "asking" | "loading" | "installing" = "asking";

  const button = (label: string, run: () => void, isPrimary = false) =>
    el("button", { class: isPrimary ? "button primary" : "button", onclick: run }, label);
  const close = () => fadeOut(dialog);
  const link = () => url && button(t("updatesDownload"), () => {
    close();
    void backend.openUrl(url);
  }, true);

  function show(message: string, ...buttons: (HTMLElement | null | false | "")[]) {
    text.textContent = message;
    bar.hidden = state === "asking";
    const shown = buttons.filter((item) => item instanceof HTMLElement);
    footer.replaceChildren(...shown);
    footer.hidden = shown.length === 0;
    shown.at(-1)?.focus();
  }

  function progress(percent: number) {
    bar.setAttribute("aria-valuenow", String(percent));
    bar.style.setProperty("--done", `${percent}%`);
  }

  function failed(error: unknown) {
    console.error("The update was not installed:", error);
    state = "asking";
    show(t("updatesInstallFailed"), button(t("updatesLater"), close), link());
  }

  function stop() {
    if (state !== "loading") return;
    state = "asking";
    void backend.cancelUpdate();
  }

  async function start() {
    state = "loading";
    progress(0);
    show(t("updatesDownloading").replace("{n}", version), button(t("exportCancel"), () => {
      // At once: the download may end while the dialog fades.
      stop();
      close();
    }));
    await backend.downloadUpdate((step) => {
      if (state !== "loading") return;
      if (step.event === "loaded") progress(step.percent);
      else if (step.event === "failed") failed(step.error);
      else install();
    });
  }

  function install() {
    state = "installing";
    progress(100);
    show(t("updatesInstalling"));
    // The new version starts and this one ends, so only an error comes back.
    backend.installUpdate().catch(failed);
  }

  dialog.addEventListener("cancel", (event) => { if (state === "installing") event.preventDefault(); });
  dialog.addEventListener("close", () => {
    stop();
    dialog.remove();
  });
  document.body.append(dialog);
  dialog.showModal();
  const available = t("updatesAvailable").replace("{n}", version);
  if (info.installable) {
    show(`${available} ${t("updatesRestarts")}`, button(t("updatesLater"), close),
      button(t("updatesInstall"), () => void start().catch(failed), true));
  } else {
    show(available, button(t("updatesLater"), close), link());
  }
}
