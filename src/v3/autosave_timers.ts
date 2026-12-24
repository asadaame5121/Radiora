/** Initial values of #419; may be revised after measuring. */
export const AUTOSAVE_IDLE_MS = 500;
export const AUTOSAVE_MAX_WAIT_MS = 5_000;

type Timer = ReturnType<typeof setTimeout>;

/** Per Block: fires once input pauses, and at the latest `AUTOSAVE_MAX_WAIT_MS` after it began. */
export class AutosaveTimers {
	readonly #timers = new Map<string, { idle: Timer; deadline: Timer }>();
	readonly #onDue: (id: string) => void;

	constructor(onDue: (id: string) => void) {
		this.#onDue = onDue;
	}

	restart(id: string): void {
		const running = this.#timers.get(id);
		if (running) clearTimeout(running.idle);
		const fire = () => {
			this.cancel(id);
			this.#onDue(id);
		};
		this.#timers.set(id, {
			idle: setTimeout(fire, AUTOSAVE_IDLE_MS),
			deadline: running?.deadline ?? setTimeout(fire, AUTOSAVE_MAX_WAIT_MS),
		});
	}

	cancel(id: string): void {
		const running = this.#timers.get(id);
		if (!running) return;
		clearTimeout(running.idle);
		clearTimeout(running.deadline);
		this.#timers.delete(id);
	}

	cancelAll(): void {
		for (const id of [...this.#timers.keys()]) this.cancel(id);
	}
}
