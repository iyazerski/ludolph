import { expect, test } from "bun:test";
import { join } from "node:path";
import { writeFile } from "node:fs/promises";
import type { ExtensionAPI, ToolResultEvent } from "@earendil-works/pi-coding-agent";
import { Type } from "typebox";
import hints, { type HintKind } from "../lib/tool-hints.ts";
import { assistant, withTestSession } from "./helpers.ts";

test("hints account switching only for failed gh auth and access commands", async () => {
	const cases: [string, string, boolean, boolean][] = [
		["gh api repos/owner/repo", "gh: Not Found (HTTP 404)", true, true],
		["gh repo view owner/repo", "GraphQL: Could not resolve to a Repository with the name 'owner/repo'. (repository)", true, true],
		["gh api user", "gh: Bad credentials (HTTP 401)", true, true],
		["gh pr create", "GraphQL: Resource not accessible by integration (createPullRequest)", true, true],
		["gh api repos/owner/repo", "gh: Forbidden (HTTP 403)", true, true],
		["gh repo clone owner/repo", "remote: Repository not found.", true, true],
		["gh event listen --resource https://github.com/o/r/pull/1", "event subscriptions are in preview and not enabled for this account: HTTP 403", true, false],
		["gh api --method POST repos/o/r/branches/main/rename", "gh: Must have admin access to rename protected branches. (HTTP 403)", true, false],
		["gh api repos/o/r/actions/runners", "gh: You must have the repository runners fine-grained permission. (HTTP 403)", true, false],
		["GH_TOKEN=$T gh run rerun \"$run_id\" -R o/r", "HTTP 404: Not Found", true, false],
		["gh api user", "HTTP 500: Internal Server Error", true, false],
		["gh api user", "HTTP 404", false, false],
		["curl --fail https://example.com", "HTTP 403", true, false],
		["ssh host gh api user", "HTTP 401", true, false],
	];
	for (const [command, output, isError, expected] of cases) {
		await withTestSession([hints], async (session) => {
			const result = await session.extensionRunner.emitToolResult({ type: "tool_result", toolName: "bash", toolCallId: "call",
				input: { command }, content: [{ type: "text", text: output }], isError, details: undefined });
			expect(JSON.stringify(result?.content ?? []).includes("Hint [github]"), command + ": " + output).toBe(expected);
		});
	}
});

test("surfaces nested gh failures on the script result", async () => {
	await withTestSession([hints], async (session) => {
		const runner = session.extensionRunner;
		await runner.emitToolResult({ type: "tool_result", toolName: "bash", toolCallId: "script/1", parentToolCallId: "script",
			input: { command: "gh repo view owner/repo" }, content: [{ type: "text", text: "gh: Not Found (HTTP 404)" }], isError: true, details: undefined });
		const result = await runner.emitToolResult({ type: "tool_result", toolName: "codemode", toolCallId: "script",
			input: { code: "" }, content: [], isError: false, details: undefined });
		expect(JSON.stringify(result?.content)).toContain("You may run `gh auth switch` and retry without asking.");
	});
});

