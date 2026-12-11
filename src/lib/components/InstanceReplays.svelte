<script lang="ts">
	import { Button, Pill, SearchField, Select, Spinner, Table, TableBox } from '$lib/ui';
	import Icon from '$lib/ui/Icon.svelte';
	import * as api from '$lib/api';
	import type { ReplayEntry, ReplayKind } from '$lib/api';
	import { formatSize, formatTime } from '$lib/format';
	import { app, reportError } from '$lib/state.svelte';
	import { openReplayEditor } from '$lib/windows';
	import { m } from '$lib/paraglide/messages.js';

	let {
		baseDir,
		instanceId: lockedInstanceId
	}: {
		baseDir?: string;
		instanceId?: string;
	} = $props();

	let pickedInstanceId = $state(app.selectedId ?? app.instances[0]?.id ?? '');
	let replays = $state<ReplayEntry[]>([]);
	let loading = $state(false);
	let error = $state('');
	let query = $state('');

	const effectiveBaseDir = $derived(baseDir ?? app.baseDir);
	const effectiveInstanceId = $derived(lockedInstanceId ?? pickedInstanceId);
	const needle = $derived(query.trim().toLowerCase());
	const visible = $derived(
		needle ? replays.filter((r) => r.name.toLowerCase().includes(needle)) : replays
	);

	$effect(() => {
		if (!lockedInstanceId && !pickedInstanceId && app.instances.length) {
			pickedInstanceId = app.selectedId ?? app.instances[0].id;
		}
	});

	let seq = 0;
	async function load(base: string, id: string) {
		const current = ++seq;
		loading = true;
		error = '';
		try {
			const found = await api.listInstanceReplays(base, id);
			if (current !== seq) return;
			replays = found;
		} catch (e) {
			if (current !== seq) return;
			replays = [];
			error = api.errorMessage(e);
		} finally {
			if (current === seq) loading = false;
		}
	}

	$effect(() => {
		if (effectiveBaseDir && effectiveInstanceId) {
			load(effectiveBaseDir, effectiveInstanceId);
		} else {
			replays = [];
			error = '';
		}
	});

	function kindLabel(kind: ReplayKind): string {
		return kind === 'flashback' ? m.replays_kind_flashback() : m.replays_kind_replaymod();
	}

	async function openInEditor(entry: ReplayEntry) {
		try {
			await openReplayEditor(entry.path);
		} catch (e) {
			reportError(m.replays_open_editor(), e);
		}
	}
</script>

<div class="flex min-h-0 flex-1 flex-col gap-2.5">
	<div class="flex shrink-0 flex-wrap items-center gap-2">
		{#if !lockedInstanceId}
			<label class="flex min-w-0 items-center gap-2 text-muted">
				<span>{m.blueprint_instance()}</span>
				<Select
					class="w-64 min-w-0"
					bind:value={pickedInstanceId}
					disabled={app.instances.length === 0}
				>
					{#if app.instances.length === 0}
						<option value="">{m.blueprint_no_instances()}</option>
					{/if}
					{#each app.instances as inst (inst.id)}
						<option value={inst.id}>{inst.name} ({inst.versionId})</option>
					{/each}
				</Select>
			</label>
		{/if}

		<SearchField
			class="min-w-44 flex-1 bg-deep"
			placeholder={m.replays_search_placeholder()}
			aria-label={m.replays_search_placeholder()}
			bind:value={query}
			disabled={!effectiveInstanceId}
		/>

		<Button
			icon="refresh"
			disabled={!effectiveInstanceId || loading}
			onclick={() => effectiveInstanceId && load(effectiveBaseDir, effectiveInstanceId)}
		>
			{m.common_reload()}
		</Button>
	</div>

	<TableBox>
		<Table>
			<thead>
				<tr>
					<th>{m.common_name()}</th>
					<th style="width:116px">{m.replays_col_type()}</th>
					<th style="width:92px">{m.replays_col_size()}</th>
					<th style="width:140px">{m.replays_col_modified()}</th>
					<th style="width:136px"></th>
				</tr>
			</thead>
			<tbody>
				{#each visible as entry (entry.path)}
					<tr ondblclick={() => openInEditor(entry)}>
						<td title={entry.path}>
							<span class="flex min-w-0 items-center gap-2">
								<Icon name="video" size={14} class="shrink-0 text-muted" />
								<span class="min-w-0 truncate">{entry.name}</span>
							</span>
						</td>
						<td>
							<Pill accent={entry.kind === 'flashback'}>{kindLabel(entry.kind)}</Pill>
						</td>
						<td class="text-muted">{formatSize(entry.size)}</td>
						<td class="text-muted">{formatTime(entry.modified)}</td>
						<td class="text-right">
							<Button
								variant="primary"
								icon="edit"
								iconSize={13}
								class="min-h-[26px] px-2.5 py-1 text-[12px]"
								onclick={() => openInEditor(entry)}
							>
								{m.replays_open_editor()}
							</Button>
						</td>
					</tr>
				{/each}
			</tbody>
		</Table>

		{#if loading && replays.length === 0}
			<p class="flex items-center justify-center gap-2 px-3 py-6 text-muted" role="status">
				<Spinner size={15} />
				<span>{m.common_loading()}</span>
			</p>
		{:else if error}
			<p class="px-3 py-6 text-center text-danger" role="alert">{error}</p>
		{:else if replays.length === 0 && effectiveInstanceId}
			<p class="px-3 py-6 text-center text-muted">{m.replays_empty()}</p>
		{:else if needle && visible.length === 0}
			<p class="px-3 py-6 text-center text-muted">{m.replays_no_match()}</p>
		{/if}
	</TableBox>
</div>
