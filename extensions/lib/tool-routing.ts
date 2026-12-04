import { accessSync, constants, statSync } from "node:fs";
import * as path from "node:path";
import { type ExtensionAPI, getAgentDir } from "@earendil-works/pi-coding-agent";

/**
 * Routes work by turns and output rather than tool runtime, since a model turn takes seconds while
 * local CLIs take milliseconds. Adapts CLI advice to what is installed, strips overlapping
 * built-in guidelines, and exposes deferred web tools.
 */

export interface CliTools {
	rg: boolean;
	fd: boolean;
	jq: boolean;
	git: boolean;
	bun: boolean;
	node: boolean;
	uv: boolean;
	python3: boolean;
}

function searchDirs(): string[] {
	const binDir = path.join(getAgentDir(), "bin");
	const envPath = (process.env.PATH ?? "").split(path.delimiter).filter(Boolean);
	return envPath.includes(binDir) ? envPath : [binDir, ...envPath];
}

export function hasCommand(name: string, dirs: readonly string[] = searchDirs()): boolean {
	for (const dir of dirs) {
		const candidate = path.join(dir, name);
		try {
			if (!statSync(candidate).isFile()) continue;
			accessSync(candidate, constants.X_OK);
			return true;
		} catch {}
	}
	return false;
}

function detectCliTools(): CliTools {
	const dirs = searchDirs();
	return {
		rg: hasCommand("rg", dirs),
		fd: hasCommand("fd", dirs),
		jq: hasCommand("jq", dirs),
		git: hasCommand("git", dirs),
		bun: hasCommand("bun", dirs),
		node: hasCommand("node", dirs),
		uv: hasCommand("uv", dirs),
		python3: hasCommand("python3", dirs),
	};
}

function bashSnippet(tools: CliTools): string {
	const examples = [
		tools.rg ? "rg" : "grep",
		tools.fd ? "fd" : "find",
		...(tools.jq ? ["jq"] : []),
		...(tools.git ? ["git"] : []),
		"etc.",
	];
	return `Execute bash commands in the cwd, fresh each call (${examples.join(", ")})`;
}

function searchLine(tools: CliTools): string {
	if (tools.rg && tools.fd) return "- Search: `rg` for content, `fd` for filenames, not grep or find.";
	if (tools.rg) return "- Search: `rg` for content (not grep), `find` for filenames.";
	if (tools.fd) return "- Search: `grep` for content, `fd` for filenames (not find).";
	return "- Search: `grep` for content, `find` for filenames.";
}

function jsonLine(tools: CliTools): string {
	return tools.jq
		? "- JSON: `jq` for files and command output, `JSON.parse` for tool results."
		: "- JSON: `JSON.parse` in codemode for files and tool results.";
}

function scriptsLine(tools: CliTools): string {
	const runtimes = ["codemode JS for tool results"];
	const exts: string[] = [];
	if (tools.bun) {
		runtimes.push("`bun` by default");
		exts.push("ts");
	} else if (tools.node) {
		runtimes.push("`node` for JS");
		exts.push("js");
	}
	if (tools.uv) {
		runtimes.push("`uv run` Python (`--no-project --with <pkg>` standalone, `--no-sync` in Python repos) for Python libs/imports");
		exts.push("py");
	} else if (tools.python3) {
		runtimes.push("`python3` for Python libs/imports");
		exts.push("py");
	}
	const tempPath = exts.length > 1
		? `/tmp/*.{${exts.join(",")}}`
		: exts.length === 1
			? `/tmp/*.${exts[0]}`
			: "/tmp/";
	return `- One-off scripts only when a language or library is needed: ${runtimes.join(", ")}. Keep inline scripts under ~10 lines; write longer ones to \`${tempPath}\` and run.`;
}

