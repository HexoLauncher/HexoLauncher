<script lang="ts">
	import { Button, CheckRow, Field, Group, McText, Pill, SearchField, Select, Table, TableBox, TextInput, Textarea } from '$lib/ui';
	import Icon from '$lib/ui/Icon.svelte';
	import IconPicker from './IconPicker.svelte';
	import WindowShell from './WindowShell.svelte';
	import NavList from '$lib/ui/NavList.svelte';
	import Switch from '$lib/ui/Switch.svelte';
	import Dialog from '$lib/ui/Dialog.svelte';
	import VersionPicker from './VersionPicker.svelte';
	import ContentBrowser from './ContentBrowser.svelte';
	import ModpackUpdateDialog from './ModpackUpdateDialog.svelte';
	import ModDependencyDialog from './ModDependencyDialog.svelte';
	import ModVersionDialog from './ModVersionDialog.svelte';
	import ManualDownloadList from './ManualDownloadList.svelte';
	import InstanceReplays from './InstanceReplays.svelte';
	import * as api from '$lib/api';
	import type {
		ContentKind,
		FileEntry,
		GameLogLine,
		InstanceSettings,
		InstanceView,
		JavaInfo,
		LoaderKind,
		ModDetails,
		ModEntry,
		ModpackUpdateResult,
		ModUpdateEntry,
		BackupEntry,
		PackEntry,
		RunningGame,
		ServerEntry,
		WorldEntry,
		WorldGameMode
	} from '$lib/api';
	import { formatDuration, formatSize, formatTime, loaderLabel } from '$lib/format';
	import { stripMcText } from '$lib/mctext';
	import { onMount, untrack } from 'svelte';
	import type { Page } from '$lib/ui';
	import { m } from '$lib/paraglide/messages.js';

	let {
		baseDir,
		instance,
		onclose,
		onchanged
	}: {
		baseDir: string;
		instance: InstanceView;
		onclose: () => void;
		onchanged: (instance: InstanceView) => void;
	} = $props();

	const pages: Page[] = [
		{ id: 'general', label: m.editor_page_general(), icon: 'box' },
		{ id: 'console', label: m.editor_page_console(), icon: 'terminal' },
		{ id: 'version', label: m.editor_page_version(), icon: 'package' },
		{ id: 'mods', label: m.editor_page_mods(), icon: 'package' },
		{ id: 'resourcepacks', label: m.editor_page_resourcepacks(), icon: 'image' },
		{ id: 'shaderpacks', label: m.editor_page_shaderpacks(), icon: 'sun' },
		{ id: 'worlds', label: m.editor_page_worlds(), icon: 'globe' },
		{ id: 'servers', label: m.editor_page_servers(), icon: 'server' },
		{ id: 'screenshots', label: m.editor_page_screenshots(), icon: 'image' },
		{ id: 'replays', label: m.editor_page_replays(), icon: 'video' },
		{ id: 'backups', label: m.editor_page_backups(), icon: 'archive' },
		{ id: 'notes', label: m.editor_page_notes(), icon: 'notes' },
		{ id: 'logs', label: m.editor_page_logs(), icon: 'list' },
		{ id: 'settings', label: m.editor_page_settings(), icon: 'settings' }
	];

	const BROWSE_TITLES: Record<ContentKind, string> = {
		mod: m.editor_browse_mod(),
		resourcepack: m.editor_browse_resourcepack(),
		shader: m.editor_browse_shader()
	};

	const BROWSE_PAGES: Record<ContentKind, string> = {
		mod: 'mods',
		resourcepack: 'resourcepacks',
		shader: 'shaderpacks'
	};

	let page = $state('general');
	let status = $state('');
	let busy = $state('');
	let busyProgress = $state<{ done: number; total: number } | null>(null);

	$effect(() => {
		if (!busy) busyProgress = null;
	});

	function listenProgress() {
		return api.onInstallProgress((p) => {
			if (p.instanceName !== instance.id) return;
			busy = p.message;
			busyProgress = p.total > 1 ? { done: p.done, total: p.total } : null;
		});
	}


	let form = $state(untrack(() => ({
		name: instance.name,
		icon: instance.icon,
		group: instance.group,
		notes: instance.notes,
		javaPath: instance.javaPath,
		settings: { ...instance.settings } as InstanceSettings
	})));

	let iconImage = $state(untrack(() => instance.iconImage));

	let saved = $state(snapshot());
	const dirty = $derived(snapshot() !== saved);

	function snapshot() {
		return JSON.stringify({
			name: form.name,
			icon: form.icon,
			group: form.group,
			notes: form.notes,
			javaPath: form.javaPath,
			settings: form.settings
		});
	}


	let mods = $state<ModEntry[]>([]);
	let dependencyDialog = $state(false);
	let versionTarget = $state<ModEntry | null>(null);
	let modSearch = $state('');
	const visibleMods = $derived.by(() => {
		const query = modSearch.trim().toLowerCase();
		return query
			? mods.filter((mod) =>
				[mod.name, mod.fileName, mod.modId, mod.version].some((value) =>
					value.toLowerCase().includes(query)
				)
			)
			: mods;
	});
	let modUpdates = $state<ModUpdateEntry[]>([]);
	let resourcePacks = $state<PackEntry[]>([]);
	let shaderPacks = $state<PackEntry[]>([]);
	let worlds = $state<WorldEntry[]>([]);
	let servers = $state<ServerEntry[]>([]);
	let backups = $state<BackupEntry[]>([]);
	let selectedBackup = $state<string | null>(null);
	let restoreTarget = $state<BackupEntry | null>(null);
	let screenshots = $state<FileEntry[]>([]);
	let logFiles = $state<FileEntry[]>([]);
	let logFile = $state('');
	let logText = $state('');
	let javaCandidates = $state<JavaInfo[]>([]);

	const loaded: string[] = [];
	let pending = $state<string[]>([]);



	let output = $state.raw<GameLogLine[]>([]);
	let running = $state<RunningGame | null>(null);
	let outputEl = $state<HTMLDivElement | null>(null);
	let autoScroll = $state(true);
	let onlyErrors = $state(false);

	let selectedMod = $state<string | null>(null);
	let modInfo = $state<ModDetails | null>(null);
	let selectedPack = $state<string | null>(null);
	let selectedWorld = $state<string | null>(null);
	let worldSearch = $state('');
	let pendingDelete = $state<{
		kind: 'world' | 'resourcepacks' | 'shaderpacks';
		id: string;
		name: string;
	} | null>(null);
	let wrapLines = $state(true);
	let colorLog = $state(true);
	let logSearch = $state('');

	let versionDialog = $state<{
		mcVersion: string;
		loader: LoaderKind;
		loaderVersion: string;
	} | null>(null);

	let packUpdate = $state<ModpackUpdateResult | null>(null);
	let packDialog = $state(false);
	let modUpdateWarning = $state<'all' | 'one' | null>(null);


	let browse = $state<ContentKind | null>(null);

	const currentBackup = $derived(backups.find((b) => b.fileName === selectedBackup) ?? null);

	function backupReason(reason: string) {
		const key = `editor_backup_reason_${reason}` as keyof typeof m;
		const label = m[key] as unknown as (() => string) | undefined;
		return typeof label === 'function' ? label() : reason;
	}

	const title = $derived(pages.find((p) => p.id === page)?.label ?? '');

	function report(message: string) {
		status = message;
		setTimeout(() => {
			if (status === message) status = '';
		}, 5000);
	}

	function fail(prefix: string, e: unknown) {
		status = m.common_error_detail({ prefix, message: api.errorMessage(e) });
	}

	async function load(target: string, force = false) {
		if (loaded.includes(target) && !force) return;
		loaded.push(target);
		pending.push(target);
		try {
			switch (target) {
				case 'mods':
					mods = await api.listMods(baseDir, instance.id);
					if (selectedMod && !mods.some((mod) => mod.fileName === selectedMod)) selectedMod = null;
					break;
				case 'resourcepacks':
					resourcePacks = await api.listResourcePacks(baseDir, instance.id);
					if (!resourcePacks.some((p) => p.fileName === selectedPack)) selectedPack = null;
					break;
				case 'shaderpacks':
					shaderPacks = await api.listShaderPacks(baseDir, instance.id);
					if (!shaderPacks.some((p) => p.fileName === selectedPack)) selectedPack = null;
					break;
				case 'worlds':
					worlds = await api.listWorlds(baseDir, instance.id);
					if (!worlds.some((w) => w.folder === selectedWorld)) selectedWorld = null;
					break;
				case 'backups':
					backups = await api.listBackups(baseDir, instance.id);
					if (!backups.some((b) => b.fileName === selectedBackup)) selectedBackup = null;
					break;
				case 'servers':
					servers = await api.listServers(baseDir, instance.id);
					break;
				case 'screenshots':
					screenshots = await api.listScreenshots(baseDir, instance.id);
					break;
				case 'logs':
					logFiles = await api.listInstanceLogs(baseDir, instance.id);
					logFile = logFiles.find((f) => f.name === 'latest.log')?.name ?? logFiles[0]?.name ?? '';
					await openLog(logFile);
					break;
				case 'settings':
					javaCandidates = await api.detectJavaCandidates();
					break;
			}
		} catch (e) {
			loaded.splice(loaded.indexOf(target), 1);
			fail(m.editor_error_load(), e);
		} finally {
			pending.splice(pending.indexOf(target), 1);
		}
	}

	$effect(() => {
		selectedPack = null;
		load(page);
	});

	onMount(() => {
		const unlisteners: Array<() => void> = [];
		const track = (p: Promise<() => void>) => p.then((un) => unlisteners.push(un));


		track(
			api.onGameOutput((out) => {
				if (out.instanceName !== instance.id) return;
				appendOutput(out.lines);
			})
		);

		track(
			api.onGameStart((info) => {
				if (info.instanceName !== instance.id) return;
				output = [];
				running = info;
				loadOutput();
			})
		);
		track(api.onGameExit(() => refreshRunning()));

		loadOutput();
		refreshRunning();

		return () => unlisteners.forEach((un) => un());
	});

	const KEEP_LINES = 5000;
	let scrollQueued = false;

	function appendOutput(lines: GameLogLine[]) {
		if (lines.length === 0) return;

		const last = output.length ? output[output.length - 1].seq : 0;
		let merged: GameLogLine[];
		if (lines[0].seq > last) {
			merged = output.concat(lines);
		} else {

			const bySeq = new Map<number, GameLogLine>();
			for (const line of output) bySeq.set(line.seq, line);
			for (const line of lines) bySeq.set(line.seq, line);
			merged = [...bySeq.values()].sort((a, b) => a.seq - b.seq);
		}
		output = merged.length > KEEP_LINES ? merged.slice(-KEEP_LINES) : merged;

		if (autoScroll && outputEl && !scrollQueued) {
			scrollQueued = true;
			requestAnimationFrame(() => {
				scrollQueued = false;
				outputEl?.scrollTo(0, outputEl.scrollHeight);
			});
		}
	}

	async function loadOutput() {
		try {
			appendOutput(await api.gameLog(instance.id));
		} catch (e) {
			fail(m.editor_error_output(), e);
		}
	}

	async function refreshRunning() {
		try {
			const list = await api.runningInstances();
			running = list.find((r) => r.instanceName === instance.id) ?? null;
		} catch (e) {
			fail(m.editor_error_running(), e);
		}
	}

	async function stopGame() {
		try {
			await api.stopInstance(instance.id);
			report(m.editor_status_stop_requested());
		} catch (e) {
			fail(m.editor_error_stop(), e);
		}
	}

	function copyOutput() {
		navigator.clipboard?.writeText(output.map((line) => line.line).join('\n'));
	}

	async function clearOutput() {
		try {
			await api.clearGameLog(instance.id);
			output = [];
		} catch (e) {
			fail(m.editor_error_clear(), e);
		}
	}

	const visibleOutput = $derived(
		onlyErrors ? output.filter((line) => line.kind === 'stderr') : output
	);

	async function openLog(name: string) {
		logFile = name;
		logText = '';
		if (!name) return;
		try {
			logText = await api.readInstanceLog(baseDir, instance.id, name);
		} catch (e) {
			fail(m.editor_error_read_log(), e);
		}
	}

	const logLines = $derived(
		logText.split('\n').map((text) => ({
			text,
			level:
				text.includes('/ERROR]') || text.includes('/FATAL]')
					? 'error'
					: text.includes('/WARN]')
						? 'warn'
						: 'info'
		}))
	);

	const visibleLogLines = $derived.by(() => {
		const q = logSearch.trim().toLowerCase();
		if (!q) return logLines;
		return logLines.filter((line) => line.text.toLowerCase().includes(q));
	});

	async function save() {
		try {
			const updated = await api.saveInstanceMeta(baseDir, instance.id, {
				name: form.name,
				icon: form.icon,
				group: form.group,
				notes: form.notes,
				javaPath: form.javaPath,

				settings: $state.snapshot(form.settings)
			});
			saved = snapshot();
			onchanged(updated);
			report(m.editor_status_saved());
		} catch (e) {
			fail(m.editor_error_save(), e);
		}
	}

	async function saveAndClose() {
		if (dirty) await save();
		onclose();
	}

	async function openFolder(target: api.InstanceFolder) {
		try {
			await api.openInstanceFolder(baseDir, instance.id, target);
		} catch (e) {
			fail(m.editor_error_open_folder(), e);
		}
	}


	$effect(() => {
		const fileName = selectedMod;
		modInfo = null;
		if (!fileName) return;

		let stale = false;
		api
			.modDetails(baseDir, instance.id, fileName)
			.then((details) => {
				if (!stale) modInfo = details;
			})
			.catch((e) => {
				if (!stale) fail(m.editor_error_mod_details(), e);
			});
		return () => {
			stale = true;
		};
	});

	async function toggleMod(mod: ModEntry) {
		try {
			await api.setModEnabled(baseDir, instance.id, mod.fileName, !mod.enabled);
			if (selectedMod === mod.fileName) {
				selectedMod = mod.enabled ? `${mod.fileName}.disabled` : mod.fileName.replace(/\.disabled$/, '');
			}
			await load('mods', true);
		} catch (e) {
			fail(m.editor_error_toggle_mod(), e);
		}
	}

	async function backupFirst(reason: string) {
		let unlisten: (() => void) | undefined;
		try {
			unlisten = await listenProgress();
			await api.createBackup(baseDir, instance.id, reason);
			if (loaded.includes('backups')) await load('backups', true);
			return true;
		} catch (e) {
			fail(m.editor_error_backup(), e);
			return false;
		} finally {
			unlisten?.();
		}
	}

	async function createManualBackup() {
		if (busy) return;
		busy = m.editor_busy_backup();
		let unlisten: (() => void) | undefined;
		try {
			unlisten = await listenProgress();
			await api.createBackup(baseDir, instance.id, 'manual');
			await load('backups', true);
			report(m.editor_status_backup_created());
		} catch (e) {
			fail(m.editor_error_backup(), e);
		} finally {
			unlisten?.();
			busy = '';
		}
	}

	async function restoreBackup(entry: BackupEntry) {
		restoreTarget = null;
		busy = m.editor_busy_backup();
		try {
			const safety = await api.restoreBackup(baseDir, instance.id, entry.fileName);
			loaded.length = 0;
			await load('backups', true);
			report(m.editor_status_backup_restored({ file: safety }));
		} catch (e) {
			fail(m.editor_error_backup_restore(), e);
		} finally {
			busy = '';
		}
	}

	async function removeBackup(entry: BackupEntry) {
		try {
			await api.deleteBackup(baseDir, instance.id, entry.fileName);
			await load('backups', true);
			report(m.editor_status_backup_deleted());
		} catch (e) {
			fail(m.editor_error_backup_delete(), e);
		}
	}

	async function removeMod(fileName: string) {
		try {
			await api.deleteMod(baseDir, instance.id, fileName);
			await load('mods', true);
			report(m.editor_status_mod_removed({ file: fileName }));
		} catch (e) {
			fail(m.editor_error_remove_mod(), e);
		}
	}

	const WORLD_MODES: Record<WorldGameMode, string> = {
		survival: m.editor_world_mode_survival(),
		creative: m.editor_world_mode_creative(),
		adventure: m.editor_world_mode_adventure(),
		spectator: m.editor_world_mode_spectator(),
		unknown: m.editor_world_mode_unknown()
	};

	const activeShader = $derived(shaderPacks.find((p) => p.active) ?? null);
	const currentPack = $derived(
		(page === 'resourcepacks' ? resourcePacks : shaderPacks).find((p) => p.fileName === selectedPack) ?? null
	);
	const currentWorld = $derived(worlds.find((w) => w.folder === selectedWorld) ?? null);
	const worldsSize = $derived(worlds.reduce((sum, w) => sum + w.size, 0));
	const visibleWorlds = $derived.by(() => {
		const q = worldSearch.trim().toLowerCase();
		if (!q) return worlds;
		return worlds.filter((w) => stripMcText(w.name).toLowerCase().includes(q) || w.folder.toLowerCase().includes(q));
	});

	async function setShader(pack: PackEntry | null) {
		try {
			await api.setActiveShader(baseDir, instance.id, pack?.fileName ?? null);
			await load('shaderpacks', true);
			report(pack ? m.editor_status_shader_applied({ name: stripMcText(pack.name) }) : m.editor_status_shader_disabled());
		} catch (e) {
			fail(m.editor_error_shader(), e);
		}
	}

	async function openWorld(world: WorldEntry) {
		try {
			await api.openWorldFolder(baseDir, instance.id, world.folder);
		} catch (e) {
			fail(m.editor_error_open_folder(), e);
		}
	}

	async function confirmDelete() {
		const target = pendingDelete;
		if (!target) return;
		pendingDelete = null;
		try {
			if (target.kind === 'world') {
				await api.deleteWorld(baseDir, instance.id, target.id);
				await load('worlds', true);
			} else {
				await api.deletePack(baseDir, instance.id, target.kind, target.id);
				await load(target.kind, true);
			}
			report(m.editor_status_deleted({ name: stripMcText(target.name) }));
		} catch (e) {
			fail(m.editor_error_delete(), e);
		}
	}

	function requestModUpdates() {
		if (instance.isModpack) {
			modUpdateWarning = 'all';
		} else {
			checkUpdates();
		}
	}

	function requestModVersion() {
		if (instance.isModpack) {
			modUpdateWarning = 'one';
		} else {
			openModVersion();
		}
	}

	function openModVersion() {
		modUpdateWarning = null;
		versionTarget = mods.find((mod) => mod.fileName === selectedMod) ?? null;
	}

	async function checkUpdates() {
		modUpdateWarning = null;
		busy = m.editor_busy_check_updates();
		try {
			modUpdates = await api.checkModUpdates({ baseDir, instanceName: instance.id });
			report(
				modUpdates.length
					? m.editor_status_updates_found({ count: modUpdates.length })
					: m.editor_status_up_to_date()
			);
		} catch (e) {
			fail(m.editor_error_check_updates(), e);
		} finally {
			busy = '';
		}
	}

	async function applyUpdates(updates: ModUpdateEntry[]) {
		if (busy || updates.length === 0) return;
		const pending = [...updates];
		const failures: string[] = [];
		let completed = 0;
		busy = m.editor_busy_backup();
		if (!(await backupFirst('mod-update'))) {
			busy = '';
			return;
		}
		try {
			for (const [index, update] of pending.entries()) {
				busy = m.common_progress_count({
					message: m.editor_busy_update_mod({ name: update.name }),
					done: index + 1,
					total: pending.length
				});
				try {
					await api.applyModUpdate(baseDir, instance.id, update.id);
					modUpdates = modUpdates.filter((item) => item.id !== update.id);
					completed += 1;
				} catch (e) {
					failures.push(`${update.name}: ${api.errorMessage(e)}`);
				}
			}
			await load('mods', true);
			if (failures.length > 0) {
				status = m.common_error_detail({
					prefix: m.editor_status_mod_updates_partial({ updated: completed, failed: failures.length }),
					message: failures.join('; ')
				});
			} else if (pending.length === 1) {
				const update = pending[0];
				report(m.editor_status_mod_updated({ name: update.name, version: update.newVersion }));
			} else {
				report(m.editor_status_mod_updates_done({ count: completed }));
			}
		} finally {
			busy = '';
		}
	}


	async function reinstall(request?: { mcVersion: string; loader: LoaderKind; loaderVersion: string }) {
		versionDialog = null;
		if (request) {
			busy = m.editor_busy_backup();
			if (!(await backupFirst('version-change'))) {
				busy = '';
				return;
			}
		}
		busy = request ? m.editor_busy_install_version() : m.editor_busy_repair();

		let unlisten: (() => void) | undefined;
		try {
			unlisten = await listenProgress();

			const updated = request
				? await api.installInstance({
						baseDir,
						instanceName: instance.id,
						mcVersion: request.mcVersion,
						loader: request.loader,
						loaderVersion: request.loader === 'vanilla' ? null : request.loaderVersion || null
					})
				: await api.repairInstance(baseDir, instance.id);

			onchanged(updated);
			report(m.editor_status_done());
		} catch (e) {
			fail(m.editor_error_install(), e);
		} finally {
			unlisten?.();
			busy = '';
		}
	}

	async function pickIcon() {
		let picked: string | string[] | null;
		try {
			const { open } = await import('@tauri-apps/plugin-dialog');
			picked = await open({
				filters: [
					{ name: m.file_filter_image(), extensions: ['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp'] }
				]
			});
		} catch {
			return;
		}
		if (typeof picked !== 'string') return;
		try {
			iconImage = await api.setInstanceIconImage(baseDir, instance.id, picked);
			form.icon = 'custom';
		} catch (e) {
			fail(m.icon_error_set(), e);
		}
	}

	async function pickPack() {
		try {
			const { open } = await import('@tauri-apps/plugin-dialog');
			const picked = await open({
				filters: [{ name: m.file_filter_modpack(), extensions: ['mrpack', 'zip'] }]
			});
			return typeof picked === 'string' ? picked : null;
		} catch {
			status = m.editor_error_no_dialog_pack();
			return null;
		}
	}

	async function updatePackFromFile() {
		const packPath = await pickPack();
		if (!packPath) return;
		packDialog = false;
		await runPackUpdate(() => api.updateModpackFile(baseDir, instance.id, packPath));
	}

	async function runPackUpdate(task: () => Promise<ModpackUpdateResult>) {
		packDialog = false;
		busy = m.editor_busy_update_pack();
		let unlisten: (() => void) | undefined;
		try {
			unlisten = await listenProgress();

			const result = await task();
			onchanged(result.instance);
			packUpdate = result;
			report(m.editor_status_pack_updated());
		} catch (e) {
			fail(m.editor_error_update_pack(), e);
		} finally {
			unlisten?.();
			busy = '';
		}
	}

	const versionRows = $derived([
		{
			name: 'Minecraft',
			version: instance.versionId || m.editor_version_unknown(),
			note: m.editor_version_required()
		},
		...(instance.isModpack
			? [
					{
						name: m.editor_version_modpack(),
						version: instance.modpack?.versionName || m.editor_version_unrecorded(),
						note:
							instance.modpack?.platform === 'modrinth'
								? 'Modrinth'
								: instance.modpack?.platform === 'curseforge'
									? 'CurseForge'
									: m.editor_version_modpack_local()
					}
				]
			: []),
		...(instance.loader !== 'vanilla'
			? [
					{
						name: `${loaderLabel(instance.loader)} Loader`,
						version: instance.loaderVersion || m.editor_version_unrecorded(),
						note: m.editor_version_loader_note()
					}
				]
			: []),
		{
			name: 'Java',
			version: m.editor_version_java({ version: instance.javaVersion }),
			note: m.editor_version_runtime()
		},
	]);
