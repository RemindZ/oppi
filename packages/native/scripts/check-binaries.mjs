import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, parse } from "node:path";
import { nativeManifestIssue } from "@oppiai/cli/native-shell.mjs";

export function checkBinaries(directory, version) {
  const problem = nativeManifestIssue(directory, version);
  if (problem) throw new Error(problem);
  for (const name of ["oppi-server", "oppi-shell"]) {
    const path = join(directory, process.platform === "win32" ? name + ".exe" : name);
    // Even optimized executables can include file names from Rust panic sites.
    const home = homedir();
    if (process.platform === "win32" && home && home !== parse(home).root) {
      const bytes = readFileSync(path);
      for (const prefix of [home + "\\", home.replaceAll("\\", "/") + "/"]) {
        if (bytes.includes(prefix) || bytes.includes(Buffer.from(prefix, "utf16le"))) {
          throw new Error(`${name} contains the build user's profile path. Rebuild with build:binaries.`);
        }
      }
    }
    const result = spawnSync(path, ["--version"], { encoding: "utf8", timeout: 10000 });
    if (result.error) throw result.error;
    if (result.status !== 0 || result.stdout.trim().split(/\s+/).at(-1) !== version) {
      throw new Error(`${name} --version must report ${version}. Rebuild the native binaries.`);
    }
  }
}
