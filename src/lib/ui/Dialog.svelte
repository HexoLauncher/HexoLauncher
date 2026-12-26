<script lang="ts">
	import type { Snippet } from 'svelte';
	import { Dialog } from 'melt/builders';
	import Icon from './Icon.svelte';
	import { m } from '$lib/paraglide/messages.js';

	let {
		title,
		width = '560px',
		// 模態 dialog 上下 inset 都是 0，高度用 auto 會被撐滿整個視窗；fit-content 才會貼合內容
		// （仍受 max-h 限制）。需要固定大小的對話框請明確傳入高度。
		height = 'fit-content',
		canclose,
		onclose,
		titleIcon,
		children,
		footer
	}: {
		title: string;
		width?: string;
		height?: string;
		/** 回傳 `false` 時阻止關閉（涵蓋 X、Escape 與外部點擊），且不呼叫 `onclose`。 */
		canclose?: () => boolean;
		onclose: () => void;
		titleIcon?: Snippet;
		children: Snippet;
		footer?: Snippet;
	} = $props();

	let closed = false;
	let contentEl = $state<HTMLDialogElement>();

	function emitClose() {
		if (closed) return;
		closed = true;
		onclose();
	}

	function requestClose() {
		if (closed) return;
		if (canclose && !canclose()) return;
		dialog.open = false;
		emitClose();
	}

	const dialog = new Dialog({
		// 有自訂 canclose 時由我們自行處理 Escape 與外部點擊，避免先關再開造成閃爍。
		closeOnEscape: () => !canclose,
		closeOnOutsideClick: () => !canclose,
		onOpenChange: (open) => {
			if (!open) emitClose();
		}
	});

	$effect(() => {
		dialog.open = true;
	});

	$effect(() => {
		if (!canclose) return;
		const node = contentEl;
		if (!node) return;
		let prevSel = window.getSelection()?.toString();
		const onPointerDown = () => {
			prevSel = window.getSelection()?.toString();
		};
		const onPointerUp = (e: PointerEvent) => {
			if (!dialog.open || closed) return;
			const currSel = window.getSelection()?.toString();
			if ((currSel?.length ?? 0) > 0 && currSel !== prevSel) return;
			if (node.querySelector('dialog[open]')) return;
			const rect = node.getBoundingClientRect();
			const inside =
				e.clientX >= rect.left &&
				e.clientX <= rect.right &&
				e.clientY >= rect.top &&
				e.clientY <= rect.bottom;
			if (!inside) requestClose();
		};
		const onKeyDown = (e: KeyboardEvent) => {
			if (e.key !== 'Escape' || e.defaultPrevented || !dialog.open || closed) return;
			if (node.querySelector('dialog[open]')) return;
			// 在 keydown 攔截 Escape，避免 Chromium CloseWatcher 在連續按 Escape 時強制關閉 <dialog>。
			e.preventDefault();
			requestClose();
		};
		node.addEventListener('pointerdown', onPointerDown);
		document.addEventListener('pointerup', onPointerUp);
		document.addEventListener('keydown', onKeyDown);
		return () => {
			node.removeEventListener('pointerdown', onPointerDown);
			document.removeEventListener('pointerup', onPointerUp);
			document.removeEventListener('keydown', onKeyDown);
		};
	});
</script>

<div
	{...dialog.overlay}
	class="fixed inset-0 m-0 h-full w-full animate-fade bg-scrim backdrop-blur-[3px]"
></div>

<dialog
	bind:this={contentEl}
	{...dialog.content}
	oncancel={(e) => {
		if (!canclose) return;
		e.preventDefault();
		requestClose();
	}}
	class="m-auto max-h-[calc(100dvh-3rem)] max-w-[calc(100vw-3rem)] animate-rise flex-col
		overflow-hidden rounded-xl border border-line bg-window p-0 text-ink shadow-lg
		open:flex backdrop:bg-transparent"
	style:width
	style:height
	aria-label={title}
>
	<header class="flex h-10.5 shrink-0 items-center gap-2.25 border-b border-line pl-4">
		{@render titleIcon?.()}
		<h2 class="text-[13px] font-semibold">{title}</h2>

		<div class="ml-auto flex h-full">
			<button
				class="grid h-full w-10.5 place-items-center text-muted transition-colors duration-150 disabled:text-faint"
				aria-label={m.common_minimize()}
				disabled
			>
				<Icon name="win-min" size={13} />
			</button>
			<button
				class="grid h-full w-10.5 place-items-center text-muted transition-colors duration-150 disabled:text-faint"
				aria-label={m.common_maximize()}
				disabled
			>
				<Icon name="win-max" size={11} />
			</button>
			<button
				class="grid h-full w-10.5 place-items-center text-muted transition-colors duration-150
					hover:bg-danger hover:text-white"
				aria-label={m.common_close()}
				onclick={requestClose}
			>
				<Icon name="close" size={13} />
			</button>
		</div>
	</header>

	<!-- flex-auto（基準為內容高度）而不是 flex-1：WebKit 在 fit-content 高度下會把 0% 基準算成 0，內容區會被壓扁。 -->
	<div class="flex min-h-0 flex-auto flex-col overflow-hidden">
		{@render children()}
	</div>

	{#if footer}
		<footer class="flex shrink-0 justify-end gap-2 border-t border-line px-4 py-3">
			{@render footer()}
		</footer>
	{/if}
</dialog>
