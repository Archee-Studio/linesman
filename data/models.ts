import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const out = join(import.meta.dir, "..", "models");
const list = readFileSync(join(import.meta.dir, "models.json"), "utf8");
const sum = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex");

for (const { path, url, sha256 } of JSON.parse(list) as { path: string; url: string; sha256: string }[]) {
  const file = join(out, path);
  if (existsSync(file) && sum(readFileSync(file)) === sha256) continue;
  const reply = await fetch(url);
  if (!reply.ok) throw new Error(`${url} answered ${reply.status}`);
  const bytes = new Uint8Array(await reply.arrayBuffer());
  if (sum(bytes) !== sha256) throw new Error(`${path} is not the file we checked`);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, bytes);
}
writeFileSync(join(out, "PROVENANCE.json"), list);
console.log(`models are in ${out}`);
