<script lang="ts">
	import { onMount } from 'svelte';
	import {
		Button,
		Dialog,
		Field,
		Group,
		Pill,
		Select,
		Spinner,
		Switch,
		Table,
		TableBox,
		TextInput
	} from '$lib/ui';
	import * as api from '$lib/api';
	import type {
		ManualPreviewClient,
		PreviewSpecInfo,
		ReplayPreviewConfig,
		ReplayPreviewMode
	} from '$lib/api';
	import { formatSize } from '$lib/format';
	import { m } from '$lib/paraglide/messages.js';

	let {
		replayPreview,
		save,
		report
	}: {
		replayPreview: ReplayPreviewConfig;
		save: (immediate?: boolean) => void;
		report: (message: string) => void;
	} = $props();

	let specs = $state<PreviewSpecInfo[]>([]);
	let loading = $state(false);
	let busyId = $state<string | null>(null);
	let confirmRemove = $state<PreviewSpecInfo | null>(null);

	let newBackend = $state<'flashback' | 'replaymod'>('flashback');
	let newMinecraft = $state('26.1.2');
	let newInstance = $state('');
	let newAddress = $state('127.0.0.1:7881');

	const hasRunning = $derived(specs.some((s) => s.running));

	async function refreshSpecs() {
		loading = true;
		try {
			const status = await api.replayPreviewStatus();
			specs = status.specs;
		} catch (e) {
			report(api.errorMessage(e));
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		let active = true;
		let unlisten: (() => void) | undefined;

		refreshSpecs();
		api
			.onReplayPreviewState(() => {
				if (active) void refreshSpecs();
			})
			.then((fn) => {
				if (active) unlisten = fn;
				else fn();
			})
			.catch(() => {});

		return () => {
			active = false;
			unlisten?.();
		};
	});

	function onModeChange(value: string) {
		replayPreview.mode = value as ReplayPreviewMode;
		save(true);
		void refreshSpecs();
	}

	function onIdleTimeoutInput(event: Event) {
		const raw = Number((event.currentTarget as HTMLInputElement).value);
		if (!Number.isFinite(raw)) return;
		replayPreview.idleTimeoutMinutes = Math.max(0, Math.min(120, Math.round(raw)));
		save();
	}

	async function stopRunning() {
		busyId = '__stop__';
		try {
			await api.replayPreviewStop();
			report(m.settings_replay_preview_stopped());
			await refreshSpecs();
		} catch (e) {
			report(api.errorMessage(e));
		} finally {
			busyId = null;
		}
	}

	async function removeConfirmed() {
		const target = confirmRemove;
		confirmRemove = null;
		if (!target) return;
		busyId = target.id;
		try {
			await api.replayPreviewRemove(target.id);
			report(m.settings_replay_preview_removed({ name: target.displayName }));
			await refreshSpecs();
		} catch (e) {
			report(api.errorMessage(e));
		} finally {
			busyId = null;
		}
	}

	function addManualClient() {
		const mc = newMinecraft.trim();
		const addr = newAddress.trim();
		if (!mc || !addr) return;
		const entry: ManualPreviewClient = {
			backend: newBackend,
			minecraft: mc,
			protocol: null,
			instance: newInstance.trim() || `${newBackend}-${mc}`,
			address: addr
		};
		replayPreview.manualClients = [...replayPreview.manualClients, entry];
		newInstance = '';
		save(true);
	}

	function removeManualClient(index: number) {
		replayPreview.manualClients = replayPreview.manualClients.filter((_, i) => i !== index);
		save(true);
	}
</script>

