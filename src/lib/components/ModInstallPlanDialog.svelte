<script lang="ts">
	import { Button, Pill } from '$lib/ui';
	import Dialog from '$lib/ui/Dialog.svelte';
	import type { ModInstallPlan } from '$lib/api';
	import { m } from '$lib/paraglide/messages.js';

	let {
		plan,
		committing,
		title = m.content_install_plan_title(),
		confirmLabel = m.common_install(),
		oncancel,
		onconfirm
	}: {
		plan: ModInstallPlan;
		committing: boolean;
		title?: string;
		confirmLabel?: string;
		oncancel: () => void;
		onconfirm: () => void;
	} = $props();

	const blocked = $derived(plan.items.some((item) => item.conflict));
	const requiredMissing = $derived(plan.missing.filter((dep) => dep.required));
	const optionalMissing = $derived(plan.missing.filter((dep) => !dep.required));
</script>

<Dialog {title} width="640px" onclose={oncancel}>
	<div class="flex min-h-0 flex-col gap-3 overflow-y-auto px-4.5 py-4">
		{#if requiredMissing.length > 0}
			<div
				class="flex shrink-0 flex-col gap-1 rounded-lg border border-danger/35 bg-danger-soft p-2.5"
			>
				<p class="font-medium text-danger">{m.content_missing_required_title()}</p>
				{#each requiredMissing as dep (dep.modId)}
					<span class="break-words text-muted">
						{m.content_missing_dependency({ id: dep.modId, by: dep.neededBy })}
					</span>
				{/each}
				<p class="text-faint">{m.content_missing_required_hint()}</p>
			</div>
		{/if}
		{#each plan.items as item (item.fileName)}
			<div class="flex shrink-0 flex-col gap-1 rounded-lg border border-line p-2.5">
				<div class="flex items-center gap-2">
					<span class="min-w-0 flex-1 font-medium break-words">{item.name} {item.version}</span>
					<Pill>{item.dependency ? m.content_dependency() : m.content_selected_mod()}</Pill>
				</div>
				<span class="text-[11.5px] break-all text-faint">{item.fileName}</span>
				{#if item.conflict}
					<p class="break-words text-danger">{m.content_mod_conflict({ file: item.conflict })}</p>
				{:else if item.installed}
					<span class="text-muted">{m.content_mod_already_installed()}</span>
				{:else}
					<span class="text-muted">{m.content_mod_ready()}</span>
				{/if}
				{#if item.replaces.length > 0}
					<span class="break-all text-muted"
						>{m.content_mod_replaces({ files: item.replaces.join('、') })}</span
					>
				{/if}
			</div>
		{/each}
		{#if optionalMissing.length > 0}
			<div class="flex shrink-0 flex-col gap-1 rounded-lg border border-line p-2.5">
				<p class="font-medium">{m.content_missing_optional_title()}</p>
				{#each optionalMissing as dep (dep.modId)}
					<span class="break-words text-muted">
						{m.content_missing_dependency({ id: dep.modId, by: dep.neededBy })}
					</span>
				{/each}
			</div>
		{/if}
	</div>
	{#snippet footer()}
		<Button disabled={committing} onclick={oncancel}>{m.common_cancel()}</Button>
		<Button variant="primary" disabled={committing || blocked} onclick={onconfirm}>
			{committing ? m.content_installing_mods() : confirmLabel}
		</Button>
	{/snippet}
</Dialog>
