import { type ExtensionAPI, isBashToolResult } from "@earendil-works/pi-coding-agent";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { checkRisk, executable, heredocWrites, producesFile, shellCommands, shellEdits, TEMP_DIR, waitsInForeground, watchesCi } from "./shell.ts";

/**
 * Add a one-line hint to a tool result when the call drifts from tool-routing.ts's list.
 *
 * Rules in the system prompt alone didn't stop the habits: sessions still read files with sed -n and
 * edited them with Python scripts. A hint in the tool result lands right where the model decides its
 * next call, costs no extra turn (blocking the call would), and leaves the cached prompt alone.
 * Hints for calls made inside a codemode script are added to the script's result, since the script,
 * not the model, receives the nested result.
 */

export type HintKind = "edit" | "unchanged" | "write" | "read" | "sleep" | "background" | "batch" | "parallel" | "uv" | "checks" | "recovery" | "output" | "truncated" | "github" | "lspyx" | "gopls";

const HINTS: Record<HintKind, string> = {
	github: "This may be the wrong GitHub account. You may run `gh auth switch` and retry without asking.",
	edit: "Patch existing files with `edit` (`tools.edit` in codemode), not shell editors or read-transform-write scripts, which fail silently when the text doesn't match.",
	unchanged: "This edit repeated unchanged lines in `oldText` and `newText`. Use one small `edits[]` entry per changed spot, with just enough context to be unique.",
	write: "Create files with the `write` tool, not heredocs.",
	read: "Read files with the `read` tool (offset/limit), or parallel `tools.read` calls in codemode.",
	sleep: "Don't sleep across turns. Keep short prerequisite waits bounded in one command.",
	background: "Use `background_job` for long waits or detached work.",
	parallel: "Calls in one message run in parallel. Chain dependent steps in one codemode script.",
	batch: "Batch the next independent lookups in one codemode script.",
	checks: "A pipe filter hides the check's exit code. Log the check to a file, save `$?`, then filter the log.",
	recovery: "Reread the failed region. Retry `edit` with exact, unique, non-overlapping `oldText`; don't rewrite the whole file.",
	output: "Bound output in the command or script (filters, `head`, `rg -m`, or `read` `offset`/`limit`) before returning it.",
	truncated: "The middle of this output was cut. Read what you need from the full output file, not by rerunning. Project or filter fields in JS and return fewer whole files or raw payloads per script.",
	uv: "Use `uv run <tool>`, not venv activation or `.venv/bin/`. Each bash call starts fresh.",
	lspyx: "For Python symbols, call `tools.mcp__lspyx__explore` in codemode: `query` + `workspace` finds definitions, `file` outlines a file, and `file` + `line` + `column` lists usages. Keep `rg` for plain text.",
	gopls: "For Go symbols, use gopls in codemode: `tools.mcp__gopls__go_search` finds definitions, `go_symbol_references` lists usages, and `go_package_api` shows a package's API. Keep `rg` for plain text.",
};
const CHECKS_BEFORE_PUBLISH = "A failed check would not stop the commit or push in this command. Log each check to a file and save `$?`, then commit or push only after the checks pass, chained with `&&` or in a later call.";
const CI_WATCH_IN_BACKGROUND = "Watch CI or workflow runs with `background_job` (using `on_success`/`on_failure` hooks or `resume_chat`) instead of blocking in Bash.";

