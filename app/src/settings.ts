import type { Environment } from "./backend.ts";
import { el, icon } from "./dom.ts";
import { languages, t } from "./strings.ts";

export interface Settings {
  language: string;
  appearance: "auto" | "light" | "dark";
  region: "standard" | "system" | "westernEurope" | "easternEurope";
  decimalPlaces: number;
  showThousands: boolean;
  compact: boolean;
  fontSize: number;
  lineNumbers: boolean;
  showTotal: boolean;
  answersWidth: number;
  sidebar: boolean;
}

const defaults: Settings = {
  language: "auto",
  appearance: "auto",
  region: "system",
  decimalPlaces: 10,
  showThousands: true,
  compact: false,
  fontSize: 20,
  lineNumbers: true,
  showTotal: true,
  answersWidth: 200,
  sidebar: true,
};

export const MIN_ANSWERS = 140;
export const MAX_ANSWERS = 400;
const MIN_TEXT = 14;
const MAX_TEXT = 30;

const within = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value));

/** Saved settings, with the defaults for whatever is missing or unusable. */
export function readSettings(saved: unknown): Settings {
  const settings = { ...defaults };
  if (saved && typeof saved === "object") {
    for (const key of Object.keys(defaults) as (keyof Settings)[]) {
      const value = (saved as Record<string, unknown>)[key];
      if (typeof value === typeof defaults[key]) Object.assign(settings, { [key]: value });
    }
  }
  const known = { appearance: ["auto", "light", "dark"], region: Object.keys(regions()) };
  if (!known.appearance.includes(settings.appearance)) settings.appearance = defaults.appearance;
  if (!known.region.includes(settings.region)) settings.region = defaults.region;
  settings.decimalPlaces = within(Math.round(settings.decimalPlaces), 0, 10);
  settings.fontSize = within(Math.round(settings.fontSize), MIN_TEXT, MAX_TEXT);
  settings.answersWidth = within(settings.answersWidth, MIN_ANSWERS, MAX_ANSWERS);
  return settings;
}

function separator(type: "decimal" | "group"): string {
  const parts = new Intl.NumberFormat(undefined, { useGrouping: true }).formatToParts(1234567.8);
  return parts.find((part) => part.type === type)?.value ?? (type === "decimal" ? "." : ",");
}

export function environment(settings: Settings): Environment {
  const now = new Date();
  return {
    today: [now.getFullYear(), now.getMonth() + 1, now.getDate()],
    decimalSeparator: separator("decimal"),
    groupingSeparator: separator("group"),
    region: settings.region,
    decimalPlaces: settings.decimalPlaces,
    showThousands: settings.showThousands,
    compact: settings.compact,
  };
}

const regions = (): Record<Settings["region"], string> => ({
  standard: "1,234.56",
  westernEurope: "1.234,56",
  easternEurope: "1 234,56",
  system: t("appearanceAuto"),
});

export function openSettings(settings: Settings, changed: (settings: Settings) => void) {
  const set = (change: Partial<Settings>) => {
    settings = { ...settings, ...change };
    changed(settings);
    // Drawn again, so the dialog speaks a new language at once.
    const controls = () => [...dialog.querySelectorAll<HTMLElement>("input, button")];
    const at = controls().indexOf(document.activeElement as HTMLElement);
    fill();
    controls()[at]?.focus();
  };

  /** A row of keys of which one is pressed. */
  const keys = (title: string, key: "appearance" | "region" | "language", options: [string, string, HTMLElement?][]) =>
    el("fieldset", { class: `choice ${key}` },
      el("legend", {}, title),
      el("div", { class: "keys" }, ...options.map(([value, name, picture]) => {
        const radio = el("input", { type: "radio", name: key, value, onchange: () => set({ [key]: value }) });
        radio.checked = settings[key] === value;
        return el("label", { class: "key" }, radio, picture, name);
      })),
    );

  const stepper = (title: string, key: "decimalPlaces" | "fontSize", low: number, high: number) => {
    const value = settings[key];
    const step = (name: "minus" | "plus", by: number) =>
      el("button", {
        class: "key",
        "aria-label": `${title}: ${value + by}`,
        // Not `disabled`, which would take the focus away at the end.
        "aria-disabled": value + by < low || value + by > high ? "true" : undefined,
        onclick: () => set({ [key]: within(value + by, low, high) }),
      }, icon(name));
    return el("div", { class: "row" },
      el("span", {}, title),
      el("div", { class: "stepper", role: "group", "aria-label": title },
        step("minus", -1), el("output", {}, String(value)), step("plus", 1)),
    );
  };

  const toggle = (title: string, key: "showThousands" | "compact" | "lineNumbers" | "showTotal") => {
    const box = el("input", { type: "checkbox", role: "switch", onchange: () => set({ [key]: box.checked }) });
    box.checked = settings[key];
    return el("label", { class: "row" }, el("span", {}, title), box);
  };

  const dialog = el("dialog", { class: "settings" });
  const fill = () => {
    dialog.setAttribute("aria-label", t("settings"));
    const auto = t("appearanceAuto");
    dialog.replaceChildren(
      el("header", {},
        el("h2", {}, t("settings")),
        el("button", { class: "tool", "aria-label": t("close"), title: t("close"), onclick: () => dialog.close() },
          icon("close")),
      ),
      el("section", {},
        keys(t("appearance"), "appearance", [
          ["auto", auto, icon("auto")],
          ["light", t("appearanceLight"), icon("light")],
          ["dark", t("appearanceDark"), icon("dark")],
        ]),
        stepper(t("fontSize"), "fontSize", MIN_TEXT, MAX_TEXT),
        toggle(t("lineNumbers"), "lineNumbers"),
        toggle(t("showTotalBar"), "showTotal"),
      ),
      el("section", {},
        keys(t("region"), "region", Object.entries(regions())),
        stepper(t("rounding"), "decimalPlaces", 0, 10),
        toggle(t("grouping"), "showThousands"),
        toggle(t("compact"), "compact"),
      ),
      el("section", {},
        keys(t("language"), "language", [["auto", auto], ...Object.entries(languages)]),
      ),
    );
  };
  fill();
  dialog.addEventListener("click", (event) => {
    if (event.target === dialog) dialog.close();
  });
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
}

export function showMessage(title: string, text: string) {
  const dialog = el("dialog", { class: "message", "aria-label": title },
    el("h2", {}, title),
    el("p", {}, text),
    el("footer", {}, el("button", { class: "key primary", onclick: () => dialog.close() }, t("ok"))),
  );
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
}
