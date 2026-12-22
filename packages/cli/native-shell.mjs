import { existsSync, readFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";

export function nativeManifestIssue(directory, version, platform = process.platform, arch = process.arch) {
  const file = join(directory, "manifest.json");
  const binaries = ["oppi-server", "oppi-shell"].map(name => platform === "win32" ? name + ".exe" : name);
  try {
    const manifest = JSON.parse(readFileSync(file, "utf8"));
    if (manifest.packageName === "@oppiai/native" && manifest.packageVersion === version &&
        manifest.platform === platform && manifest.arch === arch &&
        Array.isArray(manifest.binaries) && binaries.every(name => manifest.binaries.includes(name) && existsSync(join(directory, name)))) return;
  } catch {
    // An unreadable manifest is as unusable as a mismatched release.
  }
  return `Invalid or incomplete native manifest at ${file}. Reinstall @oppiai/native@${version} for ${platform}-${arch}.`;
}

// Only the checkout containing the launcher may supply development binaries.
export function cargoTargets(packageRoot, exe) {
  const root = resolve(packageRoot, "..", "..");
  if (basename(dirname(packageRoot)) !== "packages" || !existsSync(join(root, "crates", "oppi-server", "Cargo.toml"))) return [];
  return ["debug", "release"].map(profile => join(root, "target", profile, exe));
}

export function nativeShellArgs(args, server) {
  const end = args.indexOf("--");
  const flags = end < 0 ? args : args.slice(0, end);
  return flags.some(arg => arg === "--server" || arg.startsWith("--server=")) ? args : ["--server", server, ...args];
}

export function shellSmokeError(stdout) {
  const answered = new Set();
  for (const line of stdout.split(/\r?\n/)) {
    if (!line.trim()) continue;
    let event;
    try {
      event = JSON.parse(line);
    } catch {
      return "oppi-shell returned invalid JSON";
    }
    const kind = event?.kind;
    if (!event?.turnId || !kind) continue;
    if (kind.type === "itemCompleted" && kind.item?.kind?.type === "assistantMessage" && typeof kind.item.kind.text === "string" && kind.item.kind.text.trim()) {
      answered.add(event.turnId);
    }
    if (kind.type === "turnCompleted" && answered.has(event.turnId)) return;
    if (kind.type === "turnAborted" || kind.type === "turnInterrupted") return "The smoke turn did not finish";
  }
  return "oppi-shell did not return a completed assistant reply";
}
