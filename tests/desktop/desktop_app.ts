import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { type Browser, chromium, type Page, test as base, type TestInfo } from "@playwright/test";
import { E2E_IDENTIFIER } from "../../scripts/v3_page_config.ts";

const BUILD = resolve(import.meta.dirname, "../../target/e2e/debug");
/** WebView profile of the test build. Only the tests use it, one app at a time. */
const PROFILE = join(requiredEnv("LOCALAPPDATA"), E2E_IDENTIFIER);
/** WebView2 writes the CDP port it chose to the first line of this file. */
const PORT_FILE = join(PROFILE, "EBWebView", "DevToolsActivePort");
const READY_TIMEOUT_MS = 60_000;
const EXIT_TIMEOUT_MS = 15_000;
const POLL_MS = 100;

/** One running process of the v3 app, driven through the CDP port of its WebView2. */
export class DesktopApp {
	private log = "";
	private browser: Browser | null = null;
	private readonly process: ChildProcess;
	private readonly name: string;

	private constructor(process: ChildProcess, name: string) {
		this.process = process;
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

	/** Starts a process with an empty WebView profile: only the workspace is carried over. */
	static async spawn(dataDir: string, name: string): Promise<DesktopApp> {
		await removeFolder(PROFILE);
		const child = spawn(join(BUILD, "radiora-desktop.exe"), {
			env: { ...process.env, RADIORA_V3_DATA_DIR: dataDir },
			stdio: ["ignore", "pipe", "pipe"],
		});
		return new DesktopApp(child, name);
	}

	/** Waits for the page of the main window. */
	async open(): Promise<Page> {
		this.browser = await chromium.connectOverCDP(`http://127.0.0.1:${await this.cdpPort()}`);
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

	private async cdpPort(): Promise<string> {
		const deadline = Date.now() + READY_TIMEOUT_MS;
		while (true) {
			const [port] = (await readIfPresent(PORT_FILE)).split("\n");
			if (port) return port;
			if (this.exited) throw new Error(`The app exited during startup.\n${this.log}`);
			if (Date.now() > deadline) throw new Error(`WebView2 opened no CDP port.\n${this.log}`);
			await new Promise((done) => setTimeout(done, POLL_MS));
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
	private writeBlocker: DatabaseSync | null = null;
	private readonly root: string;

	private constructor(root: string) {
		this.root = root;
	}

	static async create(): Promise<DesktopWorkspace> {
		const workspace = new DesktopWorkspace(await mkdtemp(join(tmpdir(), "radiora-v3-e2e-")));
		execFileSync(join(BUILD, "examples/write_fixture.exe"), [workspace.dataDir]);
		return workspace;
	}

	async start(): Promise<DesktopApp> {
		const name = `app-${this.apps.length + 1}`;
		const app = await DesktopApp.spawn(this.dataDir, name);
		this.apps.push(app);
		return app;
	}

	/**
	 * Makes every save fail until the returned function is called, by holding the write lock of the
	 * database as another program could. The data is not changed.
	 */
	blockWrites(): () => void {
		const blocker = new DatabaseSync(join(this.dataDir, "workspace.db"));
		this.writeBlocker = blocker;
		blocker.exec("BEGIN IMMEDIATE");
		return () => {
			blocker.close();
			this.writeBlocker = null;
		};
	}

	async dispose(testInfo: TestInfo): Promise<void> {
		this.writeBlocker?.close();
		for (const app of this.apps) await app.dispose(testInfo);
		await removeFolder(this.root);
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

async function readIfPresent(path: string): Promise<string> {
	try {
		return await readFile(path, "utf8");
	} catch (error) {
		// WebView2 creates the file during startup and may still hold it open.
		if (
			error instanceof Error &&
			"code" in error &&
			["ENOENT", "EBUSY"].includes(`${error.code}`)
		) {
			return "";
		}
		throw error;
	}
}

/** WebView2 helper processes release the profile shortly after the app has ended. */
async function removeFolder(path: string): Promise<void> {
	await rm(path, { recursive: true, force: true, maxRetries: 20, retryDelay: POLL_MS });
}

function requiredEnv(name: string): string {
	const value = process.env[name];
	if (!value) throw new Error(`${name} is not set.`);
	return value;
}
