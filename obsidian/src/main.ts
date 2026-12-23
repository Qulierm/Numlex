import { editorInfoField, MarkdownRenderChild, Notice, Plugin, PluginSettingTab, requestUrl, Setting } from "obsidian";
import type { App, MarkdownPostProcessorContext } from "obsidian";
import type { EditorView } from "@codemirror/view";
import { environment, limits, options, readSettings } from "../../app/src/settings.ts";
import type { Settings } from "../../app/src/settings.ts";
import wasm from "../dist/engine.wasm";
import { blockName, findBlocks } from "./blocks.ts";
import { sheetElement } from "./draw.ts";
import { answersWhileTyping } from "./editing.ts";
import { Engine } from "./engine.ts";
import type { Row } from "./engine.ts";
import { MINUTE, RatesKeeper } from "./rates.ts";

/** Answers of blocks that did not change, the last ones asked for. */
const KEPT = 50;
/** Kept on this device: with the settings, every hour would sync a new file. */
const RATES = "numlex-rates";
const RATES_URL = "https://open.er-api.com/v6/latest/USD";

export default class NumlexPlugin extends Plugin {
  declare settings: Settings;
  #engine: Engine | undefined;
  #loading: Promise<void> | undefined;
  #revision = 0;
  #answers = new Map<string, Row[]>();
  readonly #drawn = new Set<Sheet>();
  #isUnloaded = false;
  readonly rates = new RatesKeeper({
    // A reply from the cache would pass for new rates, even offline.
    download: async () => (await soon(requestUrl({ url: RATES_URL, headers: { "Cache-Control": "no-cache" } }))).json,
    use: (document) => this.#engine?.useRates(document) ?? false,
    load: () => this.app.loadLocalStorage(RATES),
    save: (kept) => this.app.saveLocalStorage(RATES, kept),
    changed: () => this.refresh(),
  });

  override async onload() {
    this.settings = readSettings(await this.loadData());
    this.addSettingTab(new NumlexSettings(this.app, this));
    this.registerMarkdownCodeBlockProcessor("numlex", (content, element, context) => {
      const sheet = new Sheet(this, element, content, nameIn(context, element));
      context.addChild(sheet);
    });
    this.registerEditorExtension(
      answersWhileTyping({
        rows: (view, order, content) => this.#engine
          ? this.rows(blockName(pathOf(view), order), content)
          : void this.ready(),
        copied,
        revision: () => this.#revision,
      }),
    );
  }

  override onunload() {
    this.#isUnloaded = true;
  }

  /** Loads the engine and the rates with the first block, so notes without one
      do not pay for them. */
  ready(): Promise<void> {
    return this.#loading ??= Engine.load(wasm).then(
      (engine) => {
        if (this.#isUnloaded) return;
        this.#engine = engine;
        this.rates.restore();
        this.refresh();
        void this.rates.refresh();
        this.registerInterval(window.setInterval(() => void this.rates.refresh(), MINUTE));
      },
      (error) => {
        console.error("Numlex: the engine did not start", error);
        new Notice("Numlex could not start its engine.");
      },
    );
  }

