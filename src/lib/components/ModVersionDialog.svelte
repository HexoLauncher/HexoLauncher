<script lang="ts">
	import { onMount } from 'svelte';
	import Dialog from '$lib/ui/Dialog.svelte';
	import { Button, CheckRow, Select } from '$lib/ui';
	import ModInstallPlanDialog from './ModInstallPlanDialog.svelte';
	import * as api from '$lib/api';
	import type { ContentVersion, InstanceView, ModEntry, ModInstallPlan, ModSource } from '$lib/api';
	import { formatDate } from '$lib/format';
	import { m } from '$lib/paraglide/messages.js';

	let {
		baseDir,
		instance,
		mod,
		beforeCommit,
		onupdated,
		onclose
	}: {
		baseDir: string;
		instance: InstanceView;
		mod: ModEntry;
		beforeCommit: () => Promise<boolean>;
		onupdated: (fileName: string) => void;
		onclose: () => void;
	} = $props();

	const PLATFORM_LABELS: Record<string, string> = {
		modrinth: 'Modrinth',
		curseforge: 'CurseForge'
	};
	const KIND_LABELS: Record<string, string> = {
		beta: m.release_beta(),
		alpha: m.release_alpha()
	};

	let source = $state<ModSource | null>(null);
	let versions = $state<ContentVersion[]>([]);
	let versionId = $state('');
	let loading = $state(true);
	let includeOptional = $state(false);
	let preparing = $state(false);
	let committing = $state(false);
	let plan = $state<ModInstallPlan | null>(null);
	let status = $state('');
	let disposed = false;

	const picked = $derived(versions.find((v) => v.id === versionId) ?? null);

	onMount(() => {
		load();
		return () => {
			disposed = true;
			if (plan) api.discardModInstall(plan.id).catch(() => {});
		};
	});

	async function load() {
		try {
			const found = await api.identifyMod(baseDir, instance.id, mod.fileName);
			if (disposed) return;
			if (!found) {
				status = m.mod_version_unknown_source();
				return;
			}
			source = found;
			versions = await api.listContentVersions({
				platform: found.platform,
				kind: 'mod',
				projectId: found.projectId,
				mcVersion: instance.versionId,
				loader: instance.loader
			});
			const newer =
				versions.find(
					(v) => v.downloadable && v.releaseType === 'release' && v.id !== found.versionId
				) ?? versions.find((v) => v.downloadable && v.id !== found.versionId);
			versionId =
				(newer ?? versions.find((v) => v.id === found.versionId) ?? versions[0])?.id ?? '';
			if (versions.length === 0) status = m.content_no_compatible_version();
		} catch (e) {
			if (!disposed) status = api.errorMessage(e);
		} finally {
			loading = false;
		}
	}

	function versionLabel(v: ContentVersion) {
		const parts = [v.name];
		if (KIND_LABELS[v.releaseType]) parts.push(KIND_LABELS[v.releaseType]);
		if (v.published) parts.push(formatDate(v.published));
		if (v.id === source?.versionId) parts.push(m.mod_version_current());
		if (!v.downloadable) parts.push(m.content_not_downloadable());
		return parts.join(' · ');
	}

	async function prepare() {
		if (!source || !picked || preparing) return;
		preparing = true;
		status = '';
		try {
			const prepared = await api.prepareModInstall({
				baseDir,
				instanceName: instance.id,
				platform: source.platform,
				projectId: source.projectId,
				versionId: picked.id,
				includeOptional,
				replaceFile: mod.fileName
			});
			if (disposed) await api.discardModInstall(prepared.id);
			else plan = prepared;
		} catch (e) {
			status = api.errorMessage(e);
		} finally {
			preparing = false;
		}
	}

	function cancelPlan() {
		if (committing || !plan) return;
		const id = plan.id;
		plan = null;
		api.discardModInstall(id).catch((e) => (status = api.errorMessage(e)));
	}

	async function confirmPlan() {
		if (!plan || committing) return;
		const current = plan;
		committing = true;
		try {
			if (!(await beforeCommit())) {
				cancelPlan();
				return;
			}
			const installed = await api.commitModInstall(current.id);
			plan = null;
			onupdated(installed.fileName);
		} catch (e) {
			plan = null;
			status = api.errorMessage(e);
		} finally {
			committing = false;
		}
	}
</script>

<Dialog
	title={m.mod_version_title({ name: mod.name })}
	width="560px"
	onclose={() => !preparing && !committing && onclose()}
>
	<div class="flex flex-col gap-3 px-5 py-4">
		<p class="text-muted">
			{m.mod_version_installed({ version: mod.version || mod.fileName })}
			{#if source}
				<span class="text-faint">· {PLATFORM_LABELS[source.platform]}</span>
			{/if}
		</p>
		<label class="flex min-w-0 items-center gap-2 text-muted">
			{m.common_version()}
			<Select
				class="min-w-0 flex-1"
				bind:value={versionId}
				disabled={loading || preparing || versions.length === 0}
			>
				{#if loading}
					<option value="">{m.common_loading_versions()}</option>
				{/if}
				{#each versions as v (v.id)}
					<option value={v.id}>{versionLabel(v)}</option>
				{/each}
			</Select>
		</label>
		<CheckRow compact>
			<input type="checkbox" bind:checked={includeOptional} disabled={preparing} />
			{m.content_include_optional()}
		</CheckRow>
		{#if preparing || status}
			<p class="break-words text-muted" role="status">
				{preparing ? m.content_preparing_mods() : status}
			</p>
		{/if}
	</div>
	{#snippet footer()}
		<Button disabled={preparing} onclick={onclose}>{m.common_cancel()}</Button>
		<Button
			variant="primary"
			disabled={!picked || !picked.downloadable || preparing || loading}
			onclick={prepare}
		>
			{m.mod_version_apply()}
		</Button>
	{/snippet}
</Dialog>

{#if plan}
	<ModInstallPlanDialog
		{plan}
		{committing}
		title={m.mod_version_plan_title()}
		confirmLabel={m.common_update()}
		oncancel={cancelPlan}
		onconfirm={confirmPlan}
	/>
{/if}
