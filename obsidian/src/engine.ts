// The engine in WebAssembly. It gets the few system calls it needs from here:
// the clock, random numbers and a place for its error messages.

import type { Environment } from "../../app/src/backend.ts";
import type { RatesDocument } from "./rates.ts";

/** What a line shows; the engine sends more. */
export interface Row {
  text?: string;
  copy?: string;
  note?: { kind: string };
  isTotal: boolean;
  isDivider: boolean;
  /** Role, start and end in the line, in UTF-16 units. */
  spans: [string, number, number][];
}

export interface View {
  rows: Row[];
}

interface Exports {
  memory: WebAssembly.Memory;
  _initialize?: () => void;
  numlex_allocate(length: number): number;
  numlex_answer(request: number, length: number): bigint;
  numlex_release(reply: number, length: number): void;
}

const BAD_FILE = 8;
const NOT_SUPPORTED = 52;

export class Engine {
  readonly #module: WebAssembly.Module;
  #exports: Exports;
  #rates: RatesDocument | undefined;

  private constructor(module: WebAssembly.Module) {
    this.#module = module;
    this.#exports = start(module);
  }

  static async load(bytes: BufferSource): Promise<Engine> {
    return new Engine(await WebAssembly.compile(bytes));
  }

  /** Answers every line of `content`. Throws when the engine cannot. */
  answer(sheet: string, content: string, environment: Environment): View {
    return this.#ask({ request: "edit", sheet, content, environment }) as View;
  }

  /** Answers whether the rates were usable. If not, the ones before stay. */
  useRates(document: RatesDocument): boolean {
    const isUsable = this.#ask({ request: "rates", document }) === true;
    if (isUsable) this.#rates = document;
    return isUsable;
  }

  #ask(request: object): unknown {
    const reply = JSON.parse(this.send(JSON.stringify(request)));
    if (reply?.error) throw new Error(reply.error);
    return reply;
  }

  send(request: string): string {
    try {
      const { memory, numlex_allocate, numlex_answer, numlex_release } = this.#exports;
      const bytes = new TextEncoder().encode(request);
      const address = numlex_allocate(bytes.length);
      new Uint8Array(memory.buffer).set(bytes, address);
      const reply = BigInt.asUintN(64, numlex_answer(address, bytes.length));
      const [from, length] = [Number(reply >> 32n), Number(reply & 0xffffffffn)];
      const text = new TextDecoder().decode(new Uint8Array(memory.buffer, from, length));
      numlex_release(from, length);
      return text;
    } catch (error) {
      // Its memory can be in any state now.
      this.#exports = start(this.#module);
      const rates = this.#rates;
      this.#rates = undefined;
      if (rates) this.useRates(rates);
      throw error;
    }
  }
}

function start(module: WebAssembly.Module): Exports {
  let exports: Exports;
  const memory = () => new DataView(exports.memory.buffer);
  const calls: Record<string, (...values: number[]) => number> = {
    clock_time_get: (_clock, _precision, to) => {
      memory().setBigUint64(to!, BigInt(Date.now()) * 1_000_000n, true);
      return 0;
    },
    random_get: (to, length) => {
      // One call fills at most 65536 bytes.
      for (let done = 0; done < length!; done += 65536) {
        const size = Math.min(65536, length! - done);
        crypto.getRandomValues(new Uint8Array(exports.memory.buffer, to! + done, size));
      }
      return 0;
    },
    environ_sizes_get: (count, size) => {
      memory().setUint32(count!, 0, true);
      memory().setUint32(size!, 0, true);
      return 0;
    },
    environ_get: () => 0,
    fd_write: (_file, parts, count, written) => {
      let text = "";
      let total = 0;
      for (let i = 0; i < count!; i++) {
        const from = memory().getUint32(parts! + i * 8, true);
        const length = memory().getUint32(parts! + i * 8 + 4, true);
        text += new TextDecoder().decode(new Uint8Array(exports.memory.buffer, from, length));
        total += length;
      }
      memory().setUint32(written!, total, true);
      if (text.trim()) console.error(`Numlex: ${text.trim()}`);
      return 0;
    },
    fd_prestat_get: () => BAD_FILE,
    proc_exit: (code) => {
      throw new Error(`The engine stopped with code ${code}`);
    },
  };
  const imports: Record<string, Record<string, WebAssembly.ImportValue>> = {};
  for (const { module: from, name } of WebAssembly.Module.imports(module)) {
    (imports[from] ??= {})[name] = calls[name] ?? (() => NOT_SUPPORTED);
  }
  exports = new WebAssembly.Instance(module, imports).exports as unknown as Exports;
  exports._initialize?.();
  return exports;
}