function toolRoutingBlock(tools: CliTools): string {
	return [
		"Minimize tool turns and returned output.",
		"- One quick call whose full output you need: call directly.",
		"- Batch independent lookups, dependent steps, MCP/web calls, and edits with checks in `codemode`. Calls in one message run in parallel; chain dependent steps inside the script. Before calling an unfamiliar MCP or deferred tool, call `await describeTool(name)` for exact parameter names instead of guessing.",
		"- Bound returned results. Don't dump whole files, logs, or raw MCP/API payloads; in `codemode`, slice large reads with `offset`/`limit` and project or filter needed fields in JS before returning. Output over ~10k tokens (~3 source files) loses its middle.",
		searchLine(tools),
		"- Read files: `read` with offset/limit, not cat, head, tail, or sed -n. Batch reads with parallel `tools.read` calls in codemode.",
		jsonLine(tools),
		"- Patch existing files with `edit` (batch changes to one file in one call), not shell/Python patches or read-transform-write scripts.",
		"- Use `write` for new files or deliberate complete rewrites, not patches or heredocs.",
		scriptsLine(tools),
		"- Checks: log each check to a file and save `$?` before filtering. Commit or push only after checks pass. In codemode, check Bash `exit_code`, not just `output`.",
		"- Waiting: keep short prerequisite waits bounded in one command. Don't sleep across turns. Codemode has no timers.",
	].join("\n");
}

const BACKGROUND = "- Long waits: use `background_job` for CI watches (`gh pr checks --watch`, `gh run watch`), polling loops, or detached work instead of blocking in Bash.";

// With `"toolExposure": "deferred"` and `"toolActivation": "none"` in web-search.json, pi-web-access
// hides its schemas (~1k tokens) from direct tools and codemode alike, so scripts need this pointer.
const WEB_TOOLS = ["web_search", "source_check", "fetch_content", "get_search_content"];

function webToolsBullet(registered: Set<string>): string | undefined {
	const available = WEB_TOOLS.filter((name) => registered.has(name));
	if (available.length === 0) return undefined;
	return `- Web tools (deferred, codemode only): ${available.map((name) => `\`tools.${name}()\``).join(", ")} for web research, docs, URLs, GitHub repos, PDFs, and videos. \`web_search\` resolves to \`{ responseId, fetchId, queries: [{ query, answer, error, results: [{ title, url, snippet }] }] }\`; \`fetch_content\` resolves to \`{ responseId, urls: [{ url, title, content, error }] }\` (full \`content\`). Call \`await describeTool(name)\` for exact parameters.`;
}

export default function (pi: ExtensionAPI) {
	// Snapshot installed CLIs once per session so the system prompt stays cache-stable.
	let cliTools: CliTools | undefined;
	pi.on("before_agent_start", (event) => {
		cliTools ??= detectCliTools();
		const options = event.systemPromptOptions;
		if (options.toolSnippets.bash) options.toolSnippets.bash = bashSnippet(cliTools);
		const active = pi.getActiveTools();
		// The list routes work through codemode, so it only applies while codemode is available.
		if (!active.includes("codemode")) return;
		const web = webToolsBullet(
			new Set(pi.getAllTools().filter((tool) => tool.exposure === "deferred").map((tool) => tool.name)),
		);
		const lines = [toolRoutingBlock(cliTools), ...(active.includes("background_job") ? [BACKGROUND] : []), ...(web ? [web] : [])];
		const existing = options.sections.tool_routing;
		options.sections.tool_routing = existing ? `${lines.join("\n")}\n${existing}` : lines.join("\n");
		// The list covers these built-in routing rules.
		options.toolGuidelines.read = (options.toolGuidelines.read ?? []).filter(
			(rule) => !rule.startsWith("Use read to examine files"),
		);
		options.toolGuidelines.edit = (options.toolGuidelines.edit ?? []).filter(
			(rule) => !rule.startsWith("Use edit for targeted changes"),
		);
		options.toolGuidelines.write = (options.toolGuidelines.write ?? []).filter(
			(rule) => !rule.startsWith("Use write only for"),
		);
		options.toolGuidelines.codemode = (options.toolGuidelines.codemode ?? []).filter(
			(rule) => !rule.startsWith("Use codemode to batch"),
		);
	});
}