test("guards shell edits, inline patch scripts, and commits that a failed check wouldn't stop", async () => {
	await withTestSession([hints], async (session) => {
		const runner = session.extensionRunner;
		const cases: [string, boolean][] = [
			["sd -F old new file.rs", true],
			["cd repo\nsd 'old\\nvalue' new file.rs", true],
			["sed -i 's/old/new/' file", true],
			["sed -i '' 's/old/new/' /tmp/scratch.sql", false],
			["cd /tmp/work && sed -i '' 's/old/new/' scratch.sql", false],
			["perl -0pi -e 's/old/new/' src/lib.rs", true],
			["xargs -0 perl -pi -e 's/old/new/' < /tmp/files.txt", true],
			["sd -F old new", false],
			["sd -F old new /tmp/out.txt", false],
			["printf old | sd old new > /tmp/out", false],
			["sd -n 1 -F old new file", true],
			["python3 - <<'EOF'\np = 'a.rs'\ns = open(p).read()\nopen(p, 'w').write(s.replace('a', 'b'))\nEOF", true],
			["python3 - <<'EOF'\nwith open('/tmp/in.html') as i: s = i.read().replace('a', 'b')\nwith open(f'/tmp/out-{1}.txt', 'w') as f:\n  f.write(s)\nEOF", false],
			["python3 -c 'p = Path(\"/tmp/pr.md\"); t = p.read_text(); p.write_text(t.replace(\"a\", \"b\"))'", false],
			["bun -e 'Bun.write(\"/tmp/out.txt\", (await Bun.file(\"a.rs\").text()).replace(\"a\", \"b\"))'", false],
			["cat > /tmp/notes.sh <<'EOF'\nsed -i s/a/b/ file\nEOF", false],
			["cargo clippy 2>&1 | tail -2 && cargo test && git commit -qm fix", true],
			["set -o pipefail; cargo test 2>&1 | rg 'test result'; git commit -qm fix && git push", true],
			["set -o pipefail; set +o pipefail; uv run pytest | head && git -C repo push", true],
			["cargo test && gh pr merge 1", false],
			["uv run pytest && git add -A && prek run --files $(git diff --cached --name-only) && git commit -qm fix", false],
			["cargo test > t.log 2>&1; s=$?; tail t.log; [ \"$s\" -eq 0 ] && git commit -qm fix", false],
			["prek run --files a.ts > /tmp/p.log 2>&1; s=$?; [ \"$s\" -eq 0 ] || exit \"$s\"; git commit -qm fix", false],
			["prek run --files a.ts > /tmp/p.log 2>&1; s=$?; if [ \"$s\" -ne 0 ]; then tail /tmp/p.log; exit \"$s\"; fi; git commit -qm fix", false],
			["prek run --files a.ts > /tmp/p.log 2>&1; s=$?; if [ \"$s\" -eq 0 ]; then git commit -qm fix; fi", false],
			["prek run --files a.ts > /tmp/p.log 2>&1; s=$?; if [ \"$s\" -ne 0 ]; then echo failed; fi; git commit -qm fix", true],
			["uv run --no-sync ty check 2>&1 | head && git commit -qm fix", true],
			["bun --bun run typecheck 2>&1 | tail -3 && git commit -qm fix", true],
			["go test ./... 2>&1 | tail -5 && git commit -qm fix", true],
			["cargo test > t.log 2>&1; s=$?; tail t.log; [ \"$s\" -eq 0 ] && echo ok; git push", true],
			["cargo test || exit 1; git commit -qm fix", false],
			["cargo test | tail || exit 1; git commit -qm fix", true],
			["set -euo pipefail; bun run typecheck | tail -3; git commit -qm fix", false],
			["cargo clippy 2>&1 | rg error | head -20", false],
			["for i in 1 2; do cargo test | rg 'test result'; done", false],
			["cargo test > /tmp/check.log 2>&1; status=$?; head /tmp/check.log; exit $status", false],
			["printf 'sd -F old new file.rs'", false],
			["sd --preview -F old new file", false],
			["ssh host 'sed -i s/a/b/ file'", false],
		];
		for (const [command, blocked] of cases) {
			for (const parentToolCallId of [undefined, "script"]) {
				const result = await runner.emitToolCall({ type: "tool_call", toolName: "bash", toolCallId: "call", parentToolCallId, input: { command } });
				expect(result?.block ?? false, command).toBe(blocked);
			}
		}
	});
});

