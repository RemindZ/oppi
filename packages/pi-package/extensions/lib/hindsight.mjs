// Pi and the management CLI use the same Rust adapter as the native shell.
// This process only handles memory. It never writes to the conversation store.
import { execFile, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { isAbsolute } from "node:path";
import { createInterface } from "node:readline";

export function memoryBackend(env = process.env) {
  switch ((env.OPPI_MEMORY_BACKEND || "").trim().toLowerCase()) {
    case "node": case "node-typescript": case "typescript": return "node";
    case "": case "auto": case "hindsight": return "hindsight";
    default: return "unsupported";
  }
}

function endpoint(env) {
  return (env.OPPI_HINDSIGHT_URL?.trim() || "http://127.0.0.1:8888").replace(/\/+$/, "");
}

export function endpointLabel(env = process.env) {
  try {
    const url = new URL(endpoint(env));
    if (url.protocol === "https:" || url.protocol === "http:") return url.origin;
  } catch { /* Let the adapter report invalid URLs. */ }
  return "OPPI_HINDSIGHT_URL";
}

export function connectionId(env = process.env) {
  return createHash("sha256").update(endpoint(env)).digest("hex").slice(0, 32);
}

// The native shell owns validation, locking and recovery. No Docker or
// network actions are implemented a second time in the Pi extension.
export function manageHindsight(cwd, action, args, env = process.env) {
  const bin = env.OPPI_NATIVE_SHELL_BIN?.trim() || env.OPPI_SHELL_BIN?.trim();
  if (!bin || !isAbsolute(bin)) {
    throw new Error("Local Hindsight maintenance needs @oppiai/native or an absolute OPPI_SHELL_BIN path.");
  }
  if (!["start", "model", "update", "rollback"].includes(action)) throw new Error("Unknown Hindsight operation.");
  return new Promise((resolve, reject) => {
    execFile(bin, ["--" + action + "-hindsight", ...args], { cwd, env, windowsHide: true, encoding: "utf8" },
      (error, stdout, stderr) => {
        if (error) reject(new Error(stderr?.trim().replace(/^oppi-shell: /, "") || "Could not manage Hindsight. Check Docker Desktop and your OPPi version."));
        else resolve(stdout.trim());
      });
  });
}

export class HindsightSession {
  #cwd;
  #env;
  #child;
  #closed = Promise.resolve();
  #pending = new Map();
  #seq = 0;
  #thread;

  constructor(cwd, env = process.env) {
    this.#cwd = cwd;
    this.#env = { ...env, OPPI_MEMORY_BACKEND: "hindsight", OPPI_RUNTIME_STORE_DIR: "" };
  }

  #start() {
    const bin = this.#env.OPPI_NATIVE_SERVER_BIN?.trim() || this.#env.OPPI_SERVER_BIN?.trim();
    if (!bin || !isAbsolute(bin)) {
      throw new Error("Hindsight needs oppi-server. Install @oppiai/native or set OPPI_SERVER_BIN to its absolute path.");
    }
    const child = spawn(bin, ["--stdio"], {
      cwd: this.#cwd, env: this.#env, windowsHide: true, stdio: ["pipe", "pipe", "ignore"],
    });
    this.#child = child;
    this.#closed = new Promise(resolve => child.once("close", resolve));
    const failed = () => {
      if (this.#child === child) this.close("Lost contact with oppi-server. Check OPPI_SERVER_BIN or reinstall @oppiai/native.");
    };
    child.once("error", failed);
    child.once("close", failed);
    child.stdin.on("error", failed);
    const reader = createInterface({ input: child.stdout });
    reader.on("error", failed);
    reader.on("line", line => {
      if (this.#child !== child) return;
      let message;
      try { message = JSON.parse(line); } catch { return failed(); }
      const entry = this.#pending.get(message?.id);
      if (!entry) return;
      this.#pending.delete(message.id);
      clearTimeout(entry.timer);
      if (message.error) entry.reject(new Error(message.error.message || "Memory request failed."));
      else entry.resolve(message.result);
    });
    return this.#rpc("thread/start", { project: { id: "oppi-memory", cwd: this.#cwd } })
      .then(({ thread }) => thread.id);
  }

  #rpc(method, params) {
    return new Promise((resolve, reject) => {
      const id = ++this.#seq;
      const line = JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n";
      const timer = setTimeout(() => this.close("Hindsight timed out. Check /memory setup before retrying."), 30000);
      this.#pending.set(id, { resolve, reject, timer });
      this.#child.stdin.write(line);
    });
  }

  async run(operation, params = {}) {
    const thread = this.#thread ??= this.#start();
    const threadId = await thread;
    if (this.#thread !== thread || !threadId) throw new Error("Memory session closed.");
    const result = await this.#rpc("memory/backend/" + operation, { ...params, threadId });
    if (operation === "map" || operation === "extraction") return result;
    if (result?.backend !== "hindsight" || !result.normalized) {
      throw new Error("This oppi-server cannot use Hindsight. Update @oppiai/native.");
    }
    return result.normalized;
  }

  closed() {
    return this.#closed;
  }

  close(message = "Memory session closed.") {
    const child = this.#child;
    this.#child = this.#thread = undefined;
    for (const { reject, timer } of this.#pending.values()) {
      clearTimeout(timer);
      reject(new Error(message));
    }
    this.#pending.clear();
    if (!child) return this.#closed;
    child.stdin.end();
    if (child.exitCode === null && child.signalCode === null) {
      const timer = setTimeout(() => child.kill(), 1000).unref();
      child.once("close", () => clearTimeout(timer));
    }
    return this.#closed;
  }
}
