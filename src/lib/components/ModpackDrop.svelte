<script lang="ts">
	import { onMount } from 'svelte';
	import Icon from '$lib/ui/Icon.svelte';
	import * as api from '$lib/api';
	import type { FileDropEvent } from '$lib/api';
	import {
		classifyDrop,
		dropFileName,
		isModpackDropSuppressed,
		type DropClassification
	} from '$lib/modpackDrop';
	import { m } from '$lib/paraglide/messages.js';

	let {
		onpack,
		onreject
	}: {
		onpack: (path: string) => void;
		onreject: (kind: 'multiple' | 'unsupported') => void;
	} = $props();

	let overlay = $state<DropClassification | null>(null);

	function handleEvent(event: FileDropEvent) {
		if (isModpackDropSuppressed()) {
			overlay = null;
			return;
		}
		switch (event.type) {
			case 'enter':
				if (event.paths.length === 0) return;
				overlay = classifyDrop(event.paths);
				break;
			case 'over':
				break;
			case 'leave':
				overlay = null;
				break;
			case 'drop': {
				overlay = null;
				if (event.paths.length === 0) return;
				const result = classifyDrop(event.paths);
				if (result.kind === 'pack') onpack(result.path);
				else onreject(result.kind);
				break;
			}
		}
	}

	onMount(() => {
		let active = true;
		let unlisten: (() => void) | undefined;

		api
			.onFileDrop((event) => {
				if (active) handleEvent(event);
			})
			.then((un) => {
				if (active) unlisten = un;
				else un();
			})
			.catch(() => {});

		return () => {
			active = false;
			unlisten?.();
		};
	});
</script>

{#if overlay}
	<div
		class="pointer-events-none fixed inset-0 z-60 grid place-items-center bg-scrim"
		role="status"
	>
		<div
			class="flex max-w-sm flex-col items-center gap-2 rounded-lg border bg-deep px-6 py-5 text-center {overlay.kind ===
			'pack'
				? 'border-brand-line'
				: 'border-line'}"
		>
			<Icon
				name="package"
				size={24}
				class={overlay.kind === 'pack' ? 'text-brand-fg' : 'text-muted'}
			/>
			{#if overlay.kind === 'pack'}
				<p class="max-w-full truncate font-semibold text-ink">{dropFileName(overlay.path)}</p>
				<p class="text-muted">{m.drop_pack_release()}</p>
			{:else if overlay.kind === 'multiple'}
				<p class="text-ink">{m.drop_pack_multiple()}</p>
			{:else}
				<p class="text-ink">{m.drop_pack_unsupported()}</p>
			{/if}
		</div>
	</div>
{/if}