test("hints at foreground waits, hidden check status, file reads, and truncated output", async () => {
	const truncation = { content: "", truncated: true, truncatedBy: "lines", totalLines: 5000, totalBytes: 1, outputLines: 2000,
		outputBytes: 1, lastLinePartial: false, firstLineExceedsLimit: false, maxLines: 2000, maxBytes: 51200 } as const;
	const bash = (command: string, kind: HintKind, expected: boolean): [ToolResultEvent, HintKind, boolean] =>
		[{ type: "tool_result", toolName: "bash", toolCallId: "call", input: { command }, content: [], isError: false, details: undefined }, kind, expected];
	const body = Array.from({ length: 12 }, (_, index) => "\tstep" + index + "();").join("\n");
	const edit = (oldText: string, newText: string, expected: boolean): [ToolResultEvent, HintKind, boolean] =>
		[{ type: "tool_result", toolName: "edit", toolCallId: "call", input: { path: "a.ts", edits: [{ oldText, newText }] }, content: [], isError: false, details: undefined }, "unchanged", expected];
	const bigChange = Array.from({ length: 20 }, (_, index) => "\tnewStep" + index + "();").join("\n");
	const cases: [ToolResultEvent, HintKind, boolean][] = [
		edit("fn a() {\n" + body + "\n}", "fn b() {\n" + body + "\n}", true),
		edit("fn a() {\n" + body + "\n}", "fn b() {\n" + body.replace("step0", "first").replace("step1", "second") + "\n}", false),
		edit("fn a() {\n" + body + "\n}", "fn b() {\n" + body + "\n" + bigChange + "\n}", false),
		bash("sleep 60; wc -c out.txt", "sleep", true),
		bash("gh pr create --draft; sleep 20; gh run list", "sleep", false),
		bash("gh run watch 1 --exit-status", "sleep", true),
		bash("gh run watch --help | rg interval", "sleep", false),
		bash("(cargo test > t.log 2>&1; echo done) </dev/null >/dev/null 2>&1 & sleep 55; cat t.log", "sleep", true),
		bash("make dev > dev.log 2>&1; sleep 3; pgrep fettle", "sleep", false),
		bash("timeout 600 sh -c 'until [ -s out.txt ]; do sleep 10; done'", "sleep", false),
		bash("until [ -s out.txt ]; do sleep 10; done", "sleep", false),
		bash("( sleep 30; touch done ) >/dev/null 2>&1 &", "sleep", false),
		bash("cat > /tmp/w.sh <<'EOF'\ngh run watch 1\nEOF\nnohup sh /tmp/w.sh >/dev/null 2>&1 &", "sleep", false),
		bash("cargo test 2>&1 | tail -20", "checks", true),
		bash("sed -n 1,40p src/main.rs", "read", true),
		bash("sed -n 's/^version = \"\([^\"]*\)\"$/\\1/p' Cargo.toml | head -n 1", "read", false),
		bash("head -n 60 crates/relay/k8s/*", "read", false),
		bash("tail -n 12 fixtures.json", "read", false),
		bash("cat docs/design.md | wc -l", "read", false),
		bash("tail -5 target/dev.log", "read", false),
		bash("cat /tmp/t.code", "read", false),
		bash("cd /tmp/m3src && sed -n 1,20p Menu.kt", "read", false),
		bash("cd /tmp/m3src && cat ~/repo/README.md", "read", true),
		bash("cd ~/repo; sed -n 1,40p src/main.rs; rg -n foo src", "read", false),
		bash("head -c 1000 data/s.jsonl | sed '$d' > data/out.jsonl", "read", false),
		bash("head -1 $(readlink -f ~/.bun/bin/pi)", "read", false),
		bash("for n in a b; do cat > $n.xml <<EOF\n<x/>\nEOF\ndone", "write", false),
		bash("cat > /tmp/query.sql <<'EOF'\nSELECT 1\nEOF", "write", false),
		bash("tmpdir=$(mktemp -d)\ncat > \"$tmpdir/Cargo.toml\" <<'EOF'\n[package]\nEOF", "write", false),
		bash("cat > script.py <<'EOF'\nfor x in [1]:\n  print(x)\nEOF", "write", true),
		bash("timeout 1200 gh pr checks 1 --watch --interval 20", "sleep", true),
		[{ type: "tool_result", toolName: "bash", toolCallId: "call", input: { command: "cargo build" }, content: [], isError: false, details: { truncation } }, "output", true],
		[{ type: "tool_result", toolName: "codemode", toolCallId: "call", input: { code: "" }, content: [{ type: "text", text: "Script completed\nWall time 0.1 seconds\nOutput:\n\nWarning: truncated output (original token count: 9000)\n…" }], isError: false, details: undefined }, "truncated", true],
		[{ type: "tool_result", toolName: "read", toolCallId: "call", input: { path: "hints.ts" }, content: [{ type: "text", text: "Warning: truncated output" }], isError: false, details: undefined }, "output", false],
	];
	for (const [event, kind, expected] of cases) {
		await withTestSession([hints], async (session) => {
			const result = await session.extensionRunner.emitToolResult(event);
			expect(JSON.stringify(result?.content ?? []).includes(`Hint [${kind}]`), JSON.stringify(event.input)).toBe(expected);
		});
	}
});

