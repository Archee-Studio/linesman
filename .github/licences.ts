import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

type Crate = { name: string; version: string; license: string | null; manifest_path: string; source: string | null };

const root = join(import.meta.dir, "..");
const listed = Bun.spawnSync(["cargo", "metadata", "--format-version", "1", "--locked"], { cwd: root });
if (listed.exitCode !== 0) throw new Error(listed.stderr.toString());
const crates = (JSON.parse(listed.stdout.toString()).packages as Crate[])
  .filter(({ source }) => source)
  .sort((a, b) => a.name.localeCompare(b.name));

const texts = new Map<string, string[]>();
const rows = crates.map(({ name, version, license, manifest_path }) => {
  if (!license) throw new Error(`${name} has no licence`);
  const folder = dirname(manifest_path);
  const found = readdirSync(folder).filter((file) => /^(licen[cs]e|copying|notice|unlicense)/i.test(file)).sort();
  const files = found.filter((file) => /mit|mpl|bsd|unicode/i.test(file));
  for (const file of files.length > 0 ? files : found) {
    const path = join(folder, file);
    if (!existsSync(path)) continue;
    const text = readFileSync(path, "utf8").replace(/\r/g, "").replace(/[ \t]+$/gm, "").trim();
    texts.set(text, [...(texts.get(text) ?? []), name]);
  }
  return `| [${name}](https://crates.io/crates/${name}/${version}) | ${version} | ${license} |`;
});

const body = [...texts]
  .map(([text, names]) => `## ${[...new Set(names)].join(", ")}\n\n${"`".repeat(4)}text\n${text}\n${"`".repeat(4)}`)
  .join("\n\n");
const header = `linesman
Copyright 2026 Archee Studio

Licensed under the Apache License, Version 2.0.

The cut jobs are made from models by the Open Dynamic Robot Initiative. The models are not in this repository. data/models.json says where each one comes from, and data/BSD-3-Clause.txt holds their licence.

The command contains acadrust, licensed under the Mozilla Public License 2.0. Its source is at https://crates.io/crates/acadrust/0.6.9. The sections below list every crate in the command and its licence.

Sizes of fits, keys, ring grooves, screw holes and bearings follow published standards. The names ISO and DIN identify those standards. No standards body or supplier endorses this benchmark.`;

writeFileSync(
  join(root, "NOTICE"),
  `${header}\n\n# Crates in the command\n\n| Crate | Version | Licence |\n| --- | --- | --- |\n${rows.join("\n")}\n\n${body}\n`,
);
console.log(`${crates.length} crates, ${texts.size} licence texts`);
