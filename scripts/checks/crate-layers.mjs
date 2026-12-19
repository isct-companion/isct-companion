// Checks the layering of Core's crates (slotledger `9ghrzq`, `ygjage`):
// which of our crates each may depend on, which outside crates a layer must
// not carry, and that the pure rules read no clock, file, thread or socket.
// Cargo refuses a cycle by itself; a wrong direction it accepts, hence this.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");

// Our crates each layer may name. A crate missing here is not layered yet.
const allowed = {
  "app-domain": ["adpt-isct"],
  "app-runtime": ["app-domain"],
  "app-local": ["app-domain", "app-runtime"],
  "app-school": ["app-domain", "app-runtime", "adpt-isct", "adpt-printer", "vpn-protocol"],
  "app-cloud": ["app-domain", "app-runtime"],
  "app-background": ["app-domain", "app-runtime", "app-local", "app-school", "app-cloud", "adpt-isct"],
};

// Outside crates a layer must not carry: they are how it would do the IO
// that belongs to another layer.
const refused = {
  "app-domain": ["tokio", "tokio-util", "rusqlite", "reqwest", "rustls", "keyring"],
  "app-runtime": ["rusqlite"],
  "app-local": ["reqwest", "rustls"],
  "app-school": ["rusqlite"],
  "app-cloud": ["rusqlite"],
};

// `app-runtime` is the one way out to the world, HTTP included, and the
// store depends on it for the clock and durable files. The compiler cannot
// keep the store off its HTTP client, so this does.
const storeMayNotName = /\bapp_runtime::http\b/;

// What the pure rules may not call. Types such as `Instant` may pass through
// as arguments; only reading the world is refused.
const impure = [
  /\bInstant::now\b/,
  /\bSystemTime::now\b/,
  /\b(?:Utc|Local)::now\b/,
  /\bstd::(?:fs|thread|net|process|env)\b/,
];

const metadata = JSON.parse(
  execFileSync("cargo", ["metadata", "--format-version", "1", "--no-deps", "--locked"], {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  }),
);
const ours = new Set(metadata.packages.map((p) => p.name));
const problems = [];

for (const pkg of metadata.packages) {
  const layer = allowed[pkg.name];
  if (!layer) continue;
  for (const dep of pkg.dependencies) {
    // A build script runs on the host and is not part of the layer.
    if (dep.kind === "build") continue;
    if (ours.has(dep.name) && !layer.includes(dep.name)) {
      problems.push(`${pkg.name} depends on ${dep.name}; it may name only: ${layer.join(", ") || "none of ours"}`);
    }
    if (refused[pkg.name]?.includes(dep.name)) {
      problems.push(`${pkg.name} carries ${dep.name}, which belongs to another layer`);
    }
  }
}

function sources(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    // Tests may read fixtures and the clock.
    if (entry.isDirectory()) return entry.name === "tests" ? [] : sources(path);
    return entry.name.endsWith(".rs") ? [path] : [];
  });
}

for (const file of sources(join(root, "crates/app-domain/src"))) {
  readFileSync(file, "utf8")
    .split("\n")
    .forEach((line, index) => {
      if (line.trimStart().startsWith("//")) return;
      const hit = impure.find((pattern) => pattern.test(line));
      if (hit) problems.push(`${relative(root, file)}:${index + 1} reads the world (${hit.source}); pass the value in`);
    });
}

if (ours.has("app-local")) {
  for (const file of sources(join(root, "crates/app-local/src"))) {
    readFileSync(file, "utf8")
      .split("\n")
      .forEach((line, index) => {
        if (line.trimStart().startsWith("//")) return;
        if (storeMayNotName.test(line)) problems.push(`${relative(root, file)}:${index + 1} reaches the network from the store`);
      });
  }
}

if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`Crate layers hold (${Object.keys(allowed).filter((name) => ours.has(name)).join(", ")}).`);
