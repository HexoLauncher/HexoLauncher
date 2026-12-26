<script lang="ts">
	import { Field, Select, TextInput, Textarea } from '$lib/ui';
	import { compareVersions, hub, instanceVersions, isRelease } from '$lib/blueprints.svelte';
	import { MAX_BLUEPRINT_DESCRIPTION, MAX_BLUEPRINT_TAGS } from '$lib/blueprintUpload';
	import { app } from '$lib/state.svelte';
	import { releaseVersions, withCurrent } from '$lib/versions';
	import { m } from '$lib/paraglide/messages.js';

	let {
		name = $bindable(''),
		description = $bindable(''),
		tags = $bindable<string[]>([]),
		mcVersionMin = $bindable(''),
		mcVersionMax = $bindable(''),
		namePlaceholder = '',
		minPlaceholder = '',
		disabled = false,
		onnameinput
	}: {
		name?: string;
		description?: string;
		tags?: string[];
		mcVersionMin?: string;
		mcVersionMax?: string;
		namePlaceholder?: string;
		minPlaceholder?: string;
		disabled?: boolean;
		onnameinput?: () => void;
	} = $props();

	let releases = $state<string[]>([]);
	releaseVersions().then((list) => (releases = list)).catch(() => {});

	const versions = $derived(
		withCurrent(releases.length ? releases : instanceVersions(app.instances), mcVersionMin, mcVersionMax)
	);

	function toggle(slug: string) {
		if (disabled) return;
		if (tags.includes(slug)) tags = tags.filter((t) => t !== slug);
		else if (tags.length < MAX_BLUEPRINT_TAGS) tags = [...tags, slug];
	}

	/** 欄位內容不是正式版格式或最低版本高於最高版本時顯示的錯誤。 */
	export function versionError(): string {
		const min = mcVersionMin.trim();
		const max = mcVersionMax.trim();
		for (const v of [min, max]) {
			if (v && !isRelease(v)) return m.blueprint_version_format({ version: v });
		}
		if (min && max && compareVersions(min, max) > 0) {
			return m.blueprint_version_range_invalid({ min, max });
		}
		return '';
	}

	const versionIssue = $derived(versionError());
</script>

<Field label={m.common_name()} for="bp-name">
	<TextInput
		id="bp-name"
		bind:value={name}
		maxlength={100}
		placeholder={namePlaceholder}
		{disabled}
		oninput={() => onnameinput?.()}
	/>
</Field>

<Field label={m.blueprint_description()} for="bp-desc" class="items-start!">
	<div class="flex min-w-0 flex-col gap-0.5">
		<Textarea
			id="bp-desc"
			bind:value={description}
			maxlength={MAX_BLUEPRINT_DESCRIPTION}
			rows={4}
			{disabled}
		/>
		<span class="self-end text-[11.5px] text-faint">
			{description.length} / {MAX_BLUEPRINT_DESCRIPTION}
		</span>
	</div>
</Field>

<Field label={m.blueprint_tags()} class="items-start!">
	<div class="flex min-w-0 flex-col gap-1">
		<div class="flex flex-wrap gap-1.5" role="group" aria-label={m.blueprint_tags()}>
			{#each hub.tags as tag (tag.slug)}
				{@const on = tags.includes(tag.slug)}
				<button
					type="button"
					class="rounded-full px-2.5 py-0.75 text-[11.5px] font-medium transition-colors duration-150
						disabled:opacity-40
						{on ? 'bg-brand-soft text-brand-fg' : 'bg-btn text-muted not-disabled:hover:bg-btn-hi not-disabled:hover:text-ink'}"
					aria-pressed={on}
					disabled={disabled || (!on && tags.length >= MAX_BLUEPRINT_TAGS)}
					onclick={() => toggle(tag.slug)}
				>
					{tag.name}
				</button>
			{:else}
				<span class="text-faint">{m.blueprint_no_tags()}</span>
			{/each}
		</div>
		{#if hub.tags.length > 0}
			<span class="text-[11.5px] text-faint">{tags.length} / {MAX_BLUEPRINT_TAGS}</span>
		{/if}
	</div>
</Field>

<Field label={m.blueprint_versions()} for="bp-min" class="items-start!">
	<div class="flex min-w-0 flex-col gap-1">
		<div class="flex items-center gap-2">
			<Select
				id="bp-min"
				class="w-32"
				bind:value={mcVersionMin}
				{disabled}
				aria-label={m.blueprint_version_min()}
				aria-invalid={!!versionIssue}
			>
				<option value="">{minPlaceholder || m.blueprint_version_min()}</option>
				{#each versions as v (v)}
					<option value={v}>{v}</option>
				{/each}
			</Select>
			<span class="text-faint">–</span>
			<Select
				class="w-32"
				bind:value={mcVersionMax}
				{disabled}
				aria-label={m.blueprint_version_max()}
				aria-invalid={!!versionIssue}
			>
				<option value="">{m.blueprint_version_no_max()}</option>
				{#each versions as v (v)}
					<option value={v}>{v}</option>
				{/each}
			</Select>
		</div>
		{#if versionIssue}
			<p class="text-[11.5px] leading-[1.5] text-danger" role="alert">{versionIssue}</p>
		{/if}
	</div>
</Field>
