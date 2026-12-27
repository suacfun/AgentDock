import { createHash } from "node:crypto";
import { createReadStream, existsSync, readdirSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";

const inputs = process.argv.slice(2);
if (inputs.length === 0) {
  console.error("usage: node scripts/checksums.mjs <file-or-directory>...");
  process.exit(2);
}

function collect(target, found) {
  if (!existsSync(target)) return;
  const stats = statSync(target);
  if (stats.isDirectory()) {
    for (const entry of readdirSync(target).sort()) {
      collect(path.join(target, entry), found);
    }
  } else if (stats.isFile() && path.basename(target) !== "SHA256SUMS.txt") {
    found.push(target);
  }
}

function sha256(file) {
  return new Promise((resolve, reject) => {
    const hash = createHash("sha256");
    const stream = createReadStream(file);
    stream.on("error", reject);
    stream.on("data", (chunk) => hash.update(chunk));
    stream.on("end", () => resolve(hash.digest("hex")));
  });
}

const files = [];
for (const input of inputs) collect(input, files);
files.sort();

const lines = [];
for (const file of files) {
  const digest = await sha256(file);
  lines.push(`${digest}  ${file.replaceAll("\\", "/")}`);
}
writeFileSync("SHA256SUMS.txt", `${lines.join("\n")}\n`, "utf8");
console.log(`wrote SHA256SUMS.txt with ${lines.length} entries`);