test("hints at every cut codemode output and suppresses redundant output hint", async () => {
	const truncation = { content: "", truncated: true, truncatedBy: "lines", totalLines: 5000, totalBytes: 1, outputLines: 2000,
		outputBytes: 1, lastLinePartial: false, firstLineExceedsLimit: false, maxLines: 2000, maxBytes: 51200 } as const;
	await withTestSession([hints], async (session) => {
		for (const id of ["a", "b"]) {
			await session.extensionRunner.emitToolResult({ type: "tool_result", toolName: "bash", toolCallId: `${id}/1`, parentToolCallId: id,
				input: { command: "cargo build" }, content: [], isError: false, details: { truncation } });
			const result = await session.extensionRunner.emitToolResult({ type: "tool_result", toolName: "codemode", toolCallId: id, input: { code: "" },
				content: [{ type: "text", text: "Warning: truncated output (original token count: 14000)\n…" }], isError: false, details: undefined });
			const text = JSON.stringify(result?.content ?? []);
			expect(text, id).toContain("Hint [truncated]");
			expect(text, id).not.toContain("Hint [output]");
		}
	});
});

test("prefers the job tool over long foreground waits or CI watches, not local dev servers", async () => {
	const jobs = (pi: ExtensionAPI) => pi.registerTool({
		name: "background_job", label: "Background job", description: "",
		parameters: Type.Object({}), execute: async () => ({ content: [], details: undefined }),
	});
	const cases: [string, boolean][] = [
		["nohup /tmp/dev-server >/tmp/dev.log 2>&1 &", false],
		["sleep 45; echo done", true],
		["gh run watch 1 --exit-status", true],
		["bun dev > /tmp/dev.log 2>&1 & sleep 2; curl --fail http://localhost:3000", false],
	];
	for (const [command, expected] of cases) {
		await withTestSession([hints, jobs], async (session) => {
			const result = await session.extensionRunner.emitToolResult({
				type: "tool_result", toolName: "bash", toolCallId: "call",
				input: { command }, content: [], isError: false, details: undefined,
			});
			expect(JSON.stringify(result?.content ?? []).includes("Use `background_job`"), command).toBe(expected);
		});
	}
	await withTestSession([hints, jobs], async (session) => {
		const runner = session.extensionRunner;
		const callCases: [string, boolean][] = [
			["gh run watch 1 --exit-status", true],
			["timeout 1200 gh pr checks 1 --watch --interval 20", true],
			["gh run watch --help", false],
			["cat > /tmp/w.sh <<'EOF'\ngh run watch 1\nEOF", false],
			["ssh host 'gh run watch 1'", false],
		];
		for (const [command, blocked] of callCases) {
			const result = await runner.emitToolCall({ type: "tool_call", toolName: "bash", toolCallId: "call", input: { command } });
			expect(result?.block ?? false, command).toBe(blocked);
		}
	});
});

test("points symbol searches to the connected language server", async () => {
	const servers = (pi: ExtensionAPI) => {
		pi.registerTool({ name: "mcp__lspyx__explore", label: "explore", description: "",
			parameters: Type.Object({}), execute: async () => ({ content: [], details: undefined }) });
		pi.registerTool({ name: "mcp__gopls__go_search", label: "go_search", description: "",
			parameters: Type.Object({}), execute: async () => ({ content: [], details: undefined }) });
	};
	const cases: [string, "lspyx" | "gopls", boolean][] = [
		["rg -n 'def load_settings' src", "lspyx", true],
		["cd repo && rg -n '\\bUserRepo\\b' -t py", "lspyx", true],
		["rg -n 'class Settings' backend/config.py | head", "lspyx", true],
		["rg -n -- '-pwl\"' voice_spec/params.py", "lspyx", false],
		["rg -n 'def load' .venv/lib/python3.12/site-packages/pkg/a.py", "lspyx", false],
		["rg -n 'TODO' -t py", "lspyx", false],
		["rg -n 'class Settings' src", "lspyx", false],
		["cat dump | rg 'def load'", "lspyx", false],
		["rg -n 'def load' /tmp/site-packages.txt", "lspyx", false],
		["cd /tmp && rg -n 'def load' repo/a.py", "lspyx", false],
		["rg -n 'foo|def bar|baz' tests/fake.py", "lspyx", false],
		["rg -n 'func New' internal", "gopls", true],
		["rg -n 'func Margin' ~/go/pkg/mod/github.com/egoist/mygo@v0.10.0/ui/api.go", "gopls", false],
		["rg -n 'func Rename' $(go env GOROOT)/src/os/file.go", "gopls", false],
		["cd $(go env GOMODCACHE) && rg -n 'func NetConn' mod/a.go", "gopls", false],
		["rg -n 'func idleTimeout' /opt/homebrew/Cellar/go/1.27/libexec/src/net/http/server.go", "gopls", false],
	];
	for (const [command, kind, expected] of cases) {
		await withTestSession([hints, servers], async (session) => {
			const result = await session.extensionRunner.emitToolResult({ type: "tool_result", toolName: "bash", toolCallId: "call",
				input: { command }, content: [], isError: false, details: undefined });
			expect(JSON.stringify(result?.content ?? []).includes(`Hint [${kind}]`), command).toBe(expected);
		});
	}
	await withTestSession([hints], async (session) => {
		const result = await session.extensionRunner.emitToolResult({ type: "tool_result", toolName: "bash", toolCallId: "call",
			input: { command: "rg -n 'func New' internal" }, content: [], isError: false, details: undefined });
		expect(JSON.stringify(result?.content ?? [])).not.toContain("Hint [gopls]");
	});
});

