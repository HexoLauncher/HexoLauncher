<script lang="ts">
	import 'mc-replay-editor/styles.css';
	import '$lib/styles/replay-editor-theme.css';

	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { ReplayEditor, createHttpBackend } from 'mc-replay-editor';
	import * as api from '$lib/api';
	import type { ReplayPreviewMode, ReplayPreviewPhase } from '$lib/api';
	import ReplayPreviewBanner from '$lib/components/ReplayPreviewBanner.svelte';
	import {
		tauriHostPickers,
		withHostMethods,
		type HostEditorBackend
	} from '$lib/replay-editor-host';
	import { Button, Dialog, Spinner } from '$lib/ui';
	import { closeSelf, decodeRef } from '$lib/windows';
	import { m } from '$lib/paraglide/messages.js';

	function readInitialRecordingPath(): string | undefined {
		const fromParams = page.url.searchParams.get('ref');
		let encoded = fromParams;
		if (!encoded && typeof window !== 'undefined') {
			const hash = window.location.hash;
			const q = hash.indexOf('?');
			if (q !== -1) {
				encoded = new URLSearchParams(hash.slice(q + 1)).get('ref');
			}
		}
		if (!encoded) return undefined;
		try {
			return decodeRef(encoded) || undefined;
		} catch {
			return undefined;
		}
	}

	function fileNameOf(path: string): string {
		const parts = path.split(/[/\\]/);
		return parts[parts.length - 1] || path;
	}

	let backend = $state.raw<HostEditorBackend | null>(null);
	let error = $state('');
	let recordingPath = $state<string | undefined>(readInitialRecordingPath());
	let editorKey = $state(0);
	let dirty = $state(false);
	let pendingSwitchPath = $state<string | null>(null);
	let pendingClose = $state(false);
	let closeConfirmed = false;

	let previewMode = $state<ReplayPreviewMode>('auto');
	let previewPhase = $state<ReplayPreviewPhase>({ kind: 'idle' });
	let previewDismissed = $state(false);
	let previewBusy = $state(false);
	let hostNotice = $state('');
	let hostNoticeTimer: ReturnType<typeof setTimeout> | undefined;

	function showHostNotice(message: string) {
		hostNotice = message;
		clearTimeout(hostNoticeTimer);
		hostNoticeTimer = setTimeout(() => (hostNotice = ''), 4000);
	}

	/** Spec of the preview client the editor is using: the phase's spec, else the running one. */
	async function currentPreviewSpecId(): Promise<string | null> {
		const phase = previewPhase;
		if (phase.kind !== 'idle' && phase.kind !== 'unsupported' && phase.specId) {
			return phase.specId;
		}
		const status = await api.replayPreviewStatus();
		return status.activeSpecId;
	}

	async function createHostBackend(baseUrl: string): Promise<HostEditorBackend> {
		const pickers = await tauriHostPickers();
		return withHostMethods(createHttpBackend(baseUrl), {
			pickDirectory: pickers.pickDirectory,
			pickSavePath: pickers.pickSavePath,
			pickShaderPacks: () => pickers.pickShaderPacks(m.replay_shaders_pick_title()),
			reveal: api.revealPath,
			currentSpecId: currentPreviewSpecId,
			installShaders: api.replayPreviewInstallShaders,
			importShaderpacks: api.replayPreviewImportShaderpacks,
			notify: showHostNotice,
			messages: {
				noSpec: m.replay_shaders_no_spec(),
				shadersInstalled: m.replay_shaders_installed(),
				packsImported: (count) => m.replay_shaders_imported({ count })
			}
		});
	}

	const previewHint = $derived.by<string | undefined>(() => {
		if (previewMode !== 'auto') return undefined;
		switch (previewPhase.kind) {
			case 'installRequired':
				return m.replay_preview_panel_install_required({ name: previewPhase.displayName });
			case 'installing':
				return previewPhase.message || m.replay_preview_installing();
			case 'starting':
				return previewPhase.message || m.replay_preview_starting();
			case 'unsupported':
				return previewPhase.reason;
			case 'error':
				return previewPhase.message;
			case 'ready':
			case 'idle':
				return m.replay_preview_panel_auto_idle();
		}
	});

	function commitSwitch(nextPath: string) {
		pendingSwitchPath = null;
		recordingPath = nextPath;
		dirty = false;
		previewDismissed = false;
		editorKey += 1;
	}

	function requestSwitch(nextPath: string) {
		const trimmed = nextPath.trim();
		if (!trimmed) return;
		if (trimmed === recordingPath) return;
		if (dirty) {
			pendingSwitchPath = trimmed;
			return;
		}
		commitSwitch(trimmed);
	}

	async function confirmClose() {
		pendingClose = false;
		closeConfirmed = true;
		await closeSelf();
	}

	async function handleInstallPreview(specId: string) {
		previewBusy = true;
		previewDismissed = false;
		try {
			await api.replayPreviewInstall(specId);
		} catch (reason) {
			previewPhase = {
				kind: 'error',
				specId,
				message: api.errorMessage(reason),
				logTail: []
			};
		} finally {
			previewBusy = false;
		}
	}

	async function handleRetryPreview(specId: string) {
		previewBusy = true;
		previewDismissed = false;
		try {
			const status = await api.replayPreviewStatus();
			const spec = status.specs.find((s) => s.id === specId);
			if (spec?.installed) {
				await api.replayPreviewStart(specId);
			} else {
				await api.replayPreviewInstall(specId);
			}
		} catch (reason) {
			previewPhase = {
				kind: 'error',
				specId,
				message: api.errorMessage(reason),
				logTail: []
			};
		} finally {
			previewBusy = false;
		}
	}

	onMount(() => {
		let active = true;
		let unlisten: (() => void) | undefined;
		let unlistenPreview: (() => void) | undefined;
		let unlistenClose: (() => void) | undefined;

		if ('__TAURI_INTERNALS__' in window) {
			import('@tauri-apps/api/window')
				.then(({ getCurrentWindow }) =>
					getCurrentWindow().onCloseRequested((event) => {
						if (dirty && !closeConfirmed) {
							event.preventDefault();
							pendingClose = true;
						}
					})
				)
				.then((un) => {
					if (active) unlistenClose = un;
					else un();
				})
				.catch(() => {});
		}

		api
			.replayEditorPort()
			.then((port) => createHostBackend(`http://127.0.0.1:${port}`))
			.then((hosted) => {
				if (active) backend = hosted;
			})
			.catch((reason) => {
				if (active) {
					error = m.common_error_detail({
						prefix: m.replays_backend_error(),
						message: api.errorMessage(reason)
					});
				}
			});

		api
			.replayPreviewStatus()
			.then((status) => {
				if (!active) return;
				previewMode = status.mode;
				if (status.phase.kind !== 'idle') {
					previewPhase = status.phase;
				}
			})
			.catch(() => {});

		api
			.onReplayPreviewState((phase) => {
				if (!active) return;
				previewPhase = phase;
				previewDismissed = false;
				api
					.replayPreviewStatus()
					.then((status) => {
						if (active) previewMode = status.mode;
					})
					.catch(() => {});
			})
			.then((un) => {
				if (active) unlistenPreview = un;
				else un();
			})
			.catch(() => {});

		api
			.onReplayEditorOpen(({ path }) => {
				if (active && path) requestSwitch(path);
			})
			.then((un) => {
				if (active) unlisten = un;
				else un();
			})
			.catch(() => {});

		return () => {
			active = false;
			clearTimeout(hostNoticeTimer);
			unlisten?.();
			unlistenPreview?.();
			unlistenClose?.();
		};
	});
