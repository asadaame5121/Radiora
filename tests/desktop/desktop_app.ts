import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { type Browser, chromium, type Page, test as base, type TestInfo } from "@playwright/test";

const BUILD = resolve(import.meta.dirname, "../../target/e2e/debug");
const READY_TIMEOUT_MS = 60_000;
const EXIT_TIMEOUT_MS = 15_000;
const POLL_MS = 100;

/** One running process of the v3 app, driven through the CDP port of its WebView2. */
export class DesktopApp {
	private log = "";
	private browser: Browser | null = null;
	private readonly process: ChildProcess;
	private readonly port: number;
	private readonly name: string;

	private constructor(process: ChildProcess, port: number, name: string) {
		this.process = process;
		this.port = port;
		this.name = name;
		for (const stream of [process.stdout, process.stderr]) {
			stream?.on("data", (chunk: Buffer) => {
				this.log += chunk.toString();
			});
		}
		process.on("error", (error) => {
			this.log += `\n${error}`;
		});
	}

	static async spawn(dataDir: string, profileDir: string, name: string): Promise<DesktopApp> {
		const port = await freePort();
		const child = spawn(join(BUILD, "radiora-desktop.exe"), {
			env: {
				...process.env,
				RADIORA_V3_DATA_DIR: dataDir,
				WEBVIEW2_USER_DATA_FOLDER: profileDir,
				WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
			},
			stdio: ["ignore", "pipe", "pipe"],
		});
		return new DesktopApp(child, port, name);
	}

	/** Waits for the page of the main window. */
	async open(): Promise<Page> {
		const deadline = Date.now() + READY_TIMEOUT_MS;
		while (!(await this.debuggerAnswers())) {
			if (this.exited) throw new Error(`The app exited during startup.\n${this.log}`);
			if (Date.now() > deadline) throw new Error(`WebView2 did not answer.\n${this.log}`);
			await new Promise((done) => setTimeout(done, POLL_MS));
		}
		this.browser = await chromium.connectOverCDP(`http://127.0.0.1:${this.port}`);
		const [context] = this.browser.contexts();
		await context.tracing.start({ screenshots: true, snapshots: true });
		const page = context.pages()[0] ?? (await context.waitForEvent("page"));
		await page.waitForURL(/\/v3\.html$/);
		return page;
	}

	/** Closes the window as a user does (WM_CLOSE) and waits until the process has ended. */
	async close(): Promise<void> {
		const ended = once(this.process, "exit", { signal: AbortSignal.timeout(EXIT_TIMEOUT_MS) });
		execFileSync("taskkill", ["/pid", String(this.process.pid)]);
		const [code] = await ended;
		if (code !== 0) throw new Error(`The app exited with code ${code}.\n${this.log}`);
	}

	/** Keeps the evidence of a failed test, then ends a process that is still running. */
	async dispose(testInfo: TestInfo): Promise<void> {
		try {
			if (testInfo.status !== testInfo.expectedStatus) await this.keepEvidence(testInfo);
		} finally {
			if (!this.exited) {
				const ended = once(this.process, "exit");
				execFileSync("taskkill", ["/pid", String(this.process.pid), "/t", "/f"]);
				await ended;
			}
		}
	}

	private get exited(): boolean {
		return (
			this.process.pid === undefined ||
			this.process.exitCode !== null ||
			this.process.signalCode !== null
		);
	}

	private async debuggerAnswers(): Promise<boolean> {
		try {
			return (await fetch(`http://127.0.0.1:${this.port}/json/version`)).ok;
		} catch {
			return false;
		}
	}

	private async keepEvidence(testInfo: TestInfo): Promise<void> {
		await testInfo.attach(`${this.name}.log`, { body: this.log, contentType: "text/plain" });
		const [context] = this.browser?.contexts() ?? [];
		if (this.exited || !context) return;
		await context.pages()[0]?.screenshot({ path: testInfo.outputPath(`${this.name}.png`) });
		await context.tracing.stop({ path: testInfo.outputPath(`${this.name}-trace.zip`) });
	}
}

/** A synthetic workspace in a temporary folder, and the app processes started on it. */
export class DesktopWorkspace {
	private readonly apps: DesktopApp[] = [];
	private readonly root: string;

	private constructor(root: string) {
		this.root = root;
	}

	static async create(): Promise<DesktopWorkspace> {
		const workspace = new DesktopWorkspace(await mkdtemp(join(tmpdir(), "radiora-v3-e2e-")));
		execFileSync(join(BUILD, "examples/write_fixture.exe"), [workspace.dataDir]);
		return workspace;
	}

	/** Starts a new process with an empty WebView profile: only the workspace is carried over. */
	async start(): Promise<DesktopApp> {
		const name = `app-${this.apps.length + 1}`;
		const app = await DesktopApp.spawn(this.dataDir, join(this.root, `webview-${name}`), name);
		this.apps.push(app);
		return app;
	}

	async dispose(testInfo: TestInfo): Promise<void> {
		for (const app of this.apps) await app.dispose(testInfo);
		// WebView2 helper processes release the profile shortly after the app has ended.
		await rm(this.root, { recursive: true, force: true, maxRetries: 20, retryDelay: POLL_MS });
	}

	private get dataDir(): string {
		return join(this.root, "data");
	}
}

export const test = base.extend<{ workspace: DesktopWorkspace }>({
	// biome-ignore lint/correctness/noEmptyPattern: Playwright requires an object pattern here.
	workspace: async ({}, use, testInfo) => {
		const workspace = await DesktopWorkspace.create();
		await use(workspace);
		await workspace.dispose(testInfo);
	},
});

async function freePort(): Promise<number> {
	const server = createServer().listen(0, "127.0.0.1");
	await once(server, "listening");
	const address = server.address();
	server.close();
	await once(server, "close");
	if (address === null || typeof address === "string") throw new Error("No TCP port was assigned.");
	return address.port;
}
