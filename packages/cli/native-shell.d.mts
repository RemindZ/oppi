export function nativeManifestIssue(directory: string, version: string, platform?: string, arch?: string): string | undefined;
export function cargoTargets(packageRoot: string, exe: string): string[];
export function nativeShellArgs(args: string[], server: string): string[];
export function shellSmokeError(stdout: string): string | undefined;