</script>

<svelte:head><title>{m.window_replay_editor()}</title></svelte:head>

<div class="flex h-full min-h-0 w-full flex-col">
	{#if backend && !previewDismissed}
		<ReplayPreviewBanner
			phase={previewPhase}
			busy={previewBusy}
			onInstall={(id) => void handleInstallPreview(id)}
			onRetry={(id) => void handleRetryPreview(id)}
			onDismiss={() => (previewDismissed = true)}
		/>
	{/if}
	<div class="min-h-0 flex-1">
		{#if backend}
			{#key editorKey}
				<ReplayEditor
					{backend}
					{recordingPath}
					{previewHint}
					storageKey="nolauncher.replay-editor"
					onDirtyChange={(next) => (dirty = next)}
					onClose={() => void closeSelf()}
				/>
			{/key}
		{:else if error}
			<div class="flex h-full flex-col items-center justify-center gap-3 px-6 text-center">
				<p class="text-danger" role="alert">{error}</p>
				<Button onclick={() => void closeSelf()}>{m.common_close_window()}</Button>
			</div>
		{:else}
			<div class="flex h-full items-center justify-center gap-2 text-muted" role="status">
				<Spinner size={16} />
				<span>{m.replays_connecting()}</span>
			</div>
		{/if}
	</div>
</div>

{#if hostNotice}
	<div
		class="bg-surface text-text pointer-events-none fixed right-4 bottom-4 z-50 max-w-sm rounded-sm border border-line px-3.5 py-2 text-[12.5px] shadow-lg"
		role="status"
	>
		{hostNotice}
	</div>
{/if}

{#if pendingSwitchPath}
	<Dialog
		title={m.replays_unsaved_title()}
		width="440px"
		onclose={() => (pendingSwitchPath = null)}
	>
		<p class="px-5 py-5 leading-[1.75]">
			{m.replays_unsaved_confirm({ name: fileNameOf(pendingSwitchPath) })}
		</p>
		{#snippet footer()}
			<Button
				variant="destructive"
				onclick={() => pendingSwitchPath && commitSwitch(pendingSwitchPath)}
			>
				{m.replays_unsaved_discard()}
			</Button>
			<Button onclick={() => (pendingSwitchPath = null)}>{m.common_cancel()}</Button>
		{/snippet}
	</Dialog>
{/if}

{#if pendingClose}
	<Dialog title={m.replays_unsaved_title()} width="440px" onclose={() => (pendingClose = false)}>
		<p class="px-5 py-5 leading-[1.75]">{m.replays_unsaved_close_confirm()}</p>
		{#snippet footer()}
			<Button variant="destructive" onclick={() => void confirmClose()}>
				{m.replays_unsaved_close_discard()}
			</Button>
			<Button onclick={() => (pendingClose = false)}>{m.common_cancel()}</Button>
		{/snippet}
	</Dialog>
{/if}
