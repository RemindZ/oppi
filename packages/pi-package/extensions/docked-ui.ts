import {
  ExtensionEditorComponent, ExtensionInputComponent, ExtensionSelectorComponent,
  InteractiveMode, type ExtensionAPI, type Theme,
} from "@earendil-works/pi-coding-agent";

const DOCK_WIDGET_KEY = "oppi.docked-command-panel";

type InteractiveModeLike = {
  ui: any;
  editor: any;
  editorContainer: any;
  keybindings: any;
  extensionWidgetsAbove: Map<string, any>;
  extensionSelector?: any;
  extensionInput?: any;
  extensionEditor?: any;
  hideExtensionSelector: () => void;
  hideExtensionInput: () => void;
  hideExtensionEditor: () => void;
  renderWidgets: () => void;
  showExtensionCustom: (factory: any, options?: any) => Promise<any>;
};

function removeDockedComponent(mode: InteractiveModeLike, dispose = true): void {
  const existing = mode.extensionWidgetsAbove?.get(DOCK_WIDGET_KEY);
  if (dispose) {
    try { existing?.dispose?.(); } catch { /* ignore */ }
  }
  mode.extensionWidgetsAbove?.delete(DOCK_WIDGET_KEY);
  mode.renderWidgets?.();
}

function showDockedComponent(mode: InteractiveModeLike, component: any): void {
  removeDockedComponent(mode);
  mode.extensionWidgetsAbove.set(DOCK_WIDGET_KEY, component);
  mode.renderWidgets();
  mode.ui.setFocus(component);
  mode.ui.requestRender();
}

function restoreEditorFocus(mode: InteractiveModeLike): void {
  mode.ui.setFocus(mode.editor);
  mode.ui.requestRender();
}

function installDockedUiPatch(getTheme: () => Theme): void {
  const proto = InteractiveMode.prototype as any;
  if (!proto || proto.__oppiDockedUiPatched) return;

  const originalShowCustom = proto.showExtensionCustom;

  proto.showExtensionSelector = function showExtensionSelectorDocked(title: string, options: string[], opts?: any) {
    const mode = this as InteractiveModeLike;
    return new Promise<string | undefined>((resolve) => {
      if (opts?.signal?.aborted) {
        resolve(undefined);
        return;
      }
      const onAbort = () => {
        mode.hideExtensionSelector?.();
        resolve(undefined);
      };
      opts?.signal?.addEventListener("abort", onAbort, { once: true });
      mode.extensionSelector = new ExtensionSelectorComponent(title, options, (option: string) => {
        opts?.signal?.removeEventListener("abort", onAbort);
        mode.hideExtensionSelector?.();
        resolve(option);
      }, () => {
        opts?.signal?.removeEventListener("abort", onAbort);
        mode.hideExtensionSelector?.();
        resolve(undefined);
      }, { tui: mode.ui, timeout: opts?.timeout });
      showDockedComponent(mode, mode.extensionSelector);
    });
  };

  proto.hideExtensionSelector = function hideExtensionSelectorDocked() {
    const mode = this as InteractiveModeLike;
    try { mode.extensionSelector?.dispose?.(); } catch { /* ignore */ }
    mode.extensionSelector = undefined;
    removeDockedComponent(mode, false);
    restoreEditorFocus(mode);
  };

  proto.showExtensionInput = function showExtensionInputDocked(title: string, placeholder?: string, opts?: any) {
    const mode = this as InteractiveModeLike;
    return new Promise<string | undefined>((resolve) => {
      if (opts?.signal?.aborted) {
        resolve(undefined);
        return;
      }
      const onAbort = () => {
        mode.hideExtensionInput?.();
        resolve(undefined);
      };
      opts?.signal?.addEventListener("abort", onAbort, { once: true });
      mode.extensionInput = new ExtensionInputComponent(title, placeholder, (value: string) => {
        opts?.signal?.removeEventListener("abort", onAbort);
        mode.hideExtensionInput?.();
        resolve(value);
      }, () => {
        opts?.signal?.removeEventListener("abort", onAbort);
        mode.hideExtensionInput?.();
        resolve(undefined);
      }, { tui: mode.ui, timeout: opts?.timeout });
      showDockedComponent(mode, mode.extensionInput);
    });
  };

  proto.hideExtensionInput = function hideExtensionInputDocked() {
    const mode = this as InteractiveModeLike;
    try { mode.extensionInput?.dispose?.(); } catch { /* ignore */ }
    mode.extensionInput = undefined;
    removeDockedComponent(mode, false);
    restoreEditorFocus(mode);
  };

  proto.showExtensionEditor = function showExtensionEditorDocked(title: string, prefill?: string) {
    const mode = this as InteractiveModeLike;
    return new Promise<string | undefined>((resolve) => {
      mode.extensionEditor = new ExtensionEditorComponent(mode.ui, mode.keybindings, title, prefill, (value: string) => {
        mode.hideExtensionEditor?.();
        resolve(value);
      }, () => {
        mode.hideExtensionEditor?.();
        resolve(undefined);
      });
      showDockedComponent(mode, mode.extensionEditor);
    });
  };

  proto.hideExtensionEditor = function hideExtensionEditorDocked() {
    const mode = this as InteractiveModeLike;
    mode.extensionEditor = undefined;
    removeDockedComponent(mode);
    restoreEditorFocus(mode);
  };

  proto.showExtensionCustom = function showExtensionCustomDocked(factory: any, options?: any) {
    const mode = this as InteractiveModeLike;
    if (options?.overlay) return originalShowCustom.call(mode, factory, options);

    return new Promise((resolve, reject) => {
      let component: any;
      let closed = false;
      const close = (result: any) => {
        if (closed) return;
        closed = true;
        removeDockedComponent(mode, false);
        restoreEditorFocus(mode);
        resolve(result);
        try { component?.dispose?.(); } catch { /* ignore */ }
      };

      Promise.resolve(factory(mode.ui, getTheme(), mode.keybindings, close))
        .then((created) => {
          if (closed) return;
          component = created;
          showDockedComponent(mode, component);
        })
        .catch((error) => {
          if (!closed) {
            removeDockedComponent(mode);
            restoreEditorFocus(mode);
          }
          reject(error);
        });
    });
  };

  proto.__oppiDockedUiPatched = true;
}

export default function dockedUiExtension(pi: ExtensionAPI) {
  pi.on("session_start", (_event, ctx) => {
    if (ctx.mode === "tui") installDockedUiPatch(() => ctx.ui.theme);
  });
}
