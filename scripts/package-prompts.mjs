import { copyFileSync, mkdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const catalog = JSON.parse(readFileSync(join(root, "systemprompts/manifest.json"), "utf8"));
const paths = ["systemprompts/main/oppi-feature-routing-system-append.md", "systemprompts/main/oppi-native-persistent.md"];
for (const variant of catalog.variants) {
  paths.push(...variant.runtimeSurfaces.map(file => join(variant.path, file)));
}
for (const path of paths) {
  const target = join(root, "packages/pi-package", path);
  mkdirSync(dirname(target), { recursive: true });
  copyFileSync(join(root, path), target);
}
