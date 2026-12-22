import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

const DEFAULT_CHANGELOG_URL = "https://github.com/RemindZ/oppi/blob/main/CHANGELOG.md";

export default function updateNoticeExtension(pi: ExtensionAPI) {
  let shown = false;
  pi.on("session_start", (_event, ctx) => {
    const latest = process.env.OPPI_UPDATE_LATEST_VERSION?.trim();
    if (shown || !latest || ctx.mode !== "tui") return;
    shown = true;
    const current = process.env.OPPI_UPDATE_CURRENT_VERSION?.trim();
    const changelog = process.env.OPPI_CHANGELOG_URL?.trim() || DEFAULT_CHANGELOG_URL;
    ctx.ui.notify(`OPPi ${latest} is available${current ? ` (installed ${current})` : ""}. Run oppi update.\n${changelog}`, "info");
  });
}