test("blocks reads beside a producer and permits the next chained read", async () => {
	await withTestSession([hints], async (session, root) => {
		const runner = session.extensionRunner;
		const image = join(root, "screen.png");
		session.sessionManager.appendMessage(assistant([
			{ type: "toolCall", id: "move", name: "bash", arguments: { command: "mv screen.png " + root + "/" } },
			{ type: "toolCall", id: "read", name: "read", arguments: { path: image } },
		]));
		const event = { type: "tool_call", toolName: "read", toolCallId: "read", input: { path: image } } as const;
		expect((await runner.emitToolCall(event))?.block).toBe(true);
		// Local redirections on adb/ssh produce local files; nested codemode reads beside a sibling producer are blocked too.
		session.sessionManager.appendMessage(assistant([
			{ type: "toolCall", id: "shot", name: "bash", arguments: { command: "adb exec-out screencap -p > " + image } },
			{ type: "toolCall", id: "script", name: "codemode", arguments: { code: "tools.read({path: '" + image + "'})" } },
		]));
		expect((await runner.emitToolCall({ type: "tool_call", toolName: "read", toolCallId: "script/1", parentToolCallId: "script", input: { path: image } }))?.block).toBe(true);
		// Runtime ENOENT on codemode with a sibling producer emits Hint [parallel].
		await runner.emit({ type: "turn_start", turnIndex: 0, timestamp: 0 });
		await runner.emitToolCall({ type: "tool_call", toolName: "bash", toolCallId: "shot", input: { command: "/tmp/shot.sh" } });
		await runner.emitToolCall({ type: "tool_call", toolName: "codemode", toolCallId: "script", input: { code: "" } });
		const res = await runner.emitToolResult({
			type: "tool_result", toolName: "codemode", toolCallId: "script", input: { code: "" },
			content: [{ type: "text", text: "Error: ENOENT: no such file or directory" }], isError: true, details: undefined,
		});
		expect(JSON.stringify(res?.content ?? [])).toContain("Hint [parallel]");
		// Read-only sibling bash lookups do not trigger Hint [parallel] on ENOENT.
		await runner.emit({ type: "turn_start", turnIndex: 1, timestamp: 1 });
		await runner.emitToolCall({ type: "tool_call", toolName: "bash", toolCallId: "stat", input: { command: "git -C repo status && fd foo" } });
		await runner.emitToolCall({ type: "tool_call", toolName: "codemode", toolCallId: "script2", input: { code: "" } });
		const roRes = await runner.emitToolResult({
			type: "tool_result", toolName: "codemode", toolCallId: "script2", input: { code: "" },
			content: [{ type: "text", text: "Error: ENOENT: no such file or directory" }], isError: true, details: undefined,
		});
		expect(JSON.stringify(roRes?.content ?? [])).not.toContain("Hint [parallel]");
		session.sessionManager.appendMessage(assistant([{ type: "toolCall", id: "read", name: "read", arguments: { path: image } }]));
		expect(await runner.emitToolCall(event)).toBeUndefined();
	});
});

