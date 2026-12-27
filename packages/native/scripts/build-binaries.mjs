#!/usr/bin/env node
import { chmodSync, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";
import { checkBinaries } from "./check-binaries.mjs";

const __dirname = dirname(fileURLToPath(import.meta.url));
const packageRoot = resolve(__dirname, "..");

function findRepoRoot(start) {
  let current = start;
  for (;;) {
    if (existsSync(join(current, "Cargo.toml")) && existsSync(join(current, "crates"))) return current;
    const parent = dirname(current);
    if (parent === current) throw new Error(`Could not find OPPi repo root from ${start}`);
    current = parent;
  }
}
function writeNotices(repoRoot, outDir) {
  const host = execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (.+)$/m)?.[1];
  if (!host) throw new Error("Cannot determine the Rust build target");
  const metadata = JSON.parse(execFileSync("cargo", [
    "metadata", "--locked", "--format-version", "1", "--filter-platform", host,
  ], { cwd: repoRoot, encoding: "utf8", maxBuffer: 16 * 1024 * 1024 }));
  const notices = [
    "OPPi third-party notices",
    "=== Pi model metadata (@earendil-works/pi-ai) ===",
    readFileSync(join(repoRoot, "crates/oppi-protocol/src/pi-providers.LICENSE"), "utf8").trim(),
    "=== Oh My Pi model metadata and provider adapters ===",
    readFileSync(join(repoRoot, "crates/oppi-protocol/src/omp-providers.LICENSE"), "utf8").trim(),
    "=== Pi Claude Code transport (Rust adaptation) ===",
    readFileSync(join(repoRoot, "crates/oppi-core/src/core_parts/bridge/pi-claude-code.LICENSE"), "utf8").trim(),
    "Rust workspace dependencies for " + host,
  ];
  for (const pkg of metadata.packages.filter(pkg => pkg.source)) {
    const dir = dirname(pkg.manifest_path);
    const files = readdirSync(dir, { withFileTypes: true })
      .filter(file => file.isFile() && /^(LICENSE|COPYING|NOTICE)/i.test(file.name))
      .map(file => file.name).sort();
    notices.push(`=== ${pkg.name} ${pkg.version} (${pkg.license}) ===`);
    // These two published crates omit the workspace license at Nugine/simd@d74c030d9dc4f3cae02146d1f497ff62726ef09a.
    if (!files.length && ["vsimd", "base64-simd"].includes(pkg.name) && pkg.version === "0.8.0"
        && pkg.repository === "https://github.com/Nugine/simd" && pkg.license === "MIT") {
      notices.push(readFileSync(join(repoRoot, "packages/native/scripts/nugine-simd.LICENSE"), "utf8").trim());
      continue;
    }
    if (!files.length) throw new Error(`No license text for ${pkg.name}@${pkg.version}`);
    for (const file of files) notices.push(file + "\n" + readFileSync(join(dir, file), "utf8").trim());
  }
  writeFileSync(join(outDir, "THIRD-PARTY-NOTICES.txt"), notices.join("\n\n") + "\n");
}


function executableName(name) {
  return process.platform === "win32" ? `${name}.exe` : name;
}

function copyBinary(repoRoot, outDir, name) {
  const exe = executableName(name);
  const source = resolve(repoRoot, process.env.CARGO_TARGET_DIR || "target", "release", exe);
  if (!existsSync(source)) throw new Error(`Missing ${source} after cargo build`);
  const destination = join(outDir, exe);
  copyFileSync(source, destination);
  try {
    chmodSync(destination, 0o755);
  } catch {
    // chmod is best-effort on Windows.
  }
  return destination;
}

const repoRoot = findRepoRoot(packageRoot);
const packageJson = JSON.parse(readFileSync(join(packageRoot, "package.json"), "utf8"));
const platformKey = `${process.platform}-${process.arch}`;
const outDir = join(packageRoot, "bin", platformKey);

