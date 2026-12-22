type Env = Record<string, string | undefined>;
export function memoryBackend(env?: Env): "node" | "hindsight" | "unsupported";
export function endpointLabel(env?: Env): string;
export function connectionId(env?: Env): string;
export function manageHindsight(cwd: string, action: "start" | "model" | "update" | "rollback", args: string[], env?: Env): Promise<string>;
type Status = { projectId: string; memoryCount: number; pinnedCount: number; storePath?: string; backendVersion?: string };
type Note = { id: string; content: string; pinned: boolean; tags?: string[] };
type Operations = {
  extraction: { mode: string; message: string };
  status: Status;
  recall: { contextMarkdown?: string; omittedReason?: string; status: Status };
  remember: { record: Note; status: Status };
  list: { items: Note[]; status: Status };
  dashboard: { url: string };
  map: { nodes: { label?: string; content?: string }[]; edges: unknown[] };
  pin: { status: Status };
  forget: { status: Status };
  update: { status: Status };
};
export class HindsightSession {
  constructor(cwd: string, env?: Env);
  run<K extends keyof Operations>(operation: K, params?: Record<string, unknown>): Promise<Operations[K]>;
  closed(): Promise<void>;
  close(): Promise<void>;
}