test("blocks scripted patches, aggregates recovery hints, and preserves structured output", async () => {
	await withTestSession([hints], async (session, root) => {
		const runner = session.extensionRunner;
		await writeFile(join(root, "file"), "old");
		const code = "const text = await tools.read({path: 'file'}); await tools.write({path: 'file', content: text.replace('old', 'new')});";
		await runner.emitToolCall({ type: "tool_call", toolName: "codemode", toolCallId: "script", input: { code } });
		const write = { type: "tool_call", toolName: "write", toolCallId: "script/2", parentToolCallId: "script", input: { path: "file", content: "new" } } as const;
		expect((await runner.emitToolCall(write))?.block).toBe(true);
		expect(await runner.emitToolCall({ ...write, input: { path: "new-file", content: "new" } })).toBeUndefined();
		expect(await runner.emitToolCall({ ...write, parentToolCallId: undefined })).toBeUndefined();
		await runner.emitToolResult({ type: "tool_result", toolName: "edit", toolCallId: "script/1", parentToolCallId: "script", input: { path: "file" }, content: [], details: undefined, isError: true });
		const result = await runner.emitToolResult({ type: "tool_result", toolName: "codemode", toolCallId: "script",
			input: { code },
			content: [], structuredContent: { ok: true }, isError: false, details: undefined });
		expect(result?.structuredContent).toEqual({ ok: true });
		expect(JSON.stringify(result?.content)).toContain("Hint [recovery]");
		expect(JSON.stringify(result?.content)).not.toContain("Hint [edit]");
		const scratch = "const path = '/tmp/scratch.ts'; const text = await tools.read({path: 'file'}); await tools.write({path, content: text.replace('old', 'new')});";
		await runner.emitToolCall({ type: "tool_call", toolName: "codemode", toolCallId: "scratch", input: { code: scratch } });
		expect(await runner.emitToolCall({ type: "tool_call", toolName: "write", toolCallId: "scratch/2", parentToolCallId: "scratch", input: { path: "/tmp/scratch.ts", content: "new" } })).toBeUndefined();
		const scratchRes = await runner.emitToolResult({ type: "tool_result", toolName: "codemode", toolCallId: "scratch",
			input: { code: scratch }, content: [], isError: false, details: undefined });
		expect(JSON.stringify(scratchRes?.content ?? [])).not.toContain("Hint [edit]");
	});
});

test("counts single read turns in lookup streaks for batch hints", async () => {
	const codemode = (pi: ExtensionAPI) => pi.registerTool({
		name: "codemode", label: "codemode", description: "",
		parameters: Type.Object({}), execute: async () => ({ content: [], details: undefined }),
	});
	await withTestSession([hints, codemode], async (session) => {
		const runner = session.extensionRunner;
		const endTurn = (turnIndex: number) => runner.emitBoundary(
			{ type: "turn_end", turnIndex, message: assistant([]), toolResults: [], messageEntryId: "m" + turnIndex, toolResultEntryIds: [], outcome: "completed" },
			() => ({ contextEntries: [], contextMessages: [], llmMessages: [], pendingMessages: [], canContinue: false }),
		);
		for (const [index, tool] of ["bash", "read", "read"].entries()) {
			await runner.emit({ type: "turn_start", turnIndex: index, timestamp: index });
			const input = tool === "bash" ? { command: "rg -n foo src" } : { path: "file" + index + ".ts" };
			await runner.emitToolCall({ type: "tool_call", toolName: tool, toolCallId: "c" + index, input });
			const res = await runner.emitToolResult({ type: "tool_result", toolName: tool, toolCallId: "c" + index, input, content: [], isError: false, details: undefined });
			await endTurn(index);
			expect(JSON.stringify(res?.content ?? []).includes("Hint [batch]"), "turn " + index).toBe(index === 2);
		}
		// Parallel reads in one turn are already batched and reset the streak.
		for (let index = 3; index < 6; index++) {
			await runner.emit({ type: "turn_start", turnIndex: index, timestamp: index });
			await runner.emitToolCall({ type: "tool_call", toolName: "read", toolCallId: "a" + index, input: { path: "a.ts" } });
			await runner.emitToolCall({ type: "tool_call", toolName: "read", toolCallId: "b" + index, input: { path: "b.ts" } });
			const res = await runner.emitToolResult({ type: "tool_result", toolName: "read", toolCallId: "a" + index, input: { path: "a.ts" }, content: [], isError: false, details: undefined });
			await endTurn(index);
			expect(JSON.stringify(res?.content ?? []).includes("Hint [batch]"), "parallel " + index).toBe(false);
		}
	});
});
