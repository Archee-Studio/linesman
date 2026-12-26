import { copyFileSync, existsSync, readdirSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";

const out = join(import.meta.dir, "..", "out", "dataset");
const version = readFileSync(join(import.meta.dir, "..", "VERSION"), "utf8").trim();
const manifest = JSON.parse(readFileSync(join(out, "MANIFEST.json"), "utf8")) as {
  linesman: string;
  tasks: { id: string; files: Record<string, string> }[];
};
if (manifest.linesman !== version) throw new Error(`the set was made by ${manifest.linesman}, not ${version}`);

copyFileSync(join(import.meta.dir, "card.md"), join(out, "README.md"));
copyFileSync(join(import.meta.dir, "BSD-3-Clause.txt"), join(out, "BSD-3-Clause.txt"));

const listed = new Set(manifest.tasks.flatMap(({ id, files }) => Object.keys(files).map((name) => join("tasks", id, name))));
const extra = ["MANIFEST.json", "CREDITS.md", "README.md", "BSD-3-Clause.txt"];
for (const name of extra) if (!existsSync(join(out, name))) throw new Error(`${name} is missing`);

const answers = /^(findings\.json|flat\.dxf|bends\.json|section\.dxf|design_manifest\.json|master_bom\.json|ga\.dxf|.*key.*)$/i;
const files = (readdirSync(out, { recursive: true, withFileTypes: true }) as import("node:fs").Dirent[])
  .filter((entry) => entry.isFile())
  .map((entry) => join(entry.parentPath, entry.name).slice(out.length + 1));
for (const file of files) {
  if (!listed.has(file) && !extra.includes(file)) throw new Error(`${file} does not belong in the set`);
  if (answers.test(basename(file))) throw new Error(`${file} looks like an answer or a key`);
}
console.log(`ok ${version}, ${manifest.tasks.length} jobs, ${files.length} files in ${out}`);
