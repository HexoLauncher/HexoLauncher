<script lang="ts">
	import { getVersion } from '@tauri-apps/api/app';
	import { check, type Update } from '@tauri-apps/plugin-updater';
	import { Button, Spinner } from '$lib/ui';
	import Icon from '$lib/ui/Icon.svelte';
	import UpdateDialog from '$lib/components/UpdateDialog.svelte';
	import WindowShell from '$lib/components/WindowShell.svelte';
	import * as api from '$lib/api';
	import { closeSelf } from '$lib/windows';
	import { m } from '$lib/paraglide/messages.js';

	const REPO = 'https://github.com/HexoLauncher/HexoLauncher';
	const LINKS = [
		{ icon: 'link-github', label: m.about_source, url: REPO },
		{ icon: 'notes', label: m.about_release_notes, url: `${REPO}/releases` },
		{ icon: 'info', label: m.about_report_issue, url: `${REPO}/issues` }
	] as const;

	let version = $state('');
	let paths = $state<api.Paths | null>(null);
	let checking = $state(false);
	let upToDate = $state(false);
	let update = $state<Update | null>(null);
	let error = $state('');

	getVersion()
		.then((v) => (version = v))
		.catch(() => {});
	api
		.resolvePaths()
		.then((p) => (paths = p))
		.catch((e) => (error = api.errorMessage(e)));

	const folders = $derived<{ label: string; path: string; target: api.LauncherFolder }[]>(
		paths
			? [
					{ label: m.about_data_dir(), path: paths.baseDir, target: 'base' },
					{ label: m.about_store_dir(), path: paths.storeDir, target: 'store' }
				]
			: []
	);

	async function checkUpdate() {
		checking = true;
		upToDate = false;
		error = '';
		try {
			update = await check();
			upToDate = !update;
		} catch (e) {
			error = m.about_update_failed({ message: api.errorMessage(e) });
		} finally {
			checking = false;
		}
	}

	async function run(action: () => Promise<void>) {
		error = '';
		try {
			await action();
		} catch (e) {
			error = api.errorMessage(e);
		}
	}
</script>

<svelte:head><title>{m.window_about()}</title></svelte:head>

<WindowShell>
	<div class="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-6 py-5">
		<div class="flex items-center gap-4">
			<img src="/favicon.svg" alt="" width="60" height="60" class="shrink-0" />
			<div class="min-w-0">
				<h1 class="text-[20px] font-bold tracking-[-0.3px]">{m.app_name()}</h1>
				<p class="leading-[1.7] text-muted">{m.app_tagline()}</p>
			</div>
		</div>

		<div class="flex items-center gap-3 rounded-lg border border-line bg-deep px-3.5 py-2.5">
			<div class="min-w-0 flex-1">
				<p class="font-medium text-ink select-text">
					{version ? m.app_version({ version }) : m.app_name()}
				</p>
				<p class="text-[11.5px] text-faint" role="status">
					{checking ? m.about_checking() : upToDate ? m.about_up_to_date() : ''}
				</p>
			</div>
			<Button icon={checking ? undefined : 'refresh'} disabled={checking} onclick={checkUpdate}>
				{#if checking}<Spinner />{/if}
				{m.about_check_update()}
			</Button>
		</div>

		<div class="flex flex-wrap gap-1.75">
			{#each LINKS as link (link.url)}
				<Button icon={link.icon} title={link.url} onclick={() => run(() => api.openExternal(link.url))}>
					{link.label()}
				</Button>
			{/each}
		</div>

		{#if folders.length}
			<dl class="flex flex-col gap-1 text-[12px]">
				{#each folders as folder (folder.target)}
					<div class="flex items-center gap-2">
						<dt class="w-16 shrink-0 text-muted">{folder.label}</dt>
						<dd class="min-w-0 flex-1 truncate font-mono text-faint select-text" title={folder.path}>
							{folder.path}
						</dd>
						<button
							type="button"
							class="grid size-7 shrink-0 place-items-center rounded-md text-muted transition-colors duration-150 hover:bg-btn hover:text-ink"
							title={m.common_open_folder()}
							aria-label="{m.common_open_folder()}：{folder.label}"
							onclick={() => run(() => api.openLauncherFolder(folder.target))}
						>
							<Icon name="folder" size={14} />
						</button>
					</div>
				{/each}
			</dl>
		{/if}

		{#if error}
			<p class="leading-[1.6] text-danger" role="alert">{error}</p>
		{/if}

		<div class="mt-auto text-[11.5px] leading-[1.7] text-faint">
			<p>{m.about_license()}</p>
			<p>{m.about_disclaimer()}</p>
		</div>
	</div>

	{#snippet footer()}
		<Button variant="primary" onclick={closeSelf}>{m.common_close()}</Button>
	{/snippet}
</WindowShell>

{#if update}
	<UpdateDialog {update} onclose={() => (update = null)} />
{/if}
