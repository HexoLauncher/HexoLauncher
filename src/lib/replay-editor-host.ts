import type { EditorBackend } from 'mc-replay-editor';

/**
 * Host methods the replay editor package calls on its backend (folder / save pickers, reveal in
 * the file manager, shader support). Older editor package builds do not declare them, so they
 * are optional extra properties and the wrapper compiles and runs either way.
 */
export interface EditorHostMethods {
	pickDirectory?(suggested?: string): Promise<string | null>;
	pickSavePath?(suggested?: string): Promise<string | null>;
	revealPath?(path: string): Promise<void>;
	installShaderSupport?(): Promise<void>;
	/** Resolves to the number of shader packs imported (0 when the picker was cancelled). */
	importShaderPacks?(): Promise<number>;
}

export type HostEditorBackend = EditorBackend & EditorHostMethods;

/** Everything that touches Tauri, injected so the wrapper can be tested without a window. */
export interface HostDeps {
	pickDirectory(defaultPath?: string): Promise<string | null>;
	pickSavePath(defaultPath?: string): Promise<string | null>;
	pickShaderPacks(): Promise<string[]>;
	reveal(path: string): Promise<void>;
	/** Spec id of the preview client the editor is currently using, if any. */
	currentSpecId(): Promise<string | null>;
	installShaders(specId: string): Promise<void>;
	importShaderpacks(specId: string, paths: string[]): Promise<string[]>;
	/** Message shown to the user after a host action succeeded. */
	notify?(message: string): void;
	messages: {
		noSpec: string;
		shadersInstalled: string;
		packsImported(count: number): string;
	};
}

/**
 * Returns `backend` with the host methods added. The original object is not modified; its
 * prototype and own members are kept so class-based backends keep working.
 */
export function withHostMethods(backend: EditorBackend, deps: HostDeps): HostEditorBackend {
	const host: Required<EditorHostMethods> = {
		pickDirectory: (suggested) => deps.pickDirectory(suggested),
		pickSavePath: (suggested) => deps.pickSavePath(suggested),
		revealPath: (path) => deps.reveal(path),
		async installShaderSupport() {
			const specId = await deps.currentSpecId();
			if (!specId) throw new Error(deps.messages.noSpec);
			await deps.installShaders(specId);
			deps.notify?.(deps.messages.shadersInstalled);
		},
		async importShaderPacks() {
			const specId = await deps.currentSpecId();
			if (!specId) throw new Error(deps.messages.noSpec);
			const chosen = await deps.pickShaderPacks();
			if (chosen.length === 0) return 0;
			const names = await deps.importShaderpacks(specId, chosen);
			deps.notify?.(deps.messages.packsImported(names.length));
			return names.length;
		}
	};
	return Object.assign(
		Object.create(Object.getPrototypeOf(backend)) as EditorBackend,
		backend,
		host
	) as HostEditorBackend;
}

/** Dialog-backed deps using the Tauri dialog plugin and the launcher's own commands. */
export async function tauriHostPickers() {
	const { open, save } = await import('@tauri-apps/plugin-dialog');
	return {
		async pickDirectory(defaultPath?: string) {
			const picked = await open({ directory: true, multiple: false, defaultPath });
			return typeof picked === 'string' ? picked : null;
		},
		async pickSavePath(defaultPath?: string) {
			return (await save({ defaultPath, filters: [{ name: 'MP4', extensions: ['mp4'] }] })) ?? null;
		},
		async pickShaderPacks(title?: string) {
			const picked = await open({
				multiple: true,
				directory: false,
				title,
				filters: [{ name: 'Shader pack', extensions: ['zip'] }]
			});
			if (picked === null) return [];
			return Array.isArray(picked) ? picked : [picked];
		}
	};
}
