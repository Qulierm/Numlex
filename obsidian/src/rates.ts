// Exchange rates: downloaded every hour, and kept for use offline.

/** What open.er-api.com answers, as far as it is used. */
export interface RatesDocument {
  result: string;
  base_code: string;
  rates: Record<string, number>;
}

export interface KeptRates {
  document: RatesDocument;
  /** Milliseconds since 1970. */
  fetchedAt: number;
}

export interface RatesHost {
  download(): Promise<RatesDocument>;
  /** Gives the rates to the engine, which knows whether they are usable. */
  use(document: RatesDocument): boolean;
  load(): unknown;
  save(kept: KeptRates): void;
  changed(): void;
}

const HOUR = 3_600_000;
export const MINUTE = 60_000;

export class RatesKeeper {
  readonly #host: RatesHost;
  #due = 0;
  /** When the rates in use were downloaded; 0 without any. */
  fetchedAt = 0;

  constructor(host: RatesHost) {
    this.#host = host;
  }

  /** Takes the rates of the last time. */
  restore() {
    try {
      const kept = this.#host.load() as KeptRates | null;
      if (!kept || typeof kept.fetchedAt !== "number" || !this.#host.use(kept.document)) return;
      this.fetchedAt = kept.fetchedAt;
      this.#due = kept.fetchedAt + HOUR;
    } catch {
      // Damaged rates are downloaded again.
    }
  }

  /** Downloads new rates once they are an hour old. */
  async refresh(now = Date.now()) {
    // A clock that was set back must not hold up new rates.
    if (now < this.#due && now >= this.fetchedAt) return;
    this.#due = now + MINUTE;
    this.fetchedAt = Math.min(this.fetchedAt, now);
    try {
      const { result, base_code, rates } = await this.#host.download();
      const document = { result, base_code, rates };
      if (!this.#host.use(document)) return;
      this.fetchedAt = now;
      this.#due = now + HOUR;
      this.#host.save({ document, fetchedAt: now });
      this.#host.changed();
    } catch {
      // Offline: the kept rates stay, and the next minute tries again.
    }
  }
}
