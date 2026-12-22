import { build } from "esbuild";
import { copyFileSync } from "node:fs";

// Ship the management commands without installing Pi or looking up a CLI in
// the user's project. The explicit OPPI_CLI_BIN development override still works.
await build({
  entryPoints: { main: "src/main.ts", management: "../cli/src/main.ts" },
  bundle: true,
  format: "esm",
  platform: "node",
  target: "node20",
  outdir: "dist",
  external: ["@oppiai/natives"],
});
copyFileSync("../pi-package/extensions/lib/fast-rates.json", "dist/fast-rates.json");
