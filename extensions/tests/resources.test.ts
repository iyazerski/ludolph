import { expect, test } from "bun:test";
import { join } from "node:path";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { resources, setPackageEnabled } from "../lib/resources.ts";

test("lists user skills and built-in extensions, and switches them as pi config does", async () => {
	const root = await mkdtemp(join("/tmp", "pi-resources-test-"));
	try {
		const agentDir = join(root, "agent");
		const skill = join(agentDir, "skills", "review", "SKILL.md");
		await mkdir(join(agentDir, "skills", "review"), { recursive: true });
		await writeFile(skill, "---\nname: review\ndescription: Review code.\n---\nReview.\n");
		await writeFile(join(agentDir, "settings.json"), "{}");

		const listed = await resources(agentDir, root);
		expect(listed.find(r => r.path === skill)).toMatchObject({ kind: "skills", name: "review", package: false, enabled: true });
		expect(listed.filter(r => r.group === "Built-in").map(r => r.name)).toEqual(["mcp", "llama.cpp", "codemode", "tool-search"]);

		const off = await resources(agentDir, root, { kind: "skills", path: skill, enabled: false });
		expect(off.find(r => r.path === skill)?.enabled).toBe(false);
		const mcpOff = await resources(agentDir, root, { kind: "extensions", path: "builtin:mcp", enabled: false });
		expect(mcpOff.find(r => r.path === "builtin:mcp")?.enabled).toBe(false);
		const saved = JSON.parse(await readFile(join(agentDir, "settings.json"), "utf8"));
		expect(saved.skills).toEqual(["-skills/review/SKILL.md"]);
		expect(saved.extensions).toEqual(["-builtin:mcp"]);

		const on = await resources(agentDir, root, { kind: "skills", path: skill, enabled: true });
		expect(on.find(r => r.path === skill)?.enabled).toBe(true);
		await expect(resources(agentDir, root, { kind: "skills", path: "/nope/SKILL.md", enabled: false })).rejects.toThrow();

		await writeFile(join(agentDir, "settings.json"), "{ not json");
		await expect(resources(agentDir, root, { kind: "skills", path: skill, enabled: false })).rejects.toThrow();
		expect(await readFile(join(agentDir, "settings.json"), "utf8")).toBe("{ not json");
	} finally {
		await rm(root, { recursive: true, force: true });
	}
});

test("enables and disables an installed npm package extension in pi's settings", async () => {
	const root = await mkdtemp(join("/tmp", "pi-web-access-resource-test-"));
	try {
		const agentDir = join(root, "agent");
		const pkgDir = join(agentDir, "npm", "node_modules", "pi-web-access");
		await mkdir(join(pkgDir, "dist"), { recursive: true });
		await writeFile(
			join(pkgDir, "package.json"),
			JSON.stringify({ name: "pi-web-access", version: "0.48.0", pi: { extensions: ["./dist"] } }),
		);
		await writeFile(join(pkgDir, "dist", "index.js"), "export default function() {}\n");
		await writeFile(join(agentDir, "settings.json"), JSON.stringify({ packages: ["npm:pi-web-access"] }));

		expect(await setPackageEnabled(agentDir, root, "pi-web-access", false)).toBe(true);
		const afterOff = await resources(agentDir, root);
		expect(afterOff.find(r => r.group === "npm:pi-web-access")).toMatchObject({ package: true, enabled: false });

		expect(await setPackageEnabled(agentDir, root, "pi-web-access", true)).toBe(true);
		const afterOn = await resources(agentDir, root);
		expect(afterOn.find(r => r.group === "npm:pi-web-access")?.enabled).toBe(true);

		expect(await setPackageEnabled(agentDir, root, "missing-pkg", false)).toBe(false);
	} finally {
		await rm(root, { recursive: true, force: true });
	}
});
