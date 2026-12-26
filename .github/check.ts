import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";

const root = join(import.meta.dir, "..");
const read = (path: string) => readFileSync(join(root, path), "utf8");
const allowed = new Set([
  ".gitattributes", ".github", ".gitignore", "AGENTS.md", "CHANGELOG.md", "Cargo.lock", "Cargo.toml", "LICENSE", "NOTICE",
  "README.md", "SECURITY.md", "THIRD-PARTY.md", "VERSION", "crates", "data", "docs", "justfile", "pyproject.toml",
  "rustfmt.toml",
]);
const problems: string[] = [];

const listed = Bun.spawnSync(["git", "ls-files", "--cached", "--others", "--exclude-standard"], { cwd: root });
if (listed.exitCode !== 0) throw new Error(listed.stderr.toString());
const files = listed.stdout.toString().trim().split("\n").filter((path) => existsSync(join(root, path)));

for (const name of new Set(files.map((path) => path.split("/")[0] ?? path))) {
  if (!allowed.has(name)) problems.push(`${name} does not belong at the root`);
}
for (const path of files) {
  if (/\.(dxf|dwg|step|stp|stl|key)$/i.test(path)) problems.push(`${path} is a drawing, a model or a key; none belong here`);
}

const version = read("VERSION").trim();
if (!/^\d+\.\d+\.\d+$/.test(version)) problems.push(`VERSION says ${version}, which is not a version`);
for (const path of ["Cargo.toml", "pyproject.toml"]) {
  const found = read(path).match(/^version = "(.+)"$/m)?.[1];
  if (found !== version) problems.push(`${path} says ${found}, but VERSION says ${version}`);
}
for (const [, name, found] of read("Cargo.lock").matchAll(/name = "(linesman-\w+)"\nversion = "(.+)"/g)) {
  if (found !== version) problems.push(`Cargo.lock has ${name} ${found}, but VERSION says ${version}`);
}
if (!read("CHANGELOG.md").includes(`\n## ${version}\n`)) problems.push(`CHANGELOG.md has nothing about ${version}`);

const crates = new Set(read("THIRD-PARTY.md").match(/crates\.io\/crates\/[\w-]+\/[^)]+/g));
for (const [, name, found] of read("Cargo.lock").matchAll(/name = "(.+)"\nversion = "(.+)"\nsource/g)) {
  if (!crates.has(`crates.io/crates/${name}/${found}`)) problems.push(`THIRD-PARTY.md lacks ${name} ${found}; run just licences`);
}

for (const path of files.filter((name) => /\.(rs|toml|ts)$/.test(name))) {
  const mark = path.endsWith(".toml") ? /^\s*#/m : /^\s*(\/\/|\/\*)/m;
  if (mark.test(read(path))) problems.push(`${path} has a comment; put the reason in docs`);
}

for (const path of files.filter((name) => name.endsWith(".md") && name !== "THIRD-PARTY.md")) {
  for (const [, link = ""] of read(path).matchAll(/(?:\]\(|(?:src|srcset|href)=")([^)"\s]+)/g)) {
    const target = link.split("#")[0] ?? "";
    if (!target || /^(https?|mailto):/.test(target)) continue;
    if (!existsSync(join(root, dirname(path), target))) problems.push(`${path} links to ${target}, which is missing`);
  }
}

if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`ok ${version}, ${files.length} files`);