  rows(name: string, content: string): Row[] | undefined {
    if (!this.#engine) return undefined;
    const now = environment(this.settings);
    // The minute matters for lines such as `now` and `today`.
    const key = JSON.stringify([name, content, Math.floor(now.temporal.now / 60)]);
    let rows = this.#answers.get(key);
    if (!rows) {
      try {
        rows = this.#engine.answer(name, content, now).rows;
      } catch (error) {
        console.error("Numlex: no answers for a block", error);
        rows = [];
      }
    }
    this.#answers.delete(key);
    this.#answers.set(key, rows);
    if (this.#answers.size > KEPT) this.#answers.delete(this.#answers.keys().next().value!);
    return rows;
  }

  /** Draws everything again, after the settings or the engine changed. */
  refresh() {
    this.#revision++;
    this.#answers.clear();
    for (const sheet of this.#drawn) sheet.draw();
    // An empty update makes open editors look at `revision`.
    this.app.workspace.updateOptions();
  }

  async saveSettings() {
    await this.saveData(this.settings);
    this.refresh();
  }

  track(sheet: Sheet) {
    this.#drawn.add(sheet);
    if (!this.#engine) void this.ready();
  }

  untrack(sheet: Sheet) {
    this.#drawn.delete(sheet);
  }
}

class Sheet extends MarkdownRenderChild {
  readonly #plugin: NumlexPlugin;
  readonly #content: string;
  readonly #name: string;

  constructor(plugin: NumlexPlugin, element: HTMLElement, content: string, name: string) {
    super(element);
    this.#plugin = plugin;
    this.#content = content;
    this.#name = name;
  }

  override onload() {
    this.#plugin.track(this);
    this.draw();
  }

  override onunload() {
    this.#plugin.untrack(this);
  }

  draw() {
    const rows = this.#plugin.rows(this.#name, this.#content) ?? [];
    this.containerEl.replaceChildren(sheetElement(this.#content, rows, copied));
  }
}

/** A request that never ends must not hold anything up. */
const soon = <T>(request: PromiseLike<T>) => Promise.race([
  request,
  new Promise<never>((_, failed) => window.setTimeout(() => failed(new Error("No answer in time")), 8000)),
]);

const copied = () => void new Notice("Copied", 1200);

const pathOf = (view: EditorView) => view.state.field(editorInfoField, false)?.file?.path ?? "";

function nameIn(context: MarkdownPostProcessorContext, element: HTMLElement): string {
  const section = context.getSectionInfo(element);
  if (!section) return blockName(context.sourcePath, 0);
  const order = findBlocks(section.text.split("\n")).findIndex(({ from }) => from > section.lineStart);
  return blockName(context.sourcePath, Math.max(0, order));
}

class NumlexSettings extends PluginSettingTab {
  readonly #plugin: NumlexPlugin;

  constructor(app: App, plugin: NumlexPlugin) {
    super(app, plugin);
    this.#plugin = plugin;
  }

  override display() {
    const { containerEl } = this;
    const { settings } = this.#plugin;
    const save = () => void this.#plugin.saveSettings();
    containerEl.empty();
    new Setting(containerEl)
      .setName("Number format")
      .setDesc("How numbers are read and shown.")
      .addDropdown((dropdown) => {
        const names: Record<Settings["region"], string> = {
          system: "System",
          standard: "Standard (1,234.5)",
          northAmerica: "North America (1,234.5)",
          westernEurope: "Western Europe (1.234,5)",
          easternEurope: "Eastern Europe (1 234,5)",
        };
        for (const region of options("region")) dropdown.addOption(region, names[region]);
        dropdown.setValue(settings.region).onChange((value) => {
          settings.region = value as Settings["region"];
          save();
        });
      });
    const [low, high] = limits("decimalPlaces");
    new Setting(containerEl)
      .setName("Decimal places")
      .setDesc("Only rounds what is shown.")
      .addSlider((slider) => slider.setLimits(low, high, 1).setValue(settings.decimalPlaces).setDynamicTooltip()
        .onChange((value) => {
          settings.decimalPlaces = value;
          save();
        }));
    new Setting(containerEl)
      .setName("Group thousands")
      .addToggle((toggle) => toggle.setValue(settings.showThousands).onChange((value) => {
        settings.showThousands = value;
        save();
      }));
    const { fetchedAt } = this.#plugin.rates;
    const updated = fetchedAt ? `Updated ${new Date(fetchedAt).toLocaleString()}.` : "Not loaded yet.";
    new Setting(containerEl)
      .setName("Exchange rates")
      .setDesc(`${updated} They come from open.er-api.com every hour while you use Numlex blocks. Nothing from your notes is sent.`);
  }
}