if (process.env.OPPI_NATIVE_SKIP_CARGO_BUILD === "1") {
  checkBinaries(outDir, packageJson.version);
  console.log(`Verified existing OPPi native binaries in ${outDir}`);
  process.exit(0);
}

const buildEnv = { ...process.env };
if (process.platform === "win32") {
  // Avoid packaging the developer's user name in rustc's source locations.
  // Encoded flags preserve paths containing spaces without shell quoting.
  const flags = buildEnv.CARGO_ENCODED_RUSTFLAGS?.split("\x1f")
    ?? (buildEnv.RUSTFLAGS ?? buildEnv.CARGO_BUILD_RUSTFLAGS ?? "").split(/\s+/);
  for (const [source, replacement] of [
    [homedir(), "/build/home"],
    [buildEnv.CARGO_HOME, "/build/cargo"],
    [buildEnv.RUSTUP_HOME, "/build/rustup"],
    [repoRoot, "/build/oppi"],
  ]) {
    if (source) flags.push(`--remap-path-prefix=${resolve(source)}=${replacement}`);
  }
  buildEnv.CARGO_ENCODED_RUSTFLAGS = flags.filter(Boolean).join("\x1f");
}

function windowsVersionResource(name, version) {
  const numeric = version.split(/[-+]/, 1)[0].split(".").map(Number);
  if (!/^[0-9A-Za-z.+-]+$/.test(version) || numeric.length !== 3 ||
      numeric.some(n => !Number.isInteger(n) || n < 0 || n > 65535)) {
    throw new Error("Windows version fields require three 16-bit integers");
  }
  const sdk = join(process.env["ProgramFiles(x86)"], "Windows Kits", "10", "bin");
  const rc = readdirSync(sdk).sort((a, b) => b.localeCompare(a, "en", { numeric: true }))
    .map(dir => join(sdk, dir, "x64", "rc.exe")).find(existsSync);
  if (!rc) throw new Error("Install the Windows SDK with the x64 resource compiler (rc.exe)");
  const base = join(repoRoot, "target", name + "-" + version);
  const numbers = [...numeric, 0].join(",");
  mkdirSync(dirname(base), { recursive: true });
  writeFileSync(base + ".rc", `1 VERSIONINFO
FILEVERSION ${numbers}
PRODUCTVERSION ${numbers}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "OPPi contributors"
      VALUE "ProductName", "OPPi"
      VALUE "FileDescription", "${name === "oppi-shell" ? "OPPi terminal" : "OPPi local server"}"
      VALUE "FileVersion", "${version}"
      VALUE "ProductVersion", "${version}"
      VALUE "OriginalFilename", "${name}.exe"
      VALUE "InternalName", "${name}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
`);
  execFileSync(rc, ["/nologo", "/fo", base + ".res", base + ".rc"], { stdio: "inherit" });
  return base + ".res";
}

for (const name of ["oppi-server", "oppi-shell"]) {
  const args = ["rustc", "--locked", "--release", "--bin", name, "-p", name];
  if (process.platform === "win32") {
    args.push("--", "-C", "link-arg=" + windowsVersionResource(name, packageJson.version));
  }
  execFileSync("cargo", args, { cwd: repoRoot, stdio: "inherit", env: buildEnv });
}

mkdirSync(outDir, { recursive: true });
const server = copyBinary(repoRoot, outDir, "oppi-server");
const shell = copyBinary(repoRoot, outDir, "oppi-shell");
writeNotices(repoRoot, outDir);
writeFileSync(
  join(outDir, "manifest.json"),
  `${JSON.stringify(
    {
      packageName: packageJson.name,
      packageVersion: packageJson.version,
      platform: process.platform,
      arch: process.arch,
      binaries: [server, shell].map((path) => path.slice(outDir.length + 1)),
      builtAt: new Date().toISOString(),
    },
    null,
    2,
  )}\n`,
  "utf8",
);
checkBinaries(outDir, packageJson.version);
console.log(`Packaged OPPi native binaries in ${outDir}`);