</script>

{#snippet sideButtons(items: { label: string; disabled?: boolean; action: () => void }[])}
	<div class="flex w-34.5 shrink-0 flex-col gap-1 [&>button]:justify-start">
		{#each items as item (item.label)}
			<Button disabled={item.disabled} onclick={item.action}>
				{item.label}
			</Button>
		{/each}
	</div>
{/snippet}

{#snippet modDetails()}
	<div data-mod-details class="flex h-46 shrink-0 gap-3.5 rounded-lg border border-line bg-group p-3.5">
		{#if !modInfo}
			<span class="m-auto size-5 animate-spin rounded-full border-2 border-line border-t-brand"></span>
		{:else}
			{@const info = modInfo}
			{@const links = [
				{ label: m.editor_mod_homepage(), url: info.homepage },
				{ label: m.editor_mod_sources(), url: info.sources },
				{ label: m.editor_mod_issues(), url: info.issues }
			].filter((link) => link.url?.startsWith('http'))}
			<div class="grid size-16 shrink-0 place-items-center overflow-hidden rounded-md bg-deep text-faint">
				{#if info.icon}
					<img
						src={info.icon}
						alt=""
						class="size-full object-contain"
						onload={(e) => {
							const img = e.currentTarget as HTMLImageElement;
							if (img.naturalWidth <= 64) img.style.imageRendering = 'pixelated';
						}}
					/>
				{:else}
					<Icon name="package" size={28} />
				{/if}
			</div>

			<div class="flex min-w-0 flex-1 flex-col gap-1.5 overflow-y-auto pr-1">
				<div class="flex flex-wrap items-center gap-2">
					<span class="font-semibold text-ink">{info.name}</span>
					{#if info.version}
						<span class="font-mono text-[11.5px] text-muted">{info.version}</span>
					{/if}
					<Pill accent>{info.loader}</Pill>
					{#if !info.enabled}
						<Pill>{m.editor_mod_disabled()}</Pill>
					{/if}
				</div>
				<p class="text-[11.5px] text-faint">
					<span class="font-mono">{info.modId}</span> ·
					{m.editor_mod_file_info({ size: formatSize(info.size), time: formatTime(info.modified) })}
				</p>
				<p class="whitespace-pre-line" class:text-faint={!info.description}>
					{info.description ?? m.editor_mod_no_description()}
				</p>

				<dl class="mt-1 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-[12px]">
					{#if info.authors.length > 0}
						<dt class="text-muted">{m.editor_mod_authors()}</dt>
						<dd>{info.authors.join(', ')}</dd>
					{/if}
					{#if info.license}
						<dt class="text-muted">{m.editor_mod_license()}</dt>
						<dd>{info.license}</dd>
					{/if}
					{#if links.length > 0}
						<dt class="text-muted">{m.editor_mod_links()}</dt>
						<dd class="flex flex-wrap gap-2.5">
							{#each links as link (link.label)}
								<button
									type="button"
									class="cursor-pointer text-brand-fg hover:underline"
									title={link.url}
									onclick={() => api.openExternal(link.url!)}>{link.label}</button
								>
							{/each}
						</dd>
					{/if}
					{#if info.dependencies.length > 0}
						<dt class="text-muted">{m.editor_mod_dependencies()}</dt>
						<dd class="flex flex-wrap gap-1">
							{#each info.dependencies as dep, i (i)}
								<Pill class={dep.kind === 'incompatible' ? 'text-danger' : ''}>
									<span class="font-mono">{dep.modId}</span>
									{#if dep.version}<span class="text-faint">{dep.version}</span>{/if}
									{#if dep.kind === 'optional'}
										<span class="text-faint">· {m.editor_mod_dep_optional()}</span>
									{:else if dep.kind === 'incompatible'}
										<span>· {m.editor_mod_dep_incompatible()}</span>
									{/if}
								</Pill>
							{/each}
						</dd>
					{/if}
				</dl>
			</div>
		{/if}
	</div>
{/snippet}

<svelte:window
	onclick={(event) => {
		if (
			selectedMod &&
			event.target instanceof Element &&
			!event.target.closest('[data-mod-row], [data-mod-details]')
		) {
			selectedMod = null;
		}
	}}
/>

<WindowShell>
	<div class="flex min-h-0 flex-1">
		<NavList {pages} selected={page} onselect={(id) => (page = id)} />

		<div class="flex min-w-0 flex-1 flex-col">
			<div
				class="flex shrink-0 items-center gap-2.75 border-b border-line px-4.5 pb-3.25 pt-3.75 text-brand-fg"
			>
				<Icon name={pages.find((p) => p.id === page)?.icon ?? 'box'} size={19} />
				<h3>{title}</h3>
				{#if running}
					<span class="ml-auto text-[12px] text-brand-fg">{m.info_running_pid({ pid: running.pid })}</span>
				{:else if !instance.healthy}
					<span class="ml-auto text-[12px] text-warn">{m.editor_needs_repair()}</span>
				{/if}
			</div>

			<div class="flex min-h-0 flex-1 flex-col gap-2.5 px-4.5 pb-4.5 pt-3.5">
				{#if page === 'general'}
					<div class="flex items-start gap-3">
						<IconPicker
							icon={form.icon}
							image={iconImage}
							onselect={(choice) => (form.icon = choice)}
							onpickimage={pickIcon}
						/>

						<div class="min-w-0 flex-1 [--field-label:64px]">
							<Field label={m.common_name()} for="edit-name">
								<TextInput id="edit-name" bind:value={form.name} />
							</Field>
							<Field label={m.common_group()} for="edit-group">
								<TextInput id="edit-group" bind:value={form.group} placeholder={m.common_ungrouped()} />
							</Field>
						</div>
					</div>

					<Group title={m.editor_state()}>
						<Field label={m.editor_folder_name()} for="s1">
<span id="s1">{instance.id}</span>
						</Field>
						<Field label={m.editor_location()} for="s2">
							<span id="s2" class="overflow-hidden text-ellipsis font-mono text-[11.5px] text-muted"
								>{instance.dir}</span
							>
						</Field>
						<Field label={m.info_last_played()} for="s3">
<span id="s3">{formatTime(instance.lastPlayed)}</span>
						</Field>
						<Field label={m.info_total_time()} for="s4">
							<span id="s4">
								{m.editor_play_time_launches({
									duration: formatDuration(instance.playTimeSeconds),
									count: instance.launchCount
								})}
							</span>
						</Field>
						<Field label={m.info_mods()} for="s5">
<span id="s5">{m.common_item_count({ count: instance.modCount })}</span>
						</Field>
					</Group>

				{:else if page === 'console'}
					<div class="flex shrink-0 items-center gap-2.5">
						{#if running}
							<Pill accent>{m.info_running_pid({ pid: running.pid })}</Pill>
							<span class="text-muted">
								{running.online ? m.editor_online_mode() : m.editor_offline_mode()} · {running.playerName}
								· {formatTime(running.startedAt)}
							</span>
						{:else}
							<Pill>{m.editor_not_running()}</Pill>
						{/if}
						<span class="flex-1"></span>
						<Button variant="destructive" disabled={!running} onclick={stopGame}>
							{m.editor_stop_game()}
						</Button>
					</div>

					<div
						bind:this={outputEl}
						class="min-h-0 flex-1 overflow-auto rounded-lg border border-line bg-deep px-3.5 py-3
							font-mono text-[11.5px] leading-[1.6] text-[#cfd6da]"
					>
						{#each visibleOutput as line (line.seq)}
							<div
								class={wrapLines ? 'whitespace-pre-wrap' : 'whitespace-pre'}
								class:text-danger={colorLog && line.kind === 'stderr'}
							>{line.line}</div>
						{:else}
							<p class="py-6 text-center font-sans text-faint">{m.editor_no_output()}</p>
						{/each}
					</div>

					<div class="flex shrink-0 items-center gap-4.5">
						<CheckRow compact><input type="checkbox" bind:checked={autoScroll} />{m.editor_auto_scroll()}</CheckRow>
						<CheckRow compact><input type="checkbox" bind:checked={onlyErrors} />{m.editor_only_stderr()}</CheckRow>
						<CheckRow compact><input type="checkbox" bind:checked={wrapLines} />{m.editor_wrap_lines()}</CheckRow>
						<span class="flex-1"></span>
						<span class="text-faint">{m.editor_line_progress({ visible: visibleOutput.length, total: output.length })}</span>
						<Button disabled={output.length === 0} onclick={copyOutput}>
							{m.editor_copy()}
						</Button>
						<Button disabled={!!running || output.length === 0} onclick={clearOutput}>
							{m.editor_clear()}
						</Button>
					</div>

				{:else if page === 'version'}
					<div class="flex min-h-0 flex-1 gap-2.25">
						<TableBox>
							<Table>
								<thead>
									<tr><th style="width:34%">{m.common_name()}</th><th>{m.common_version()}</th><th style="width:110px">{m.editor_version_note()}</th></tr>
								</thead>
								<tbody>
									{#each versionRows as row (row.name)}
										<tr>
											<td>{row.name}</td>
											<td class="font-mono text-[11.5px]">{row.version}</td>
											<td class="text-muted">{row.note}</td>
										</tr>
									{/each}
								</tbody>
							</Table>
						</TableBox>
						{@render sideButtons([
							{
								label: m.editor_change_version(),
								action: () =>
									(versionDialog = {
										mcVersion: instance.versionId,
										loader: instance.loader,
										loaderVersion: instance.loaderVersion
									})
							},
							{ label: m.action_repair_reinstall(), action: () => reinstall() },
							{ label: m.editor_update_pack(), action: () => (packDialog = true) },
							{ label: m.folder_instance(), action: () => openFolder('instance') }
						])}
					</div>
				{:else if page === 'mods'}
					<SearchField
						class="shrink-0 bg-deep"
						placeholder={m.content_search_mod()}
						aria-label={m.content_search_mod()}
						bind:value={modSearch}
					/>
					{#if modUpdates.length > 0}
						<div class="flex max-h-[40%] min-h-0 shrink flex-col rounded-lg border border-line bg-deep p-2.5">
							<div class="mb-2 flex shrink-0 items-center justify-between gap-2.5">
								<p class="font-medium">{m.editor_mod_updates()}</p>
								<Button variant="primary" disabled={!!busy} onclick={() => applyUpdates(modUpdates)}>
									{m.editor_mod_update_all()}
								</Button>
							</div>
							<div class="flex min-h-0 flex-col gap-1 overflow-y-auto overscroll-contain">
								{#each modUpdates as update (update.id)}
									<div class="flex shrink-0 items-center gap-2.5">
										<span class="min-w-0 flex-1 overflow-hidden text-ellipsis whitespace-nowrap">
											{update.name}
											<span class="text-faint">
												{m.editor_mod_update_detail({
													from: update.currentVersion,
													to: update.newVersion,
													source: update.source
												})}
											</span>
										</span>
										<Button disabled={!!busy} onclick={() => applyUpdates([update])}>{m.common_update()}</Button>
									</div>
								{/each}
							</div>
						</div>
					{/if}

					<div class="flex min-h-0 flex-1 gap-2.25">
						<TableBox>
							<Table>
								<thead>
									<tr>
										<th style="width:28px"></th>
										<th style="width:34%">{m.common_name()}</th>
										<th>{m.common_version()}</th>
										<th>{m.editor_mod_file()}</th>
									</tr>
								</thead>
								<tbody>
									{#each visibleMods as mod (mod.fileName)}
										<tr
											data-mod-row
											class:selected={selectedMod === mod.fileName}
											onclick={() => (selectedMod = mod.fileName)}
										>
											<td>
												<input
													type="checkbox"
													checked={mod.enabled}
													aria-label={m.editor_mod_enable({ name: mod.name })}
													onclick={(e) => {
														e.stopPropagation();
														toggleMod(mod);
													}}
												/>
											</td>
											<td class:line-through={!mod.enabled} class:text-faint={!mod.enabled}
												>{mod.name}</td
											>
											<td class="text-muted">{mod.version || m.common_dash()}</td>
											<td class="text-muted">{mod.fileName}</td>
										</tr>
									{/each}
								</tbody>
							</Table>
							{#if pending.includes(page) && mods.length === 0}
								<p class="px-3 py-4 text-center text-muted" role="status">{m.common_loading()}</p>
							{:else if mods.length === 0}
								<p class="px-3 py-4 text-center text-muted">{m.editor_mods_empty()}</p>
							{:else if visibleMods.length === 0}
								<p class="px-3 py-4 text-center text-muted">{m.content_empty_mod()}</p>
							{/if}
						</TableBox>
						{@render sideButtons([
							{ label: m.editor_download_mods(), action: () => (browse = 'mod') },
							{ label: m.editor_check_updates(), disabled: mods.length === 0, action: requestModUpdates },
							{
								label: m.editor_mod_change_version(),
								disabled: !selectedMod,
								action: requestModVersion
							},
							{ label: m.editor_dependency_check(), action: () => (dependencyDialog = true) },
							{
								label: m.common_remove(),
								disabled: !selectedMod,
								action: () => selectedMod && removeMod(selectedMod)
							},
							{ label: m.common_reload(), action: () => load('mods', true) },
							{ label: m.editor_mods_folder(), action: () => openFolder('mods') }
						])}
					</div>

					{#if selectedMod}
						{@render modDetails()}
					{/if}

				{:else if page === 'resourcepacks' || page === 'shaderpacks'}
					{@const kind = page as 'resourcepacks' | 'shaderpacks'}
					{@const packs = kind === 'resourcepacks' ? resourcePacks : shaderPacks}
					{@const isShader = kind === 'shaderpacks'}

					<div class="flex min-h-0 flex-1 gap-2.25">
						<TableBox>
							<Table>
								<thead>
									<tr>
										<th style="width:28px"></th>
										<th style="width:44%">{m.common_name()}</th>
										<th style="width:80px">{m.editor_pack_type()}</th>
										<th style="width:90px">{m.editor_pack_size()}</th>
										<th>{m.editor_pack_modified()}</th>
									</tr>
								</thead>
								<tbody>
									{#each packs as pack (pack.path)}
										<tr
											class:selected={selectedPack === pack.fileName}
											title={pack.path}
											onclick={() => (selectedPack = pack.fileName)}
											ondblclick={() => isShader && !running && !pack.active && setShader(pack)}
										>
											<td>
												{#if pack.active}
													<Icon
														name="check"
														size={14}
														class="text-brand-fg"
													/>
												{/if}
											</td>
											<td class:font-semibold={pack.active}>
												<div class="flex min-w-0 items-center gap-2.5">
													<div class="grid size-10 shrink-0 place-items-center overflow-hidden rounded-md bg-deep text-faint">
														{#if pack.icon}
															<img src={pack.icon} alt="" class="size-full object-contain" />
														{:else}
															<Icon name={isShader ? 'sun' : 'image'} size={24} />
														{/if}
													</div>
													<McText text={pack.name} class="truncate" />
												</div>
											</td>
											<td class="text-muted">{pack.isFolder ? m.editor_pack_folder() : m.editor_pack_archive()}</td>
											<td class="text-muted">{formatSize(pack.size)}</td>
											<td class="text-muted">{formatTime(pack.modified)}</td>
										</tr>
									{/each}
								</tbody>
							</Table>
							{#if pending.includes(page) && packs.length === 0}
								<p class="px-3 py-4 text-center text-muted" role="status">{m.common_loading()}</p>
							{:else if packs.length === 0}
								<p class="px-3 py-4 text-center text-muted">
									{isShader ? m.editor_shaderpacks_empty() : m.editor_resourcepacks_empty()}
								</p>
							{/if}
						</TableBox>
						{@render sideButtons([
							{
								label: isShader ? m.editor_download_shaderpacks() : m.editor_download_resourcepacks(),
								action: () => (browse = isShader ? 'shader' : 'resourcepack')
							},
							...(isShader
								? [
										{
											label: m.editor_shader_apply(),
											disabled: !currentPack || currentPack.active || !!running,
											action: () => currentPack && setShader(currentPack)
										},
										{
											label: m.editor_shader_disable(),
											disabled: !activeShader || !!running,
											action: () => setShader(null)
										}
									]
								: []),
							{
								label: m.common_delete(),
								disabled: !currentPack,
								action: () =>
									currentPack &&
									(pendingDelete = { kind, id: currentPack.fileName, name: currentPack.name })
							},
							{ label: m.common_reload(), action: () => load(kind, true) },
							{ label: m.common_open_folder(), action: () => openFolder(kind) }
						])}
					</div>

				{:else if page === 'worlds'}
					<div class="flex shrink-0 items-center gap-2.5">
						<SearchField
							class="flex-1 bg-deep"
							placeholder={m.editor_world_search()}
							aria-label={m.editor_world_search()}
							bind:value={worldSearch}
						/>
						{#if worlds.length > 0}
							<span class="shrink-0 text-[11.5px] text-faint">
								{m.editor_world_summary({ count: worlds.length, size: formatSize(worldsSize) })}
							</span>
						{/if}
					</div>

					<div class="flex min-h-0 flex-1 gap-2.25">
						<TableBox class="flex flex-col gap-0.5 pt-1">
							{#each visibleWorlds as world (world.folder)}
								{@const selected = selectedWorld === world.folder}
								<button
									type="button"
									class="flex w-full cursor-pointer items-center gap-3 rounded-md border px-2.5 py-2 text-left transition-colors duration-150
										{selected ? 'border-brand-line bg-brand-soft' : 'border-transparent hover:bg-btn'}"
									title={world.path}
									onclick={() => (selectedWorld = world.folder)}
									ondblclick={() => openWorld(world)}
								>
									<div class="grid size-12 shrink-0 place-items-center overflow-hidden rounded-md bg-group text-faint">
										{#if world.icon}
											<img src={world.icon} alt="" class="size-full object-cover [image-rendering:pixelated]" />
										{:else}
											<Icon name="globe" size={22} />
										{/if}
									</div>

									<div class="flex min-w-0 flex-1 flex-col gap-0.5">
										<div class="flex min-w-0 items-center gap-1.5">
											<McText text={world.name} class="truncate font-semibold text-ink" />
											{#if world.hardcore}
												<Pill class="text-danger">{m.editor_world_hardcore()}</Pill>
											{:else if world.gameMode}
												<Pill accent={world.gameMode === 'creative'}>{WORLD_MODES[world.gameMode]}</Pill>
											{/if}
											{#if world.cheats}
												<Pill>{m.editor_world_cheats()}</Pill>
											{/if}
										</div>
										<p class="truncate text-[11.5px] text-faint">
											<span class="font-mono">{world.folder}</span>
											{#if world.version}
												· <span title={m.editor_world_version()}>{world.version}</span>
											{/if}
										</p>
									</div>

									<div class="flex shrink-0 flex-col items-end gap-0.5 text-[11.5px]">
										<span class="text-muted" title={m.editor_world_last_played()}>{formatTime(world.lastPlayed)}</span>
										<span class="text-faint" title={m.editor_world_size()}>{formatSize(world.size)}</span>
									</div>
								</button>
							{/each}
							{#if pending.includes(page) && worlds.length === 0}
								<p class="px-3 py-4 text-center text-muted" role="status">{m.common_loading()}</p>
							{:else if worlds.length === 0}
								<p class="px-3 py-4 text-center text-muted">{m.editor_worlds_empty()}</p>
							{:else if visibleWorlds.length === 0}
								<p class="px-3 py-4 text-center text-muted">{m.editor_worlds_no_match()}</p>
							{/if}
						</TableBox>
						<div class="flex w-34.5 shrink-0 flex-col gap-1">
							{@render sideButtons([
								{
									label: m.editor_world_open(),
									disabled: !currentWorld,
									action: () => currentWorld && openWorld(currentWorld)
								},
								{
									label: m.common_delete(),
									disabled: !currentWorld || !!running,
									action: () =>
										currentWorld &&
										(pendingDelete = { kind: 'world', id: currentWorld.folder, name: currentWorld.name })
								},
								{ label: m.common_reload(), action: () => load('worlds', true) },
								{ label: m.editor_world_saves_folder(), action: () => openFolder('saves') }
							])}
							{#if running}
								<p class="px-1 text-[11.5px] leading-normal text-faint">{m.editor_world_running()}</p>
							{/if}
						</div>
					</div>

				{:else if page === 'backups'}
					<p class="shrink-0 text-[11.5px] leading-normal text-faint">{m.editor_backups_hint()}</p>
					<div class="flex min-h-0 flex-1 gap-2.25">
						<TableBox>
							<Table>
								<thead>
									<tr>
										<th style="width:36%">{m.editor_backup_time()}</th>
										<th>{m.editor_backup_reason()}</th>
										<th style="width:90px">{m.editor_backup_size()}</th>
									</tr>
								</thead>
								<tbody>
									{#each backups as backup (backup.fileName)}
										<tr
											class="cursor-pointer {selectedBackup === backup.fileName ? 'bg-brand-soft' : ''}"
											onclick={() => (selectedBackup = backup.fileName)}
										>
											<td class="font-mono text-[11.5px]">{backup.createdAt.replace('_', ' ').replace(/-(\d\d)-(\d\d)$/, ':$1:$2')}</td>
											<td class="text-muted">{backupReason(backup.reason)}</td>
											<td class="text-muted">{formatSize(backup.size)}</td>
										</tr>
									{/each}
								</tbody>
							</Table>
							{#if pending.includes(page) && backups.length === 0}
								<p class="px-3 py-4 text-center text-muted" role="status">{m.common_loading()}</p>
							{:else if backups.length === 0}
								<p class="px-3 py-4 text-center text-muted">{m.editor_backups_empty()}</p>
							{/if}
						</TableBox>
						{@render sideButtons([
							{ label: m.editor_backup_create(), action: createManualBackup },
							{
								label: m.editor_backup_restore(),
								disabled: !currentBackup || !!running,
								action: () => (restoreTarget = currentBackup)
							},
							{
								label: m.common_delete(),
								disabled: !currentBackup,
								action: () => currentBackup && removeBackup(currentBackup)
							},
							{ label: m.common_reload(), action: () => load('backups', true) }
						])}
					</div>

				{:else if page === 'servers'}
					<div class="flex min-h-0 flex-1 gap-2.25">
						<TableBox>
							<Table>
								<thead>
									<tr>
										<th style="width:44px"></th>
										<th style="width:40%">{m.common_name()}</th>
										<th>{m.editor_server_address()}</th>
										<th style="width:90px">{m.editor_server_textures()}</th>
									</tr>
								</thead>
								<tbody>
									{#each servers as server (server.address + server.name)}
										<tr>
											<td>
												{#if server.icon}
													<img src={server.icon} alt="" class="size-6 rounded-sm" />
												{/if}
											</td>
											<td><McText text={server.name} /></td>
											<td class="font-mono text-[11.5px] text-muted">{server.address}</td>
											<td class="text-muted">{server.acceptTextures ? m.editor_server_accept() : m.editor_server_prompt()}</td>
										</tr>
									{/each}
								</tbody>
							</Table>
							{#if pending.includes(page) && servers.length === 0}
								<p class="px-3 py-4 text-center text-muted" role="status">{m.common_loading()}</p>
							{:else if servers.length === 0}
								<p class="px-3 py-4 text-center text-muted">
									{m.editor_servers_empty()}
								</p>
							{/if}
						</TableBox>
						{@render sideButtons([
							{ label: m.common_reload(), action: () => load('servers', true) },
							{ label: m.common_open_folder(), action: () => openFolder('minecraft') }
						])}
					</div>
				{:else if page === 'screenshots'}
					<div class="flex min-h-0 flex-1 gap-2.25">
						<TableBox>
							<Table>
								<thead>
									<tr><th style="width:55%">{m.editor_screenshot_name()}</th><th>{m.editor_screenshot_size()}</th><th>{m.editor_screenshot_taken()}</th></tr>
								</thead>
								<tbody>
									{#each screenshots as shot (shot.path)}
										<tr>
											<td>{shot.name}</td>
											<td class="text-muted">{formatSize(shot.size)}</td>
											<td class="text-muted">{formatTime(shot.modified)}</td>
										</tr>
									{/each}
								</tbody>
							</Table>
							{#if pending.includes(page) && screenshots.length === 0}
								<p class="px-3 py-4 text-center text-muted" role="status">{m.common_loading()}</p>
							{:else if screenshots.length === 0}
								<p class="px-3 py-4 text-center text-muted">{m.editor_screenshots_empty()}</p>
							{/if}
						</TableBox>
						{@render sideButtons([
							{ label: m.common_reload(), action: () => load('screenshots', true) },
							{ label: m.common_open_folder(), action: () => openFolder('screenshots') }
						])}
					</div>
				{:else if page === 'replays'}
					<InstanceReplays {baseDir} instanceId={instance.id} />

				{:else if page === 'notes'}
					<Textarea class="min-h-0 flex-1 p-2.5" bind:value={form.notes} placeholder={m.editor_notes_placeholder()} aria-label={m.editor_notes_aria()} />
				{:else if page === 'logs'}
					<div class="flex shrink-0 items-center gap-2.5">
						<Select value={logFile} onchange={(e) => openLog(e.currentTarget.value)} aria-label={m.editor_log_file()}>
							{#each logFiles as file (file.name)}
								<option value={file.name}>{m.editor_log_size({ name: file.name, size: formatSize(file.size) })}</option>
							{:else}
								<option value="">{m.editor_log_none()}</option>
							{/each}
						</Select>
						<SearchField
							class="bg-deep"
							placeholder={m.editor_log_search()}
							aria-label={m.editor_log_search()}
							bind:value={logSearch}
						>
							{#if logSearch}
								<span class="whitespace-nowrap text-faint">{m.common_line_count({ count: visibleLogLines.length })}</span>
							{/if}
						</SearchField>
						<span class="flex-1"></span>
						<Button onclick={() => load('logs', true)}>{m.common_reload()}</Button>
						<Button onclick={() => openFolder('logs')}>{m.action_folder()}</Button>
					</div>

					<div
						class="min-h-0 flex-1 overflow-auto rounded-lg border border-line bg-deep px-3.5 py-3
							font-mono text-[11.5px] leading-[1.6] text-[#cfd6da]"
					>
						{#each visibleLogLines as line, i (i)}
							<div
								class={wrapLines ? 'whitespace-pre-wrap' : 'whitespace-pre'}
								class:text-warn={colorLog && line.level === 'warn'}
								class:text-danger={colorLog && line.level === 'error'}
							>{line.text}</div>
						{:else}
							<p class="py-6 text-center font-sans text-faint">
								{logFile ? m.editor_log_empty_file() : m.editor_log_no_files()}
							</p>
						{/each}
					</div>

					<div class="flex shrink-0 items-center gap-4.5">
						<CheckRow compact><input type="checkbox" bind:checked={wrapLines} />{m.editor_wrap_lines()}</CheckRow>
						<CheckRow compact><input type="checkbox" bind:checked={colorLog} />{m.editor_color_log()}</CheckRow>
					</div>

				{:else}
					<div class="min-h-0 flex-1 overflow-y-auto pr-1">
						<Group title="Java">
							<Field label={m.editor_java_executable()} for="java-path">
								<div class="flex items-center gap-1.75">
									<Select class="min-w-0 flex-1" bind:value={form.javaPath}>
										<option value="">{m.editor_java_follow_launcher()}</option>
										{#each javaCandidates as java (java.path)}
											<option value={java.path}>{m.editor_java_option({ version: java.version, path: java.path })}</option>
										{/each}
										{#if form.javaPath && !javaCandidates.some((j) => j.path === form.javaPath)}
											<option value={form.javaPath}>{form.javaPath}</option>
										{/if}
									</Select>
									<Button onclick={() => load('settings', true)}>{m.settings_java_redetect()}</Button>
								</div>
							</Field>
							<p class="px-0.5 py-1 text-faint">{m.editor_java_required({ version: instance.javaVersion })}</p>
						</Group>

						<Group title={m.settings_memory()} disabled={!form.settings.overrideMemory}>
							{#snippet header()}
								<span class="ml-auto text-[11.5px] font-normal text-muted">
									<Switch label={m.editor_override()} bind:checked={form.settings.overrideMemory} />
								</span>
							{/snippet}
							<Field label={m.editor_min_memory()} for="mem-min">
								<div class="flex items-center gap-1.75">
									<TextInput id="mem-min" type="number" style="width:100px" bind:value={form.settings.minMemoryMb} />
									<span class="text-muted">{m.common_mib()}</span>
								</div>
							</Field>
							<Field label={m.editor_max_memory()} for="mem-max">
								<div class="flex items-center gap-1.75">
									<TextInput id="mem-max" type="number" style="width:100px" bind:value={form.settings.maxMemoryMb} />
									<span class="text-muted">{m.common_mib()}</span>
								</div>
							</Field>
						</Group>

						<Group title={m.settings_jvm_args()} disabled={!form.settings.overrideJvmArgs}>
							{#snippet header()}
								<span class="ml-auto text-[11.5px] font-normal text-muted">
									<Switch label={m.editor_override()} bind:checked={form.settings.overrideJvmArgs} />
								</span>
							{/snippet}
							<Field label={m.editor_jvm_args_field()} for="jvm-args">
								<TextInput id="jvm-args" bind:value={form.settings.jvmArgs} placeholder="-XX:+UseG1GC" />
							</Field>
						</Group>

						<Group title={m.settings_commands()} disabled={!form.settings.overrideCommands}>
							{#snippet header()}
								<span class="ml-auto text-[11.5px] font-normal text-muted">
									<Switch label={m.editor_override()} bind:checked={form.settings.overrideCommands} />
								</span>
							{/snippet}
							<Field label={m.settings_pre_launch()} for="pre">
								<TextInput id="pre" bind:value={form.settings.preLaunch} placeholder={m.settings_command_placeholder()} />
							</Field>
							<Field label={m.settings_post_exit()} for="post">
								<TextInput id="post" bind:value={form.settings.postExit} />
							</Field>
						</Group>
					</div>
				{/if}
			</div>
		</div>
	</div>

	{#snippet footer()}
		{#if status}
			<span class="mr-auto pl-1 text-muted" role="status">{status}</span>
		{/if}
		<Button disabled={!dirty} onclick={save}>{m.common_save()}</Button>
		<Button variant="primary" onclick={saveAndClose}>{m.common_close()}</Button>
	{/snippet}
</WindowShell>

{#if versionDialog}
	<Dialog title={m.editor_change_version_title()} width="720px" height="560px" onclose={() => (versionDialog = null)}>
		<div class="flex min-h-0 flex-1 flex-col gap-3 px-4.5 py-4">
			<VersionPicker
				bind:mcVersion={versionDialog.mcVersion}
				bind:loader={versionDialog.loader}
				bind:loaderVersion={versionDialog.loaderVersion}
				onError={(message) => (status = message)}
			/>
		</div>
		{#snippet footer()}
			<Button variant="primary" disabled={!versionDialog?.mcVersion} onclick={() => versionDialog && reinstall({ ...versionDialog })}>
				{m.common_install()}
			</Button>
			<Button onclick={() => (versionDialog = null)}>{m.common_cancel()}</Button>
		{/snippet}
	</Dialog>
{/if}

{#if restoreTarget}
	{@const target = restoreTarget}
	<Dialog title={m.editor_backup_restore_title()} width="460px" onclose={() => (restoreTarget = null)}>
		<div class="flex flex-col gap-2 px-4.5 py-4 leading-[1.7]">
			<p>{m.editor_backup_restore_confirm({ time: target.createdAt.replace('_', ' ') })}</p>
			<p class="text-muted">{m.editor_backup_restore_repair()}</p>
		</div>
		{#snippet footer()}
			<Button onclick={() => restoreBackup(target)}>{m.editor_backup_restore()}</Button>
			<Button variant="primary" onclick={() => (restoreTarget = null)}>{m.common_cancel()}</Button>
		{/snippet}
	</Dialog>
{/if}

{#if modUpdateWarning}
	<Dialog title={m.editor_mod_update_warning_title()} width="460px" onclose={() => (modUpdateWarning = null)}>
		<div class="flex flex-col gap-2 px-4.5 py-4 leading-[1.7]">
			<p>{m.editor_mod_update_warning()}</p>
			<p class="text-muted">{m.editor_mod_update_warning_hint()}</p>
		</div>
		{#snippet footer()}
			{#if modUpdateWarning === 'one'}
				<Button onclick={openModVersion}>{m.editor_mod_change_version_continue()}</Button>
			{:else}
				<Button onclick={checkUpdates}>{m.editor_mod_update_warning_continue()}</Button>
			{/if}
			<Button variant="primary" onclick={() => (modUpdateWarning = null)}>{m.common_cancel()}</Button>
		{/snippet}
	</Dialog>
{/if}

{#if versionTarget}
	<ModVersionDialog
		{baseDir}
		{instance}
		mod={versionTarget}
		beforeCommit={() => backupFirst('mod-update')}
		onclose={() => (versionTarget = null)}
		onupdated={async (fileName) => {
			const name = versionTarget?.name ?? fileName;
			versionTarget = null;
			selectedMod = fileName;
			await load('mods', true);
			report(m.editor_status_mod_version_changed({ name, file: fileName }));
		}}
	/>
{/if}

{#if dependencyDialog}
	<ModDependencyDialog {baseDir} instanceId={instance.id} onclose={() => (dependencyDialog = false)} />
{/if}

{#if packDialog}
	<ModpackUpdateDialog
		{baseDir}
		{instance}
		onclose={() => (packDialog = false)}
		onupdate={runPackUpdate}
		onlocal={updatePackFromFile}
	/>
{/if}

{#if packUpdate}
	{@const result = packUpdate}
	<Dialog title={m.editor_pack_updated_title()} width="560px" height="480px" onclose={() => (packUpdate = null)}>
		<div class="flex min-h-0 flex-1 flex-col gap-3 overflow-auto px-4.5 py-4">
			<p>
				{m.editor_pack_updated_to()} <b>{result.instance.versionId || instance.versionId}</b>
				{#if result.instance.loader !== 'vanilla'}
					/ {loaderLabel(result.instance.loader)} {result.instance.loaderVersion}
				{/if}
			</p>

			{#if result.manualDownloads.length > 0}
				<ManualDownloadList
					{baseDir}
					instanceId={result.instance.id}
					items={result.manualDownloads}
					onerror={(message) => (status = message)}
				/>
			{/if}

			{#if result.removedFiles.length > 0}
				<details>
					<summary class="cursor-pointer">{m.editor_pack_removed({ count: result.removedFiles.length })}</summary>
					<ul class="mt-1 flex flex-col gap-0.5 font-mono text-[11px] text-muted">
						{#each result.removedFiles as file (file)}
							<li>{file}</li>
						{/each}
					</ul>
				</details>
			{/if}

			{#if result.preservedFiles.length > 0}
				<details open>
					<summary class="cursor-pointer">{m.editor_pack_preserved({ count: result.preservedFiles.length })}</summary>
					<ul class="mt-1 flex flex-col gap-0.5 break-all font-mono text-[11px] text-muted">
						{#each result.preservedFiles as file (file)}
							<li>{file}</li>
						{/each}
					</ul>
				</details>
			{/if}

			{#if result.skipped.length > 0}
				<details>
					<summary class="cursor-pointer">{m.editor_pack_skipped({ count: result.skipped.length })}</summary>
					<ul class="mt-1 flex flex-col gap-0.5 font-mono text-[11px] text-muted">
						{#each result.skipped as file (file)}
							<li>{file}</li>
						{/each}
					</ul>
				</details>
			{/if}

			{#if result.manualDownloads.length === 0 && result.removedFiles.length === 0 && result.preservedFiles.length === 0 && result.skipped.length === 0}
				<p class="text-muted">{m.editor_pack_nothing_manual()}</p>
			{/if}
		</div>
		{#snippet footer()}
			<Button variant="primary" onclick={() => (packUpdate = null)}>{m.common_close()}</Button>
		{/snippet}
	</Dialog>
{/if}

{#if browse}
	{@const kind = browse}
	<Dialog title={BROWSE_TITLES[kind]} width="940px" height="660px" onclose={() => (browse = null)}>
		<div class="flex min-h-0 flex-1 flex-col px-4.5 py-4">
			<ContentBrowser
				{baseDir}
				{instance}
				{kind}
				oninstalled={(fileName) => {
					load(BROWSE_PAGES[kind], true);
					report(m.editor_status_added({ file: fileName }));
				}}
			/>
		</div>
	</Dialog>
{/if}

{#if pendingDelete}
	{@const target = pendingDelete}
	<Dialog title={m.common_delete()} width="420px" onclose={() => (pendingDelete = null)}>
		<p class="px-5 py-5 leading-[1.75]">
			{target.kind === 'world'
				? m.editor_world_delete_confirm({ name: stripMcText(target.name) })
				: m.editor_pack_delete_confirm({ name: stripMcText(target.name) })}
		</p>
		{#snippet footer()}
			<Button variant="destructive" onclick={confirmDelete}>{m.common_delete()}</Button>
			<Button onclick={() => (pendingDelete = null)}>{m.common_cancel()}</Button>
		{/snippet}
	</Dialog>
{/if}

{#if busy}
	<div class="fixed inset-0 z-100 grid place-items-center bg-scrim backdrop-blur-[3px]">
		<div
			class="flex items-center gap-3 rounded-xl border border-line bg-window px-6 py-5 shadow-lg"
			role="status"
		>
			<span class="size-5 shrink-0 animate-spin rounded-full border-2 border-line border-t-brand"></span>
			<div class="flex min-w-72 flex-col gap-2">
				<span>
					{busyProgress
						? m.common_progress_count({ message: busy, done: busyProgress.done, total: busyProgress.total })
						: busy}
				</span>
				{#if busyProgress}
					<div class="h-1.5 overflow-hidden rounded-full bg-btn">
						<div
							class="h-full rounded-full bg-brand transition-[width] duration-150"
							style="width:{Math.min(100, (busyProgress.done / busyProgress.total) * 100)}%"
						></div>
					</div>
				{/if}
			</div>
		</div>
	</div>
{/if}
