import { m } from '$lib/paraglide/messages.js';
import { emitModpackOpen, emitReplayEditorOpen } from '$lib/api';

export type WindowSpec = {
	path: string;
	title: string;
	width: number;
	height: number;
	label?: string;
};

export const REPLAY_EDITOR_LABEL = 'replay-editor';

export const windowSpecs = {
	instance: (id: string, name: string): WindowSpec => ({
		path: `/instance/${encodeURIComponent(id)}`,
		title: m.window_edit_instance({ name }),
		width: 1040,
		height: 690
	}),
	launch: (id: string, name: string): WindowSpec => ({
		path: `/launch/${encodeURIComponent(id)}`,
		title: m.window_console({ name }),
		width: 760,
		height: 560
	}),
	crash: (id: string, name: string): WindowSpec => ({
		path: `/crash/${encodeURIComponent(id)}`,
		title: m.window_crash({ name }),
		width: 760,
		height: 600
	}),
	newInstance: (packPath?: string): WindowSpec => ({
		path: packPath ? `/new-instance?ref=${encodeRef(packPath)}` : '/new-instance',
		title: m.window_new_instance(),
		width: 1040,
		height: 690
	}),

	viewer: (
		source:
			| { kind: 'remote'; id: string }
			| { kind: 'local'; path: string; instance?: string | null },
		name: string
	): WindowSpec => {
		const ref = source.kind === 'remote' ? source.id : encodeRef(source.path);
		const instance =
			source.kind === 'local' && source.instance ? `/${encodeURIComponent(source.instance)}` : '';
		return {
			path: `/viewer/${source.kind}/${ref}${instance}`,
			title: m.window_viewer({ name }),
			width: 1100,
			height: 720
		};
	},
	javaDownload: (): WindowSpec => ({
		path: '/java-download',
		title: m.window_java_download(),
		width: 480,
		height: 400
	}),
	about: (): WindowSpec => ({
		path: '/about',
		title: m.window_about(),
		width: 460,
		height: 400
	}),
	replayEditor: (recordingPath?: string): WindowSpec => ({
		path: recordingPath ? `/replay-editor?ref=${encodeRef(recordingPath)}` : '/replay-editor',
		title: m.window_replay_editor(),
		width: 1440,
		height: 900,
		label: REPLAY_EDITOR_LABEL
	})
};

export function encodeRef(value: string) {
	const bytes = new TextEncoder().encode(value);
	let binary = '';
	bytes.forEach((b) => (binary += String.fromCharCode(b)));
	return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function decodeRef(ref: string) {
	const base64 = ref.replace(/-/g, '+').replace(/_/g, '/');
	const binary = atob(base64 + '='.repeat((4 - (base64.length % 4)) % 4));
	return new TextDecoder().decode(Uint8Array.from(binary, (c) => c.charCodeAt(0)));
}

export function readRef(url: URL): string | undefined {
	let encoded = url.searchParams.get('ref');
	if (!encoded) {
		const q = url.hash.indexOf('?');
		if (q !== -1) {
			encoded = new URLSearchParams(url.hash.slice(q + 1)).get('ref');
		}
	}
	if (!encoded) return undefined;
	try {
		return decodeRef(encoded) || undefined;
	} catch {
		return undefined;
	}
}

function inTauri() {
	return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export function labelFor(path: string) {
	const clean = path.split('?')[0];
	return clean.replace(/[^a-zA-Z0-9\-/:_]/g, '_');
}

export function windowUrl(path: string, href = window.location.href) {
	const url = new URL(href);
	url.search = '';
	url.hash = path;
	return url.href;
}

export async function openAppWindow(spec: WindowSpec) {
	const url = windowUrl(spec.path);
	const label = spec.label ?? labelFor(spec.path);

	if (inTauri()) {
		const { WebviewWindow } = await import('@tauri-apps/api/webviewWindow');

		const existing = await WebviewWindow.getByLabel(label);
		if (existing) {
			await existing.unminimize();
			await existing.setFocus();
			return;
		}

		new WebviewWindow(label, {
			url,
			title: spec.title,
			width: spec.width,
			height: spec.height,
			resizable: true,
			focus: true,
			useHttpsScheme: true
		});
		return;
	}

	window.open(url, label, `popup=yes,width=${spec.width},height=${spec.height}`);
}

async function openOrFocus(spec: WindowSpec, onExisting: () => Promise<void>) {
	if (inTauri()) {
		const { WebviewWindow } = await import('@tauri-apps/api/webviewWindow');
		const existing = await WebviewWindow.getByLabel(spec.label ?? labelFor(spec.path));
		if (existing) {
			await existing.unminimize();
			await existing.setFocus();
			await onExisting();
			return;
		}
	}
	await openAppWindow(spec);
}

export async function openReplayEditor(recordingPath: string) {
	await openOrFocus(windowSpecs.replayEditor(recordingPath), () =>
		emitReplayEditorOpen(recordingPath)
	);
}

export async function openModpackImport(packPath: string) {
	await openOrFocus(windowSpecs.newInstance(packPath), () => emitModpackOpen(packPath));
}

export async function closeSelf() {
	if (inTauri()) {
		const { getCurrentWindow } = await import('@tauri-apps/api/window');
		await getCurrentWindow().close();
		return;
	}
	window.close();
}
