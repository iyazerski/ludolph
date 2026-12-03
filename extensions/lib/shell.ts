import { homedir } from "node:os";
import { basename, join, resolve } from "node:path";
import { parse } from "shell-quote";

export interface ShellCommand {
	words: string[];
	operator: string;
	background: boolean;
	loop: boolean;
}

const CONTROL = ["&&", "||", ";", ";;", "|", "|&", "&", "(", ")"];
// A heredoc body is data, not commands: keep only the line that starts it.
const HEREDOC = /(<<-?\s*(['"]?)(\w+)\2[^\n]*)\n[\s\S]*?\n[\t ]*\3[\t ]*(?=\n|$)/g;

export const TEMP_DIR = /^\/(?:private\/)?tmp(?:\/|$)/;

function isOp(token: unknown, op: string): boolean {
	return typeof token === "object" && token !== null && "op" in token && token.op === op;
}

function tempPathVars(command: string): Set<string> {
	const vars = new Set<string>();
	for (const match of command.matchAll(/\b(\w+)=\$\(\s*mktemp\b|\b(\w+)=["']?\/(?:private\/)?tmp(?:\/|["'\s;&|]|$)/g)) {
		vars.add(match[1] ?? match[2]);
	}
	return vars;
}

function isTempPath(target: string, dir: string, tempVars: Set<string>): boolean {
	const varMatch = /^\$\{?(\w+)\}?(?:\/|$)/.exec(target);
	if (varMatch && (tempVars.has(varMatch[1]) || /^(?:tmp|TMP|TMPDIR|tmpdir)\w*$/.test(varMatch[1]))) return true;
	return TEMP_DIR.test(resolve(dir, target.replace(/^~(?=\/|$)/, homedir())));
}

export function shellCommands(command: string): ShellCommand[] {
	const commands: ShellCommand[] = [];
	let words: string[] = [];
	const groups: number[] = [];
	// The first command of the group that just closed, while only redirections follow it.
	let closed: number | undefined;
	let redirectTarget = false;
	let loops = 0;
	const flush = (operator: string): void => {
		if (!words.length) return;
		if (["for", "while", "until"].includes(words[0])) loops++;
		commands.push({ words, operator, background: false, loop: loops > 0 });
		if (words[0] === "done" && loops > 0) loops--;
		words = [];
	};
	try {
		// shell-quote treats bare newlines as whitespace; semicolons also preserve quoted arguments.
		const source = command.replace(HEREDOC, "$1").replace(/\\\r?\n/g, "").replace(/\r?\n/g, ";");
		const tokens = parse(source, (key) => `$${key}`);
		for (let index = 0; index < tokens.length; index++) {
			const token = tokens[index];
			if (typeof token === "string" && token.endsWith("$") && isOp(tokens[index + 1], "(")) {
				// Keep `$(...)` command substitutions inside the enclosing command instead of splitting on `(`.
				let depth = 1;
				const inner: string[] = [];
				index += 2;
				while (index < tokens.length && depth > 0) {
					const part = tokens[index];
					if (isOp(part, "(")) depth++;
					else if (isOp(part, ")")) {
						if (--depth === 0) break;
					}
					inner.push(typeof part === "string" ? part : "op" in part ? (part.op === "glob" ? part.pattern : part.op) : "");
					index++;
				}
				if (!redirectTarget && !/^\d+$/.test(token)) closed = undefined;
				redirectTarget = false;
				words.push(`${token}(${inner.join(" ")})`);
				continue;
			}
			if (typeof token === "string" || ("op" in token && token.op === "glob")) {
				const word = typeof token === "string" ? token : token.pattern;
				if (!redirectTarget && !/^\d+$/.test(word)) closed = undefined;
				redirectTarget = false;
				words.push(word);
			} else if ("op" in token && CONTROL.includes(token.op)) {
				redirectTarget = false;
				if (token.op === "&" && closed !== undefined) {
					// `( ... ) >/dev/null 2>&1 &`: the redirections belong to the group.
					for (const started of commands.slice(closed)) started.background = true;
					words = [];
					closed = undefined;
					continue;
				}
				flush(token.op);
				closed = token.op === ")" ? groups.pop() : undefined;
				if (token.op === "(") groups.push(commands.length);
				if (token.op === "&") {
					// `&` starts the whole pipeline before it.
					for (let back = commands.length - 1; back >= 0; back--) {
						commands[back].background = true;
						if (!["|", "|&"].includes(commands[back - 1]?.operator ?? "")) break;
					}
				}
			} else if ("op" in token) {
				redirectTarget = true;
				words.push(token.op);
			}
		}
		flush("");
	} catch {
		// Incomplete shell syntax is not safe to classify as a command to block.
	}
	return commands;
}

const TIMEOUT_VALUE_FLAGS = new Set(["-k", "--kill-after", "-s", "--signal"]);
const XARGS_VALUE_FLAGS = new Set([
	"-E", "-I", "-J", "-L", "-n", "-P", "-R", "-S", "-s", "-d", "-a",
	"--arg-file", "--delimiter", "--eof", "--max-args", "--max-chars", "--max-lines", "--max-procs", "--replace", "--process-slot-var",
]);

export function executable(words: string[]): string[] {
	const start = words.findIndex((word) => !/^\w+=/.test(word) && !["if", "elif", "do", "then", "else", "!"].includes(word));
	if (start < 0) return [];
	const name = basename(words[start]);
	const args = words.slice(start + 1);
	if (name === "timeout") {
		let index = 0;
		while (index < args.length) {
			const arg = args[index];
			if (arg === "--") { index++; break; }
			if (TIMEOUT_VALUE_FLAGS.has(arg)) { index += 2; continue; }
			if (arg.startsWith("-")) { index++; continue; }
			break;
		}
		const wrapped = args.slice(index + 1);
		if (wrapped.length) return executable(wrapped);
	}
	if (name === "xargs") {
		let index = 0;
		while (index < args.length) {
			const arg = args[index];
			if (arg === "--") { index++; break; }
			if (XARGS_VALUE_FLAGS.has(arg)) { index += 2; continue; }
			if (arg.startsWith("-")) { index++; continue; }
			break;
		}
		const wrapped = args.slice(index);
		if (wrapped.length) return executable(wrapped);
	}
	return [name, ...args];
}

export function producesFile(command: string, file: string, cwd: string): boolean {
	const absolute = (value: string) => resolve(cwd, value.replace(/^~(?=\/|$)/, homedir()));
	for (const { words } of shellCommands(command)) {
		const [name, ...args] = executable(words);
		if (name === "cd" && args[0]) {
			cwd = absolute(args[0]);
			continue;
		}
		// Shell redirections happen locally even when the command itself is remote (e.g. adb exec-out > file).
		for (let index = 0; index < args.length - 1; index++) {
			if ((args[index] === ">" || args[index] === ">>") && absolute(args[index + 1]) === file) return true;
		}
		if (["ssh", "docker", "kubectl", "adb"].includes(name)) continue;
		for (let index = 0; index < args.length - 1; index++) {
			if (args[index] === "--out" && absolute(args[index + 1]) === file) return true;
		}
		if (["mv", "cp"].includes(name) && args.length >= 2) {
			const destination = args[args.length - 1];
			if (absolute(destination) === file) return true;
			if (destination.endsWith("/") && args.slice(0, -1).some((source) => absolute(join(destination, basename(source))) === file)) return true;
		}
	}
	return false;
}

const REDIRECT_OPS = new Set([">", ">>", "<", ">&", "<<", "<<-"]);

function sedTargets(args: string[]): string[] {
	let hasScriptFlag = false;
	const positional: string[] = [];
	for (let index = 0; index < args.length; index++) {
		const arg = args[index];
		if (REDIRECT_OPS.has(arg)) {
			if (/^\d+$/.test(positional.at(-1) ?? "")) positional.pop();
			index++;
		} else if (["-e", "-f", "--expression", "--file"].includes(arg)) {
			hasScriptFlag = true;
			index++;
		} else if (arg === "--") {
			positional.push(...args.slice(index + 1));
			break;
		} else if (/^-[a-zA-Z]*i$/.test(arg)) {
			// BSD `sed -i ''` passes an empty backup suffix as its next argument.
			if (args[index + 1] === "") index++;
		} else if (arg.startsWith("-")) {
			if (/^-[a-zA-Z]*[ef]/.test(arg) || arg.startsWith("--expression=") || arg.startsWith("--file=")) hasScriptFlag = true;
		} else {
			positional.push(arg);
		}
	}
	return hasScriptFlag ? positional : positional.slice(1);
}

function perlTargets(args: string[]): string[] {
	let hasScriptFlag = false;
	const positional: string[] = [];
	for (let index = 0; index < args.length; index++) {
		const arg = args[index];
		if (REDIRECT_OPS.has(arg)) {
			if (/^\d+$/.test(positional.at(-1) ?? "")) positional.pop();
			index++;
		} else if (["-e", "-E"].includes(arg)) {
			hasScriptFlag = true;
			index++;
		} else if (["-I", "-M", "-m", "-x"].includes(arg)) {
			index++;
		} else if (arg === "--") {
			positional.push(...args.slice(index + 1));
			break;
		} else if (arg.startsWith("-")) {
			if (/^-[0-9a-zA-Z]*[eE]/.test(arg)) hasScriptFlag = true;
		} else {
			positional.push(arg);
		}
	}
	return hasScriptFlag ? positional : positional.slice(1);
}

export function shellEdits(command: string): boolean {
	const tempVars = tempPathVars(command);
	let dir = "/__cwd__";
	for (const { words } of shellCommands(command)) {
		const [name, ...args] = executable(words);
		if (name === "cd" && args[0]) {
			dir = resolve(dir, args[0].replace(/^~(?=\/|$)/, homedir()));
			continue;
		}
		if (["ssh", "docker", "kubectl", "adb"].includes(name)) break;
		if (name === "sd" && !args.some((arg) => ["-h", "--help", "-V", "--version", "-p", "--preview"].includes(arg))) {
			const positional: string[] = [];
			for (let index = 0; index < args.length; index++) {
				if (REDIRECT_OPS.has(args[index])) {
					if (/^\d+$/.test(positional.at(-1) ?? "")) positional.pop();
					index++;
				} else if (["-n", "--max-replacements", "-f", "--flags"].includes(args[index])) index++;
				else if (args[index] === "--") { positional.push(...args.slice(index + 1)); break; }
				else if (!args[index].startsWith("-")) positional.push(args[index]);
			}
			const targets = positional.slice(2);
			if (targets.length > 0 && targets.some((target) => !isTempPath(target, dir, tempVars))) return true;
		}
		if (name === "sed" && args.some((arg) => /^-[a-zA-Z]*i/.test(arg) || arg.startsWith("--in-place"))) {
			const targets = sedTargets(args);
			if (targets.length === 0 ? !TEMP_DIR.test(dir) : targets.some((target) => !isTempPath(target, dir, tempVars))) return true;
		}
		if (name === "perl" && args.some((arg) => /^-[0-9a-zA-Z]*i/.test(arg))) {
			const targets = perlTargets(args);
			if (targets.length === 0 ? !TEMP_DIR.test(dir) : targets.some((target) => !isTempPath(target, dir, tempVars))) return true;
		}
	}
	return false;
}

export function heredocWrites(command: string): boolean {
	const tempVars = tempPathVars(command);
	let dir = "/__cwd__";
	for (const { words, loop } of shellCommands(command)) {
		const [name = "", ...args] = executable(words);
		if (name === "cd" && args[0]) {
			dir = resolve(dir, args[0].replace(/^~(?=\/|$)/, homedir()));
			continue;
		}
		if (loop || !["cat", "tee"].includes(name)) continue;
		if (!args.includes("<<") && !args.includes("<<-")) continue;
		const targets: string[] = [];
		for (let index = 0; index < args.length; index++) {
			const arg = args[index];
			if (arg === ">" || arg === ">>") {
				if (args[index + 1]) targets.push(args[++index]);
			} else if (REDIRECT_OPS.has(arg)) {
				index++;
			} else if (name === "tee" && !arg.startsWith("-")) {
				targets.push(arg);
			}
		}
		if (targets.some((target) => !target.startsWith("/dev/") && !isTempPath(target, dir, tempVars))) return true;
	}
	return false;
}

const PY_CHECKS = ["pytest", "mypy", "pyright", "ruff", "ty"];

function firstSubcommand(args: string[], valueFlags: string[] = []): string[] {
	for (let index = 0; index < args.length; index++) {
		const arg = args[index];
		if (arg === "--") return args.slice(index + 1);
		if (valueFlags.includes(arg)) { index++; continue; }
		if (arg.startsWith("-")) continue;
		return args.slice(index);
	}
	return [];
}

function isCheck(name: string, args: string[]): boolean {
	if (name === "cargo") return ["test", "check", "clippy", "build", "fmt"].includes(args[0]);
	if (name === "go") return ["test", "vet", "build"].includes(args[0]);
	if (["bun", "npm", "pnpm"].includes(name)) {
		const sub = firstSubcommand(args, ["--cwd", "-C"]);
		return sub[0] === "test" || (sub[0] === "run" && /^(test|check|typecheck|lint|build)(:|$)/.test(sub[1] ?? ""));
	}
	if (name === "prek") return args[0] === "run";
	if (PY_CHECKS.includes(name)) return true;
	return name === "uv" && args[0] === "run"
		&& PY_CHECKS.includes(firstSubcommand(args.slice(1), ["--with", "--extra", "--group", "--directory", "--python", "-p"])[0] ?? "");
}

function publishes(name: string, args: string[]): boolean {
	if (name === "gh") return args[0] === "pr" && ["create", "merge", "ready"].includes(args[1]);
	if (name !== "git") return false;
	const subcommand = args.find((arg, index) => !arg.startsWith("-") && !["-C", "-c"].includes(args[index - 1]));
	return subcommand === "commit" || subcommand === "push";
}

/**
 * Find checks whose failure a command could miss.
 *
 * `publish`: a later commit or push in the same command runs even when a check fails, because its
 * status is hidden by a pipe filter or a `;` separates them. `hidden`: a pipe filter hides a check's
 * status, but nothing depends on it.
 */
function testsStatus(name: string, args: string[], statuses: Set<string>): boolean {
	return ["[", "[[", "test"].includes(name) && args.some((arg) => statuses.has(arg.replace(/^\$\{?(\w+)\}?$/, "$1")));
}

export function checkRisk(command: string): "publish" | "hidden" | undefined {
	const capturesStatus = /\$\{?PIPESTATUS\b/.test(command);
	let pipefail = false, errexit = false, hidden = false;
	// Whether a failed check would not stop the current command: from an earlier list or this `&&` list.
	let carried = false, current = false, pending = false;
	let check = false, checkLast = false;
	// Variables that saved `$?`, and whether this list's later steps run only after testing one is 0.
	const statuses = new Set<string>();
	let cleared = false;
	// The state before a check ended with `||`, restored when what runs on failure is `exit`.
	let beforeOr: { current: boolean; pending: boolean } | undefined;
	// A saved-status test joined with `&&`/`||`; an immediate `exit` clears earlier failures.
	let statusExit = false;
	const ifStack: { guarded: boolean; branch: "cond" | "then" | "else"; exited: boolean }[] = [];
	for (const { words, operator } of shellCommands(command)) {
		const lead = words[0];
		const [name = "", ...args] = executable(words);
		for (const word of words) {
			const saved = /^(\w+)=\$\?$/.exec(word);
			if (saved) statuses.add(saved[1]);
		}
		if (beforeOr && name === "exit") ({ current, pending } = beforeOr);
		beforeOr = undefined;
		if (statusExit && name === "exit") carried = current = pending = false;
		statusExit = false;
		if (lead === "if") ifStack.push({ guarded: testsStatus(name, args, statuses), branch: "cond", exited: false });
		else if (lead === "then" && ifStack.length) ifStack[ifStack.length - 1].branch = "then";
		else if (lead === "elif" && ifStack.length) {
			ifStack[ifStack.length - 1] = { guarded: testsStatus(name, args, statuses), branch: "cond", exited: false };
		} else if (lead === "else" && ifStack.length) {
			ifStack[ifStack.length - 1].branch = "else";
		} else if (lead === "fi") {
			const frame = ifStack.pop();
			if (frame?.guarded && frame.exited) carried = current = pending = false;
		}
		const activeIf = ifStack.at(-1);
		if (activeIf?.guarded && activeIf.branch === "then" && name === "exit") activeIf.exited = true;
		if (testsStatus(name, args, statuses)) {
			if (operator === "&&") { cleared = true; statusExit = true; }
			else if (operator === "||") statusExit = true;
		}
		if (name === "set") {
			for (let index = 0; index < args.length; index++) {
				const flags = /^([-+])([a-zA-Z]*)$/.exec(args[index]);
				if (!flags) continue;
				const on = flags[1] === "-";
				if (flags[2].includes("e")) errexit = on;
				if (!flags[2].endsWith("o")) continue;
				const option = args[++index];
				if (option === "pipefail") pipefail = on;
				if (option === "errexit") errexit = on;
			}
		}
		const inGuardedIf = ifStack.some((frame) => frame.guarded && frame.branch !== "cond");
		if ((carried || current) && !cleared && !inGuardedIf && publishes(name, args)) return "publish";
		if (isCheck(name, args)) check = checkLast = true;
		else if (check) checkLast = false;
		if (operator === "|" || operator === "|&") continue;
		const endsList = operator !== "&&" && operator !== "||";
		if (check) {
			const visible = checkLast || pipefail || capturesStatus;
			if (visible && operator === "||") beforeOr = { current, pending };
			if (!visible) hidden = true;
			if (!visible || operator === "||") current = true;
			// `set -e` exits on a failed check only when it ends its `&&`/`||` list.
			if (!(visible && errexit && endsList)) pending = true;
		}
		check = checkLast = false;
		if (endsList) {
			carried ||= pending || current;
			current = pending = cleared = false;
		}
	}
	return hidden ? "hidden" : undefined;
}

const SECONDS: Record<string, number> = { "": 1, s: 1, m: 60, h: 3600, d: 86400 };

export function watchesCi(command: string): boolean {
	for (const { words, background } of shellCommands(command)) {
		if (background) continue;
		const [name, ...args] = executable(words);
		if (["ssh", "docker", "kubectl", "adb"].includes(name)) continue;
		if (name === "gh" && !args.includes("-h") && !args.includes("--help")
			&& ((args[0] === "run" && args[1] === "watch") || (args[0] === "pr" && args[1] === "checks" && args.includes("--watch")))) {
			return true;
		}
	}
	return false;
}

export function waitsInForeground(command: string): boolean {
	if (watchesCi(command)) return true;
	return shellCommands(command).some(({ words, background, loop }) => {
		if (background || loop) return false;
		const [name, ...args] = executable(words);
		const duration = name === "sleep" ? /^(\d+(?:\.\d+)?)([smhd]?)$/.exec(args[0] ?? "") : null;
		return duration !== null && Number(duration[1]) * SECONDS[duration[2]] >= 30;
	});
}