<Group title={m.settings_replay_preview()}>
	<Field label={m.settings_replay_preview_mode()} for="rp-mode">
		<Select
			id="rp-mode"
			style="width:260px"
			value={replayPreview.mode}
			onchange={(e) => onModeChange(e.currentTarget.value)}
		>
			<option value="auto">{m.settings_replay_preview_mode_auto()}</option>
			<option value="manual">{m.settings_replay_preview_mode_manual()}</option>
		</Select>
	</Field>
	<p class="px-0.5 pb-1 leading-[1.7] text-faint">
		{replayPreview.mode === 'auto'
			? m.settings_replay_preview_mode_auto_hint()
			: m.settings_replay_preview_mode_manual_hint()}
	</p>

	{#if replayPreview.mode === 'auto'}
		<Switch
			label={m.settings_replay_preview_iris()}
			bind:checked={replayPreview.installIris}
			onchange={() => save(true)}
		/>
		<p class="px-0.5 pb-1 leading-[1.7] text-faint">{m.settings_replay_preview_iris_hint()}</p>

		<Field label={m.settings_replay_preview_idle_timeout()} for="rp-idle">
			<div class="flex items-center gap-2">
				<TextInput
					id="rp-idle"
					type="number"
					min="0"
					max="120"
					style="width:96px"
					value={replayPreview.idleTimeoutMinutes}
					oninput={onIdleTimeoutInput}
					onchange={() => save(true)}
				/>
				<span class="text-muted">{m.settings_replay_preview_minutes()}</span>
			</div>
		</Field>
		<p class="px-0.5 pb-1 leading-[1.7] text-faint">{m.settings_replay_preview_idle_hint()}</p>
	{/if}
</Group>

{#if replayPreview.mode === 'auto'}
	<Group title={m.settings_replay_preview_installed()}>
		<div class="flex items-center justify-end gap-1.75 px-0.5 pb-1">
			{#if hasRunning}
				<Button icon="stop" disabled={busyId !== null} onclick={stopRunning}>
					{m.settings_replay_preview_stop()}
				</Button>
			{/if}
			<Button icon="refresh" disabled={loading || busyId !== null} onclick={refreshSpecs}>
				{m.common_refresh()}
			</Button>
		</div>

		<TableBox>
			<Table>
				<thead>
					<tr>
						<th>{m.settings_replay_preview_col_name()}</th>
						<th style="width:110px">{m.settings_replay_preview_col_status()}</th>
						<th style="width:110px">{m.settings_replay_preview_col_size()}</th>
						<th style="width:120px">{m.settings_replay_preview_col_actions()}</th>
					</tr>
				</thead>
				<tbody>
					{#each specs as spec (spec.id)}
						<tr>
							<td>
								<div class="font-medium">{spec.displayName}</div>
								<div class="text-[11px] text-faint">
									Fabric {spec.fabricLoader} · Java {spec.javaVersion}
								</div>
							</td>
							<td>
								{#if spec.running}
									<Pill accent>{m.settings_replay_preview_status_running()}</Pill>
								{:else if spec.installed}
									<Pill>{m.settings_replay_preview_status_installed()}</Pill>
								{:else}
									<span class="text-faint">{m.settings_replay_preview_status_not_installed()}</span>
								{/if}
							</td>
							<td class="text-muted">
								{spec.installed ? formatSize(spec.diskSizeBytes) : '—'}
							</td>
							<td>
								{#if spec.installed}
									<Button
										variant="destructive"
										icon="trash"
										disabled={busyId !== null}
										onclick={() => (confirmRemove = spec)}
									>
										{m.settings_replay_preview_remove()}
									</Button>
								{:else}
									<span class="text-faint">—</span>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</Table>
			{#if loading && specs.length === 0}
				<div class="flex items-center justify-center gap-2 px-3 py-4 text-muted">
					<Spinner size={14} />
					<span>{m.common_loading()}</span>
				</div>
			{/if}
		</TableBox>
	</Group>
{:else}
	<Group title={m.settings_replay_preview_manual_clients()}>
		<p class="px-0.5 pb-1 leading-[1.7] text-faint">
			{m.settings_replay_preview_manual_hint()}
		</p>

		<TableBox>
			<Table>
				<thead>
					<tr>
						<th style="width:120px">{m.settings_replay_preview_manual_backend()}</th>
						<th style="width:100px">{m.settings_replay_preview_manual_mc()}</th>
						<th>{m.settings_replay_preview_manual_instance()}</th>
						<th style="width:160px">{m.settings_replay_preview_manual_address()}</th>
						<th style="width:88px"></th>
					</tr>
				</thead>
				<tbody>
					{#each replayPreview.manualClients as entry, i (`${entry.instance}-${entry.address}-${i}`)}
						<tr>
							<td>{entry.backend === 'flashback' ? m.replays_kind_flashback() : m.replays_kind_replaymod()}</td>
							<td>{entry.minecraft}</td>
							<td class="text-muted">{entry.instance}</td>
							<td class="font-mono text-[12px]">{entry.address}</td>
							<td>
								<Button variant="destructive" icon="trash" onclick={() => removeManualClient(i)}>
									{m.common_remove()}
								</Button>
							</td>
						</tr>
					{/each}
				</tbody>
			</Table>
			{#if replayPreview.manualClients.length === 0}
				<p class="px-3 py-3 text-center text-muted">{m.settings_replay_preview_manual_empty()}</p>
			{/if}
		</TableBox>

		<div class="flex flex-wrap items-center gap-1.75 px-0.5 pt-2">
			<Select style="width:130px" bind:value={newBackend}>
				<option value="flashback">{m.replays_kind_flashback()}</option>
				<option value="replaymod">{m.replays_kind_replaymod()}</option>
			</Select>
			<TextInput
				style="width:92px"
				placeholder="26.1.2"
				bind:value={newMinecraft}
			/>
			<TextInput
				class="min-w-32 flex-1"
				placeholder={m.settings_replay_preview_manual_instance()}
				bind:value={newInstance}
			/>
			<TextInput
				style="width:150px"
				placeholder="127.0.0.1:7881"
				bind:value={newAddress}
			/>
			<Button icon="plus" disabled={!newMinecraft.trim() || !newAddress.trim()} onclick={addManualClient}>
				{m.settings_replay_preview_manual_add()}
			</Button>
		</div>
	</Group>
{/if}

{#if confirmRemove}
	<Dialog
		title={m.settings_replay_preview_remove_title()}
		width="420px"
		onclose={() => (confirmRemove = null)}
	>
		<p class="px-5 py-5 leading-[1.75]">
			{m.settings_replay_preview_remove_confirm({ name: confirmRemove.displayName })}
		</p>
		{#snippet footer()}
			<Button variant="destructive" onclick={() => void removeConfirmed()}>
				{m.settings_replay_preview_remove()}
			</Button>
			<Button onclick={() => (confirmRemove = null)}>{m.common_cancel()}</Button>
		{/snippet}
	</Dialog>
{/if}
