import { expect, test } from "bun:test";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { runPi } from "../lib/child-pi.ts";

test("timeout stops descendant processes holding stdio open", async () => {
	const dir = fs.mkdtempSync(path.join(os.tmpdir(), "piron-child-pi-"));
	const script = path.join(dir, "fake-sidecar.ts");
	const pidFile = path.join(dir, "descendant.pid");
	fs.writeFileSync(
		script,
		`import { spawn } from "node:child_process";
import * as fs from "node:fs";
const child = spawn("sleep", ["30"], { stdio: "inherit" });
fs.writeFileSync(${JSON.stringify(pidFile)}, String(child.pid));
setInterval(() => {}, 1000);
`,
	);
	const prevArgv1 = process.argv[1];
	process.argv[1] = script;
	const started = Date.now();
	try {
		await expect(
			runPi({
				name: "sidecar",
				args: [],
				input: "",
				cwd: dir,
				timeoutMs: 250,
			}),
		).rejects.toThrow("sidecar timed out");
		expect(Date.now() - started).toBeLessThan(3000);
		if (fs.existsSync(pidFile)) {
			const pid = Number(fs.readFileSync(pidFile, "utf8"));
			expect(() => process.kill(pid, 0)).toThrow();
		}
	} finally {
		process.argv[1] = prevArgv1;
		fs.rmSync(dir, { recursive: true, force: true });
	}
});
