import { expect, test } from "bun:test";
import { chmod, mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";
import { Type } from "typebox";
import routing from "../routing.ts";
import { withTestSession } from "./helpers.ts";

const stubCodemode = (pi: ExtensionAPI) => {
	pi.registerTool({
		name: "codemode",
		label: "codemode",
		description: "",
		parameters: Type.Object({}),
		execute: async () => ({ content: [], details: undefined }),
	});
};

async function installStubs(dir: string, names: string[]): Promise<void> {
	await mkdir(dir, { recursive: true });
	for (const name of names) {
		const file = join(dir, name);
		await writeFile(file, "#!/bin/sh\n");
		await chmod(file, 0o755);
	}
}

test("adapts CLI routing advice to installed tools on PATH and in pi's bin dir", async () => {
	const prevPath = process.env.PATH;
	const prevAgentDir = process.env.PI_CODING_AGENT_DIR;
	try {
		await withTestSession([stubCodemode, routing], async (session, root) => {
			const bin = join(root, "path-bin");
			await installStubs(bin, ["git", "node", "python3"]);
			process.env.PATH = bin;
			process.env.PI_CODING_AGENT_DIR = root;

			const result = await session.extensionRunner.emitBeforeAgentStart(
				{ messageType: "user", prompt: "hi" },
				{
					cwd: root,
					selectedTools: session.getActiveToolNames(),
					toolSnippets: { bash: "Execute bash commands" },
				},
			);
			expect(result.systemPromptOptions.toolSnippets.bash).toBe(
				"Execute bash commands in the cwd, fresh each call (grep, find, git, etc.)",
			);
			const text = result.systemPromptOptions.sections.tool_routing ?? "";
			expect(text).toContain("Search: `grep` for content, `find` for filenames.");
			expect(text).toContain("JSON: `JSON.parse` in codemode for files and tool results.");
			expect(text).toContain("`node` for JS, `python3` for Python libs/imports");
			expect(text).toContain("`/tmp/*.{js,py}`");
			expect(text).not.toContain("`rg`");
			expect(text).not.toContain("`fd`");
			expect(text).not.toContain("`jq`");
			expect(text).not.toContain("`bun`");
			expect(text).not.toContain("`uv run`");
			expect(text).not.toContain("lspyx");
			expect(text).not.toContain("gopls");
		});

		await withTestSession([stubCodemode, routing], async (session, root) => {
			const pathBin = join(root, "path-bin");
			const agentBin = join(root, "bin");
			await installStubs(pathBin, ["jq", "git", "bun", "uv"]);
			await installStubs(agentBin, ["rg", "fd"]);
			process.env.PATH = pathBin;
			process.env.PI_CODING_AGENT_DIR = root;

			const result = await session.extensionRunner.emitBeforeAgentStart(
				{ messageType: "user", prompt: "hi" },
				{
					cwd: root,
					selectedTools: session.getActiveToolNames(),
					toolSnippets: { bash: "Execute bash commands" },
				},
			);
			expect(result.systemPromptOptions.toolSnippets.bash).toBe(
				"Execute bash commands in the cwd, fresh each call (rg, fd, jq, git, etc.)",
			);
			const text = result.systemPromptOptions.sections.tool_routing ?? "";
			expect(text).toContain("Search: `rg` for content, `fd` for filenames, not grep or find.");
			expect(text).toContain("JSON: `jq` for files and command output, `JSON.parse` for tool results.");
			expect(text).toContain("`bun` by default, `uv run` Python");
			expect(text).toContain("`/tmp/*.{ts,py}`");
		});
	} finally {
		if (prevPath === undefined) delete process.env.PATH;
		else process.env.PATH = prevPath;
		if (prevAgentDir === undefined) delete process.env.PI_CODING_AGENT_DIR;
		else process.env.PI_CODING_AGENT_DIR = prevAgentDir;
	}
});
