import { type ExtensionAPI, isBashToolResult } from "@earendil-works/pi-coding-agent";
import { homedir } from "node:os";
import { resolve } from "node:path";

/**
 * Add a one-line hint to a tool result on runtime events that a static system prompt can't see:
 * failed edits, oversized unchanged edit context, truncated output, GitHub auth failures,
 * repeated single-read turns, same-turn read/edit races, and blocking foreground CI watches.
 *
 * Hints for calls made inside a codemode script are added to the script's result, since the script,
 * not the model, receives the nested result.
 */

export type HintKind = "unchanged" | "batch" | "parallel" | "recovery" | "output" | "truncated" | "github";

const HINTS: Record<HintKind, string> = {
	github: "This may be the wrong GitHub account. You may run `gh auth switch` and retry without asking.",
	unchanged: "This edit repeated unchanged lines in `oldText` and `newText`. Use one small `edits[]` entry per changed spot, with just enough context to be unique.",
	parallel: "Calls in one message run in parallel. Chain dependent steps in one codemode script.",
	batch: "Batch the next independent lookups in one codemode script.",
	recovery: "Reread the failed region. Retry `edit` with exact, unique, non-overlapping `oldText`; don't rewrite the whole file.",
	output: "Bound output in the command or script (filters, `head`, `rg -m`, or `read` `offset`/`limit`) before returning it.",
	truncated: "The middle of this output was cut. Read what you need from the full output file, not by rerunning. Project or filter fields in JS and return fewer whole files or raw payloads per script.",
};
const CI_WATCH_IN_BACKGROUND = "Watch CI or workflow runs with `background_job` (using `on_success`/`on_failure` hooks or `resume_chat`) instead of blocking in Bash.";

const HEREDOC = /(<<-?\s*(['"]?)(\w+)\2[^\n]*)\n[\s\S]*?\n[\t ]*\3[\t ]*(?=\n|$)/g;
const REMOTE = /\b(ssh|docker\s+(exec|run)|kubectl\s+exec|adb\s+shell)\b/;
const CI_WATCH = /(?:^|[;&|\n(])\s*(?:(?:\w+=\S*\s+)*)(?:timeout\s+(?:-[a-zA-Z]\s+\S+\s+|-\S+\s+)*\S+\s+)?gh\s+(?:run\s+watch|pr\s+checks\b[^;&|\n]*--watch)\b(?![^;&|\n]*(?:\s-h\b|--help\b))/;
const BATCH_AFTER_TURNS = 2;
const MAX_UNCHANGED_LINES = 12;
const HINT_COOLDOWN = 10;

function localPart(command: string): string {
	const stripped = command.replace(HEREDOC, "$1");
	const remote = stripped.search(REMOTE);
	return remote < 0 ? stripped : stripped.slice(0, remote);
}

function resolvePath(base: string, path: string): string {
	return resolve(base, path.replace(/^~(?=\/|$)/, homedir()));
}

export function watchesCi(command: string): boolean {
	return CI_WATCH.test(localPart(command));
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
	let readTurns = 0;
	let turn: "none" | "read" | "other" = "none";
	const turnCalls = new Map<string, string>();
	let results = 0;
	const shown = new Map<HintKind, { result: number; count: number }>();

	pi.on("agent_start", () => {
		nested.clear();
		readTurns = 0;
	});
	pi.on("turn_start", () => {
		turn = "none";
		turnCalls.clear();
	});
	pi.on("tool_call", (event, ctx) => {
		if (!event.parentToolCallId) turnCalls.set(event.toolCallId, event.toolName);
		if (event.toolName === "bash" && typeof event.input.command === "string"
			&& pi.getActiveTools().includes("background_job") && watchesCi(event.input.command)) {
			return { block: true, reason: CI_WATCH_IN_BACKGROUND };
		}
		if (event.toolName !== "read" || typeof event.input.path !== "string") return;
		const topCallId = event.parentToolCallId ?? event.toolCallId;
		const file = resolvePath(ctx.cwd, event.input.path.replace(/^@/, ""));
		const leaf = ctx.sessionManager.getLeafEntry();
		if (leaf?.type !== "message" || leaf.message.role !== "assistant") return;
		const producer = leaf.message.content.some((part) =>
			part.type === "toolCall" && part.id !== topCallId
			&& ["edit", "write"].includes(part.name) && typeof part.arguments.path === "string"
			&& resolvePath(ctx.cwd, part.arguments.path.replace(/^@/, "")) === file,
		);
		if (producer) return { block: true, reason: HINTS.parallel };
	});
	pi.on("turn_end", () => {
		if (turn === "read") readTurns++;
		else if (turn === "other") readTurns = 0;
	});

	pi.on("tool_result", (event) => {
		const hints = new Set<HintKind>();
		const command = event.toolName === "bash" && typeof event.input.command === "string" ? event.input.command : "";
		if (event.toolName === "edit") {
			if (event.isError) hints.add("recovery");
			for (const kind of editHints(event.input)) hints.add(kind);
		}
		const output = event.content.map((part) => part.type === "text" ? part.text : "").join("\n");
		const local = command ? localPart(command) : "";
		if (event.isError && /\bgh\s/.test(local) && !/\b(?:GH|GITHUB)_TOKEN=/.test(local)
			&& !/\b(?:event[- ]subscriptions|protected branch|admin access|fine-grained permission)\b/i.test(output)
			&& /HTTP (?:401|403|404)\b|Could not resolve to a Repository|Resource not accessible|Bad credentials|authentication failed|repository[^\n]*not found/i.test(output)) {
			hints.add("github");
		}
		if (isBashToolResult(event) && event.details?.truncation) hints.add("output");
		if (event.toolName === "codemode" && (Boolean((event.details as { fullOutputPath?: string } | undefined)?.fullOutputPath)
			|| event.content.some((part) => part.type === "text" && /^Warning: truncated output \(original token count:/m.test(part.text)))) {
			hints.add("truncated");
		}
		const hasSiblingNonRead = [...turnCalls].some(([id, name]) => id !== event.toolCallId && name !== "read");
		if (event.toolName === "read" && !event.parentToolCallId && event.isError && hasSiblingNonRead && output.includes("ENOENT")) {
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

		const singleRead = turnCalls.size <= 1 && event.toolName === "read";
		if (!singleRead) turn = "other";
		else if (turn === "none") {
			turn = "read";
			if (readTurns >= BATCH_AFTER_TURNS && pi.getActiveTools().includes("codemode")) {
				hints.add("batch");
				readTurns = 0;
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
