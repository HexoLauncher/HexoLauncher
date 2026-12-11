<script lang="ts">
	import { Button, Icon, Progress, Spinner } from '$lib/ui';
	import type { ReplayPreviewPhase } from '$lib/api';
	import { m } from '$lib/paraglide/messages.js';

	let {
		phase,
		busy = false,
		onInstall,
		onRetry,
		onDismiss
	}: {
		phase: ReplayPreviewPhase;
		busy?: boolean;
		onInstall: (specId: string) => void;
		onRetry: (specId: string) => void;
		onDismiss: () => void;
	} = $props();

	let showLog = $state(false);

	$effect(() => {
		if (phase.kind !== 'error') showLog = false;
	});

	const percent = $derived(
		phase.kind === 'installing' && phase.total > 0
			? Math.min(100, Math.round((phase.done / phase.total) * 100))
			: null
	);
</script>

{#if phase.kind === 'installRequired'}
	<div
		class="flex shrink-0 flex-wrap items-center gap-2.5 border-b border-line bg-surface px-3.5 py-2 text-[12.5px]"
		data-preview-banner="installRequired"
		role="status"
	>
		<Icon name="download" size={15} class="shrink-0 text-brand-fg" />
		<span class="min-w-0 flex-1 text-text">
			{m.replay_preview_install_prompt({
				name: phase.displayName,
				mb: phase.estimatedDownloadMb
			})}
		</span>
		<Button
			variant="primary"
			icon="download"
			disabled={busy}
			onclick={() => onInstall(phase.specId)}
		>
			{m.replay_preview_install_btn()}
		</Button>
		<Button
			icon="close"
			title={m.replay_preview_dismiss()}
			aria-label={m.replay_preview_dismiss()}
			onclick={onDismiss}
		/>
	</div>
{:else if phase.kind === 'installing'}
	<div
		class="flex shrink-0 flex-wrap items-center gap-2.5 border-b border-line bg-surface px-3.5 py-2 text-[12.5px]"
		data-preview-banner="installing"
		role="status"
	>
		<Spinner size={14} class="shrink-0 text-brand-fg" />
		<span class="min-w-0 flex-1 truncate text-text">
			{phase.message || m.replay_preview_installing()}
		</span>
		<div class="flex shrink-0 items-center gap-2">
			<Progress
				value={phase.done}
				max={phase.total}
				indeterminate={phase.total <= 0}
				class="w-40"
			/>
			{#if percent !== null}
				<span class="w-9 text-right font-mono text-[11.5px] text-muted">{percent}%</span>
			{/if}
		</div>
	</div>
{:else if phase.kind === 'starting'}
	<div
		class="flex shrink-0 items-center gap-2.5 border-b border-line bg-surface px-3.5 py-2 text-[12.5px]"
		data-preview-banner="starting"
		role="status"
	>
		<Spinner size={14} class="shrink-0 text-brand-fg" />
		<span class="min-w-0 flex-1 truncate text-muted">
			{phase.message || m.replay_preview_starting()}
		</span>
	</div>
{:else if phase.kind === 'unsupported'}
	<div
		class="flex shrink-0 items-center gap-2.5 border-b border-line bg-surface px-3.5 py-2 text-[12.5px]"
		data-preview-banner="unsupported"
		role="status"
	>
		<Icon name="info" size={15} class="shrink-0 text-muted" />
		<span class="min-w-0 flex-1 text-muted">{phase.reason}</span>
		<Button
			icon="close"
			title={m.replay_preview_dismiss()}
			aria-label={m.replay_preview_dismiss()}
			onclick={onDismiss}
		/>
	</div>
{:else if phase.kind === 'error'}
	<div
		class="flex shrink-0 flex-col border-b border-danger/35 bg-surface px-3.5 py-2 text-[12.5px]"
		data-preview-banner="error"
		role="alert"
	>
		<div class="flex flex-wrap items-center gap-2.5">
			<Icon name="info" size={15} class="shrink-0 text-danger" />
			<span class="min-w-0 flex-1 text-danger">{phase.message}</span>
			{#if phase.logTail.length > 0}
				<Button onclick={() => (showLog = !showLog)}>
					{showLog ? m.replay_preview_hide_log() : m.replay_preview_show_log()}
				</Button>
			{/if}
			{#if phase.specId}
				<Button
					variant="primary"
					icon="refresh"
					disabled={busy}
					onclick={() => phase.specId && onRetry(phase.specId)}
				>
					{m.replay_preview_retry()}
				</Button>
			{/if}
			<Button
				icon="close"
				title={m.replay_preview_dismiss()}
				aria-label={m.replay_preview_dismiss()}
				onclick={onDismiss}
			/>
		</div>
		{#if showLog && phase.logTail.length > 0}
			<pre
				class="mt-2 max-h-40 overflow-auto rounded-sm border border-line bg-deep p-2 font-mono text-[11px] leading-relaxed text-muted">{phase.logTail.join('\n')}</pre>
		{/if}
	</div>
{/if}