const RUNS_SCRIPT = /\b(python3?|bun\s+-e|node\s+-e)\b/;
const TEMP_SCRIPT_WRITE = /\b(?:Bun\.write|writeFileSync)\(\s*[fr]?["'`]\/(?:private\/)?tmp\/|\bopen\(\s*[fr]?["'`]\/(?:private\/)?tmp\/[^)]*\)(?:\.write\()?|\bPath\(\s*[fr]?["'`]\/(?:private\/)?tmp\/[^)]*\)\.write_text\(/g;
const WRITES_FROM_SCRIPT = /\bwrite_text\(|(?<!\bsys\.std(out|err))\.write\(|\bopen\([^)]*,\s*["'][wa]|writeFileSync|Bun\.write\(/;
const READS_FROM_SCRIPT = /\bread_text\(|\.read\(\)|readFileSync|Bun\.file\(/;
const CHANGES_TEXT = /\.replace\(|\.subn?\(|\.index\(/;
const USES_VENV = /(?:^|[\s;&|(])(?:(?:source|\.)\s+)?((?:[^\s;&|()'"]*\/)?)\.?venv\/bin\/\w/;
const LEADING_CD = /^\s*cd\s+([^\s;&|]+)\s*(?:&&|;)/;
const READS_FILE = /^(cat\s+(?!<<)[^\s|<>-]|head\s|sed\s+-n\s|nl\s)/;
const SED_SUBST = /^sed\s+-n\s+(?:-[eE]\s+)?["']?[^"'\s]*s([^\w\s]).*\1.*p/;
const HAS_GLOB = /[*?[]/;
const REMOTE = /\b(ssh|docker\s+(exec|run)|kubectl\s+exec|adb\s+shell)\b/;
const CONTROL_FLOW = /\b(while|until|for|then|else)\b/;
const LOOKUP_COMMANDS = new Set([
	"rg", "fd", "ls", "cat", "head", "tail", "sed", "nl", "wc", "jq", "tree", "pwd", "echo", "printf", "sort",
	"uniq", "cut", "tr", "awk", "file", "stat", "which", "command", "grep", "find", "du", "basename", "dirname",
	"readlink", "realpath", "cd", "true", "diff",
]);
// Text dumps, scratch clones, and dependency/stdlib caches aren't indexed by the session's language server.
const OUTSIDE_WORKSPACE = /(?:^|\s|["'(])(?:\/(?:tmp|private|opt\/homebrew)\b|[^\s"']*\/(?:pkg\/mod|site-packages|\.cargo|\.bun)\b)|(?:^|\s|["'(\/])(?:\.venv|node_modules)\b|\b(?:GOMODCACHE|GOROOT)\b|\.txt\b/;
const SPACE = String.raw`(?:\s|\\s)`;
const PYTHON_DEF = new RegExp(String.raw`\bdef${SPACE}`);
const PYTHON_DEFINITION = new RegExp(String.raw`\b(?:def|class)${SPACE}`);
const GO_DEFINITION = new RegExp(String.raw`\bfunc${SPACE}|\btype${SPACE}+\w+${SPACE}+(?:struct|interface)\b`);
const LOOKUP_GIT = /^git\s+(-C\s+\S+\s+)?(status|log|diff|show|blame|grep|ls-files|rev-parse|branch|remote)\b/;
const BATCH_AFTER_TURNS = 2;
// Edit turns take time in proportion to the text they stream. In past sessions, Gemini repeated at least
// this many unchanged lines in 45% of its edits and took 2.5x longer per edit than Opus, which did it in 4%.
const MAX_UNCHANGED_LINES = 12;
// Direct tool results to wait before repeating a hint: repeating it on every call adds noise, not habits.
const HINT_COOLDOWN = 10;

export function segments(command: string, pipes: boolean): string[] {
	return command
		.split(pipes ? /&&|\|\||[;\n|]/ : /&&|\|\||[;\n]/)
		.map((part) => part.trim().replace(/^(\w+=\S*\s+)+/, ""))
		.filter(Boolean);
}

function isLookup(command: string): boolean {
	const unredirected = command.replace(/\d?>&\d|\d?>\s*\/dev\/null/g, "");
	if (/>|<</.test(unredirected) || shellEdits(command) || RUNS_SCRIPT.test(command)) return false;
	return segments(unredirected, true).every(
		(part) => LOOKUP_COMMANDS.has(part.split(/\s/)[0]) || LOOKUP_GIT.test(part),
	);
}

function localPart(command: string): string {
	const remote = command.search(REMOTE);
	return remote < 0 ? command : command.slice(0, remote);
}

function resolvePath(base: string, path: string): string {
	return resolve(base, path.replace(/^~(?=\/|$)/, homedir()));
}

function inUvProject(dir: string): boolean {
	for (let current = dir; ; current = dirname(current)) {
		if (existsSync(join(current, "uv.lock"))) return true;
		if (dirname(current) === current) return false;
	}
}

export function usesVenvInUvProject(command: string, cwd: string): boolean {
	const local = localPart(command);
	const venv = USES_VENV.exec(local);
	if (!venv) return false;
	const cd = LEADING_CD.exec(local);
	const base = cd ? resolvePath(cwd, cd[1]) : cwd;
	return inUvProject(resolvePath(base, venv[1] || "."));
}

function stripTempScriptWrites(local: string): string {
	const tempVars = new Set<string>();
	for (const match of local.matchAll(/\b(\w+)\s*=\s*(?:Path\s*\(\s*)?[fr]?["'`]\/(?:private\/)?tmp\/|\bwith\s+open\(\s*[fr]?["'`]\/(?:private\/)?tmp\/[^)]*\)\s+as\s+(\w+)|\b(\w+)\s*=\s*open\(\s*[fr]?["'`]\/(?:private\/)?tmp\//g)) {
		tempVars.add(match[1] ?? match[2] ?? match[3]);
	}
	if (tempVars.size > 0) {
		const names = [...tempVars].join("|");
		for (const match of local.matchAll(new RegExp(String.raw`\bwith\s+open\(\s*(?:${names})\b[^)]*\)\s+as\s+(\w+)|\b(\w+)\s*=\s*(?:${names})\s*\/`, "g"))) {
			tempVars.add(match[1] ?? match[2]);
		}
	}
	let stripped = local.replace(TEMP_SCRIPT_WRITE, "");
	if (tempVars.size > 0) {
		const names = [...tempVars].join("|");
		stripped = stripped.replace(new RegExp(String.raw`\b(?:${names})\.(?:write|write_text)\(|\b(?:open|writeFileSync|Bun\.write)\(\s*(?:${names})\b`, "g"), "");
	}
	return stripped;
}

function rewritesFile(local: string): boolean {
	return RUNS_SCRIPT.test(local) && WRITES_FROM_SCRIPT.test(stripTempScriptWrites(local))
		&& READS_FROM_SCRIPT.test(local) && CHANGES_TEXT.test(local);
}

function readsIntoContext(part: string, inTemp: boolean): boolean {
	const cleaned = part.replace(/\d?>&\d|\d?>\s*\/dev\/null/g, "");
	if (/>/.test(cleaned)) return false;
	const [first, next] = cleaned.split("|").map((piece) => piece.trim());
	if (!READS_FILE.test(first) || SED_SUBST.test(first) || /\.log\b|\/(?:private\/)?tmp\/|\$\(/.test(first)) return false;
	if (!/^sed\s/.test(first) && HAS_GLOB.test(first)) return false;
	if (inTemp && !/(?:^|\s)(?:~\/|\/(?!private\/tmp\/|tmp\/))/.test(first)) return false;
	return next === undefined || /^(head|tail|sed|nl|cat)\b/.test(next);
}

export function commandHints(command: string): HintKind[] {
	const hints: HintKind[] = [];
	if (waitsInForeground(command)) hints.push("sleep");
	if (checkRisk(command)) hints.push("checks");
	const local = localPart(command);
	if (rewritesFile(local) || shellEdits(local)) hints.push("edit");
	else if (heredocWrites(local)) hints.push("write");
	// A read batched with other lookups in one call already saves turns, and agents kept batching after the hint.
	const parts = segments(local, false);
	if (!CONTROL_FLOW.test(local) && parts.filter((part) => !/^cd\s/.test(part)).length === 1) {
		let inTemp = false;
		for (const part of parts) {
			const cd = /^cd\s+([^\s;&|]+)/.exec(part);
			if (cd) inTemp = TEMP_DIR.test(cd[1].replace(/^["']|["']$/g, ""));
			else if (readsIntoContext(part, inTemp)) hints.push("read");
		}
	}
	return hints;
}

/**
 * Return the language server that answers a search for a Python or Go symbol's definition or usages.
 * `class` and whole-word searches count only when scoped to the language's files, since other
 * languages share them. `def` and Go's `func` or `type T struct` mark the language on their own.
 */
const SEARCH_VALUE_FLAGS = new Set(["-g", "--glob", "-t", "--type", "-T", "--type-not", "-A", "-B", "-C", "-m", "--max-count", "-f", "--file"]);

function searchPattern(args: string[]): string | undefined {
	let pattern: string | undefined;
	for (let index = 0; index < args.length; index++) {
		const arg = args[index];
		if (arg === "-e" || arg === "--regexp") { pattern = args[++index]; continue; }
		if (arg === "--") return args[index + 1];
		if (SEARCH_VALUE_FLAGS.has(arg)) { index++; continue; }
		if (arg.startsWith("-")) continue;
		return pattern ?? arg;
	}
	return pattern;
}

export function symbolLookup(command: string): "lspyx" | "gopls" | undefined {
	const local = localPart(command);
	if (OUTSIDE_WORKSPACE.test(local)) return undefined;
	let piped = false;
	for (const { words, operator } of shellCommands(local)) {
		const wasPiped = piped;
		piped = operator === "|" || operator === "|&";
		const [name = "", ...args] = executable(words);
		if (name === "cd" && args[0] && TEMP_DIR.test(args[0])) return undefined;
		if (wasPiped) continue;
		let searchArgs: string[] | undefined;
		if (name === "rg" || name === "grep") searchArgs = args;
		else if (name === "git") {
			const grepAt = args.findIndex((arg, index) => !arg.startsWith("-") && !["-C", "-c"].includes(args[index - 1]));
			if (grepAt >= 0 && args[grepAt] === "grep") searchArgs = args.slice(grepAt + 1);
		}
		if (!searchArgs) continue;
		const pattern = searchPattern(searchArgs);
		// Multi-term regex alternations don't map to a single language-server symbol query.
		if (!pattern || pattern.includes("|")) continue;
		const joined = searchArgs.join(" ");
		const python = /(?:^|\s)(?:-t\s*|--type[= ])py\b|\.py\b/.test(joined);
		const go = /(?:^|\s)(?:-t\s*|--type[= ])go\b|\.go\b/.test(joined);
		const dd = searchArgs.indexOf("--");
		const flagArgs = dd < 0 ? searchArgs : searchArgs.slice(0, dd);
		const word = flagArgs.some((arg) => /^-[a-zA-Z]*w[a-zA-Z]*$/.test(arg) || arg === "--word-regexp") || /\\b\w+\\b/.test(pattern);
		if (go ? GO_DEFINITION.test(pattern) || word : !python && GO_DEFINITION.test(pattern)) return "gopls";
		if (python ? PYTHON_DEFINITION.test(pattern) || word : PYTHON_DEF.test(pattern)) return "lspyx";
	}
}

export function codemodeHints(code: string): HintKind[] {
	const writeParts = code.split(/tools\.write\s*\(\s*\{/).slice(1);
	const hasNonTempWrite = /tools\.write\s*\(/.test(code) && (writeParts.length === 0
		|| writeParts.some((part) => !/^\s*path\s*:\s*["'`]\/(?:private\/)?tmp\//.test(part)));
	const reads = /tools\.read\s*\(|tools\.bash\s*\(\{\s*command:\s*[`"']cat\s/.test(code);
	return hasNonTempWrite && reads && /\.(replace(?:All)?|splice)\s*\(/.test(code) ? ["edit"] : [];
}

export function editHints(args: Record<string, unknown>): HintKind[] {
	const edits = Array.isArray(args.edits) ? args.edits as { oldText?: unknown; newText?: unknown }[] : [];
	return edits.some(({ oldText, newText }) => {
		if (typeof oldText !== "string" || typeof newText !== "string") return false;
		const added = new Map<string, number>();
		let newNonEmpty = 0;
		for (const line of newText.split("\n")) {
			if (!line.trim()) continue;
			newNonEmpty++;
			added.set(line, (added.get(line) ?? 0) + 1);
		}
		let oldNonEmpty = 0;
		let unchanged = 0;
		for (const line of oldText.split("\n")) {
			if (!line.trim()) continue;
			oldNonEmpty++;
			const count = added.get(line) ?? 0;
			if (count === 0) continue;
			added.set(line, count - 1);
			unchanged++;
		}
		const changed = (oldNonEmpty - unchanged) + (newNonEmpty - unchanged);
		return unchanged >= MAX_UNCHANGED_LINES && unchanged >= changed;
	}) ? ["unchanged"] : [];
}

function hintText(hints: Iterable<HintKind>): string {
	return [...hints].map((kind) => `Hint [${kind}]: ${HINTS[kind]}`).join("\n");
}

export default function (pi: ExtensionAPI) {
	const nested = new Map<string, Set<HintKind>>();
	const scriptedPatches = new Set<string>();
	let lookupTurns = 0;
	let turn: "none" | "lookup" | "other" = "none";
	const turnCalls = new Map<string, boolean>();
	let results = 0;
	const shown = new Map<HintKind, { result: number; count: number }>();

	pi.on("agent_start", () => {
		nested.clear();
		scriptedPatches.clear();
		lookupTurns = 0;
	});
	pi.on("turn_start", () => {
		turn = "none";
		turnCalls.clear();
	});
	pi.on("tool_call", (event, ctx) => {
		if (!event.parentToolCallId) {
			const mayProduce = event.toolName !== "read"
				&& !(event.toolName === "bash" && typeof event.input.command === "string" && isLookup(event.input.command));
			turnCalls.set(event.toolCallId, mayProduce);
		}
		if (event.toolName === "codemode" && typeof event.input.code === "string" && codemodeHints(event.input.code).includes("edit")) scriptedPatches.add(event.toolCallId);
		if (event.toolName === "write" && event.parentToolCallId && scriptedPatches.has(event.parentToolCallId)
			&& typeof event.input.path === "string") {
			const raw = event.input.path.replace(/^@/, "");
			if (!TEMP_DIR.test(raw) && existsSync(resolvePath(ctx.cwd, raw)) && pi.getActiveTools().includes("edit")) return { block: true, reason: HINTS.edit };
		}
		if (event.toolName === "bash" && typeof event.input.command === "string") {
			const command = event.input.command;
			if (pi.getActiveTools().includes("edit") && (shellEdits(command) || rewritesFile(localPart(command)))) return { block: true, reason: HINTS.edit };
			if (checkRisk(command) === "publish") return { block: true, reason: CHECKS_BEFORE_PUBLISH };
			if (pi.getActiveTools().includes("background_job") && watchesCi(command)) return { block: true, reason: CI_WATCH_IN_BACKGROUND };
		}
		if (event.toolName !== "read" || typeof event.input.path !== "string") return;
		const topCallId = event.parentToolCallId ?? event.toolCallId;
		const file = resolvePath(ctx.cwd, event.input.path.replace(/^@/, ""));
		const leaf = ctx.sessionManager.getLeafEntry();
		if (leaf?.type !== "message" || leaf.message.role !== "assistant") return;
		const producer = leaf.message.content.some((part) => {
			if (part.type !== "toolCall" || part.id === topCallId) return false;
			if (["edit", "write"].includes(part.name) && typeof part.arguments.path === "string") {
				return resolvePath(ctx.cwd, part.arguments.path.replace(/^@/, "")) === file;
			}
			return part.name === "bash" && typeof part.arguments.command === "string" && producesFile(part.arguments.command, file, ctx.cwd);
		});
		if (producer) return { block: true, reason: HINTS.parallel };
	});
	pi.on("turn_end", () => {
		if (turn === "lookup") lookupTurns++;
		else if (turn === "other") lookupTurns = 0;
	});

	pi.on("tool_result", (event, ctx) => {
		scriptedPatches.delete(event.toolCallId);
		const hints = new Set<HintKind>();
		const command = event.toolName === "bash" && typeof event.input.command === "string" ? event.input.command : "";
		if (command) {
			for (const kind of commandHints(command)) hints.add(kind);
			if (pi.getActiveTools().includes("background_job") && hints.has("sleep")) {
				hints.delete("sleep");
				hints.add("background");
			}
		}
		const server = command ? symbolLookup(command) : undefined;
		// The server's tools are listed once it connects, well before most searches.
		if (server && pi.getAllTools().some((tool) => tool.name.startsWith(`mcp__${server}__`))) hints.add(server);
		if (event.toolName === "edit") {
			if (event.isError) hints.add("recovery");
			for (const kind of editHints(event.input)) hints.add(kind);
		}
		const output = event.content.map((part) => part.type === "text" ? part.text : "").join("\n");
		const local = localPart(command);
		if (event.isError && /\bgh\s/.test(local) && !/\b(?:GH|GITHUB)_TOKEN=/.test(local)
			&& !/\b(?:event[- ]subscriptions|protected branch|admin access|fine-grained permission)\b/i.test(output)
			&& /HTTP (?:401|403|404)\b|Could not resolve to a Repository|Resource not accessible|Bad credentials|authentication failed|repository[^\n]*not found/i.test(output)) hints.add("github");
		if (isBashToolResult(event) && event.details?.truncation) hints.add("output");
		if (event.toolName === "codemode" && (Boolean((event.details as { fullOutputPath?: string } | undefined)?.fullOutputPath)
			|| event.content.some((part) => part.type === "text" && /^Warning: truncated output \(original token count:/m.test(part.text)))) hints.add("truncated");
		if (command && usesVenvInUvProject(command, ctx.cwd)) hints.add("uv");
		const siblings = [...turnCalls].filter(([id, mayProduce]) => id !== event.toolCallId && mayProduce);
		if ((event.toolName === "read" || event.toolName === "codemode") && !event.parentToolCallId && event.isError && siblings.length > 0 && output.includes("ENOENT")) {
			hints.add("parallel");
		}

		if (event.parentToolCallId) {
			if (hints.size === 0) return;
			const pending = nested.get(event.parentToolCallId) ?? new Set<HintKind>();
			for (const kind of hints) pending.add(kind);
			nested.set(event.parentToolCallId, pending);
			return;
		}

		for (const kind of nested.get(event.toolCallId) ?? []) hints.add(kind);
		nested.delete(event.toolCallId);
		if (hints.has("truncated")) hints.delete("output");
		results++;

		const lookup = turnCalls.size <= 1 && (event.toolName === "read" || (command !== "" && isLookup(command)));
		if (!lookup) turn = "other";
		else if (turn === "none") {
			turn = "lookup";
			if (lookupTurns >= BATCH_AFTER_TURNS && pi.getActiveTools().includes("codemode")) {
				hints.add("batch");
				lookupTurns = 0;
			}
		}

		for (const kind of hints) {
			const last = shown.get(kind);
			const cooldown = HINT_COOLDOWN * 2 ** Math.min((last?.count ?? 1) - 1, 3);
			if (last && results - last.result < cooldown && kind !== "recovery" && kind !== "truncated") hints.delete(kind);
			else shown.set(kind, { result: results, count: (last?.count ?? 0) + 1 });
		}
		if (hints.size === 0) return;
		return {
			content: [...event.content, { type: "text", text: hintText(hints) }],
			// Keep the machine-readable result, which replacing `content` alone would drop.
			structuredContent: event.structuredContent,
		};
	});
}
