<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import { Button, Dialog, Field, Select, Spinner, TextInput } from '$lib/ui';
	import Icon from '$lib/ui/Icon.svelte';
	import BlueprintFields from './BlueprintFields.svelte';
	import * as api from '$lib/api';
	import type { Blueprint, FileDropEvent, SchematicFile } from '$lib/api';
	import { handleAuthError, isRelease } from '$lib/blueprints.svelte';
	import {
		MAX_BLUEPRINT_IMAGES,
		applyAutoName,
		blueprintFormatOf,
		classifyBlueprintDrop,
		collectValidatedImages,
		fileNameOf,
		hasUnsavedUpload,
		isBlueprintPath,
		stemFromBlueprintPath,
		uploadBlockReason,
		type ValidatedImage
	} from '$lib/blueprintUpload';
	import { suppressModpackDrop } from '$lib/modpackDrop';
	import { app } from '$lib/state.svelte';
	import { formatSize } from '$lib/format';
	import { buildTree, type TreeDir } from '$lib/schematicTree';
	import { m } from '$lib/paraglide/messages.js';

	const SOURCES: ['file' | 'instance', () => string][] = [
		['file', m.blueprint_source_file],
		['instance', m.blueprint_source_instance]
	];

	let {
		initialPath = '',
		initialVersion = '',
		onclose,
		onuploaded
	}: {
		initialPath?: string;
		initialVersion?: string;
		onclose: () => void;
		onuploaded: (blueprint: Blueprint) => void;
	} = $props();

	// svelte-ignore state_referenced_locally
	const initialName = stemFromBlueprintPath(initialPath);
	// svelte-ignore state_referenced_locally
	const initialMinVersion = isRelease(initialVersion) ? initialVersion : '';

	// svelte-ignore state_referenced_locally
	let path = $state(initialPath);
	// svelte-ignore state_referenced_locally
	let source = $state<'file' | 'instance'>(
		initialPath || app.instances.length === 0 ? 'file' : 'instance'
	);
	let pickedFile = $state('');
	let instanceId = $state(app.selectedId ?? app.instances[0]?.id ?? '');
	let instanceFiles = $state<SchematicFile[] | null>(null);
	let autoVersion = $state('');
	let fileQuery = $state('');
	const matchedFiles = $derived.by(() => {
		const needle = fileQuery.trim().toLowerCase();
		const list = instanceFiles ?? [];
		return needle ? list.filter((f) => f.relPath.toLowerCase().includes(needle)) : list;
	});
	const fileTree = $derived(buildTree(matchedFiles));
	const expanded = new SvelteSet<string>();
	const searching = $derived(!!fileQuery.trim());

	function toggleDir(dirPath: string) {
		if (searching || locked) return;
		if (expanded.has(dirPath)) expanded.delete(dirPath);
		else expanded.add(dirPath);
	}

	let name = $state(initialName);
	let userEditedName = $state(false);
	let description = $state('');
	let tags = $state<string[]>([]);
	let mcVersionMin = $state(initialMinVersion);
	let mcVersionMax = $state('');
	let images = $state<ValidatedImage[]>([]);

	let busy = $state('');
	let error = $state('');
	let dropNotice = $state('');
	let imageNotices = $state<string[]>([]);
	let dragging = $state(false);
	/** 藍圖本體已上傳成功但截圖尚未完成時的狀態；重試絕不再上傳本體。 */
	let uploaded = $state<Blueprint | null>(null);
	let screenshotError = $state('');
	let confirmingClose = $state(false);
	let fields = $state<ReturnType<typeof BlueprintFields>>();

	const locked = $derived(!!busy || !!uploaded);
	const fileName = $derived(path ? fileNameOf(path) : '');
	const fileFormat = $derived(blueprintFormatOf(path));
	const validFile = $derived(isBlueprintPath(path));
	const versionIssue = $derived(fields?.versionError() ?? '');
	const blockReason = $derived(uploadBlockReason(validFile, versionIssue));
	const disabledReason = $derived(
		blockReason === 'missing_file'
			? m.blueprint_validation_missing_file()
			: blockReason === 'version_error'
				? versionIssue
				: ''
	);
	const dirty = $derived(
		hasUnsavedUpload({
			path,
			initialPath,
			name,
			initialName,
			userEditedName,
			description,
			tagsCount: tags.length,
			mcVersionMin,
			initialMinVersion,
			autoVersion,
			mcVersionMax,
			imagesCount: images.length
		})
	);

	const instance = $derived(app.instances.find((i) => i.id === instanceId) ?? null);

	$effect(() => {
		if (source === 'instance' && instanceId) {
			const id = instanceId;
			// 只追蹤 source 與 instanceId，避免載入時重設名稱／檔案把其他狀態捲進相依。
			untrack(() => {
				void loadInstance(id);
			});
		}
	});

	let mounted = true;
	let imageQueue: Promise<void> = Promise.resolve();

	onMount(() => {
		mounted = true;
		const releaseModpackDrop = suppressModpackDrop();
		let active = true;
		let unlisten: (() => void) | undefined;

		api
			.onFileDrop((event) => {
				if (active) handleDropEvent(event);
			})
			.then((un) => {
				if (active) unlisten = un;
				else un();
			})
			.catch(() => {});

		return () => {
			mounted = false;
			active = false;
			unlisten?.();
			releaseModpackDrop();
		};
	});

	function setFilePath(nextPath: string) {
		path = nextPath;
		name = applyAutoName(name, userEditedName, nextPath);
	}

	let seq = 0;
	async function loadInstance(id: string) {
		const current = ++seq;
		instanceFiles = null;
		fileQuery = '';
		expanded.clear();
		setFilePath('');
		pickedFile = '';
		let found: SchematicFile[] = [];
		try {
			found = await api.listSchematics(app.baseDir, id);
		} catch (e) {
			error = api.errorMessage(e);
		}
		if (current !== seq) return;
		instanceFiles = found;
		applyInstanceVersion();
	}

	function applyInstanceVersion() {
		const version = instance?.versionId ?? '';
		if (!isRelease(version)) return;
		if (!mcVersionMin.trim() || mcVersionMin === autoVersion) {
			mcVersionMin = version;
			autoVersion = version;
		}
	}

	function selectInstanceFile(relPath: string) {
		pickedFile = relPath;
		const nextPath = instanceFiles?.find((f) => f.relPath === pickedFile)?.path ?? '';
		setFilePath(nextPath);
		dropNotice = '';
		error = '';
	}

	function setSource(next: 'file' | 'instance') {
		if (source === next || locked) return;
		source = next;
		setFilePath('');
		pickedFile = '';
		dropNotice = '';
		error = '';
	}

	function clearFile() {
		if (locked) return;
		setFilePath('');
		pickedFile = '';
		dropNotice = '';
	}

	async function pickFile() {
		if (locked) return;
		try {
			const { open } = await import('@tauri-apps/plugin-dialog');
			const chosen = await open({
				filters: [{ name: m.blueprint_file_filter(), extensions: ['litematic', 'schem'] }]
			});
			if (typeof chosen === 'string') {
				setFilePath(chosen);
				dropNotice = '';
				error = '';
			}
		} catch {
			error = m.common_no_dialog();
		}
	}

	function addImagePaths(paths: string[]) {
		if (!paths.length || locked) return;
		const task = imageQueue.then(async () => {
			if (!mounted || locked) return;
			const result = await collectValidatedImages(
				images.map((i) => i.path),
				paths,
				(p) => api.blueprintReadImage(p),
				MAX_BLUEPRINT_IMAGES
			);
			// 驗證期間若已開始上傳或關閉，不可再把截圖塞進清單。
			if (!mounted || locked) return;
			const existing = new Set(images.map((i) => i.path));
			const room = Math.max(0, MAX_BLUEPRINT_IMAGES - images.length);
			const toAdd: ValidatedImage[] = [];
			let extraOverflow = 0;
			for (const item of result.added) {
				if (existing.has(item.path)) continue;
				if (toAdd.length >= room) {
					extraOverflow++;
					continue;
				}
				existing.add(item.path);
				toAdd.push(item);
			}
			if (toAdd.length) {
				images = [...images, ...toAdd];
			}
			const notices: string[] = [];
			for (const item of result.rejected) {
				const msg = api.errorMessage(item.error);
				notices.push(msg.includes(item.name) ? msg : `${item.name}：${msg}`);
			}
			const totalOverflow = result.overflow + extraOverflow;
			if (totalOverflow > 0) {
				notices.push(
					m.blueprint_screenshots_overflow({
						count: totalOverflow,
						max: MAX_BLUEPRINT_IMAGES
					})
				);
			}
			imageNotices = notices;
		});
		imageQueue = task.catch(() => {});
		return task;
	}

	async function pickImages() {
		if (locked) return;
		try {
			const { open } = await import('@tauri-apps/plugin-dialog');
			const chosen = await open({
				multiple: true,
				filters: [{ name: m.file_filter_image(), extensions: ['png', 'jpg', 'jpeg', 'webp'] }]
			});
			const picked = Array.isArray(chosen) ? chosen : typeof chosen === 'string' ? [chosen] : [];
			if (picked.length) await addImagePaths(picked);
		} catch {
			error = m.common_no_dialog();
		}
	}

	function removeImage(targetPath: string) {
		if (locked) return;
		images = images.filter((img) => img.path !== targetPath);
		imageNotices = [];
	}

	function handleDropEvent(event: FileDropEvent) {
		if (locked) {
			dragging = false;
			return;
		}
		switch (event.type) {
			case 'enter':
				if (event.paths.length > 0) dragging = true;
				break;
			case 'over':
				break;
			case 'leave':
				dragging = false;
				break;
			case 'drop': {
				dragging = false;
				if (event.paths.length === 0) return;
				const classified = classifyBlueprintDrop(event.paths);
				const notices: string[] = [];

				if (classified.blueprint) {
					source = 'file';
					pickedFile = '';
					setFilePath(classified.blueprint);
					error = '';
				} else if (classified.extraBlueprints.length > 1) {
					notices.push(m.blueprint_drop_multiple_files());
				}

				if (classified.unsupported.length > 0) {
					notices.push(
						m.blueprint_drop_unsupported({
							files: classified.unsupported.join(m.common_list_separator())
						})
					);
				}

				dropNotice = notices.join(' ');
				if (classified.images.length > 0) {
					void addImagePaths(classified.images);
				}
				break;
			}
		}
	}

	async function uploadScreenshots(target: Blueprint) {
		busy = m.blueprint_busy_images();
		screenshotError = '';
		try {
			const updated = await api.blueprintAddImages(
				target.id,
				images.map((i) => i.path)
			);
			busy = '';
			onuploaded(updated);
		} catch (e) {
			handleAuthError(e);
			screenshotError = api.errorMessage(e);
			busy = '';
		}
	}

	async function submit() {
		if (busy) return;
		if (uploaded) {
			await uploadScreenshots(uploaded);
			return;
		}
		error = fields?.versionError() ?? '';
		if (error || !validFile) return;

		confirmingClose = false;
		busy = m.blueprint_busy_uploading();
		let created: Blueprint;
		try {
			created = await api.blueprintUpload({
				path,
				name: name.trim(),
				description,
				tags,
				mcVersionMin: mcVersionMin.trim(),
				mcVersionMax: mcVersionMax.trim()
			});
		} catch (e) {
			handleAuthError(e);
			error = api.errorMessage(e);
			busy = '';
			return;
		}

		uploaded = created;
		if (images.length) {
			await uploadScreenshots(created);
			return;
		}
		busy = '';
		onuploaded(created);
	}

	function canClose(): boolean {
		if (busy) return false;
		if (uploaded) return true;
		// 確認條顯示期間不可再按 Escape／X 直接捨棄，只能點明確的捨棄按鈕。
		if (confirmingClose) return false;
		if (dirty) {
			confirmingClose = true;
			return false;
		}
		return true;
	}

	function finishClose() {
		if (uploaded) onuploaded(uploaded);
		else onclose();
	}

	function requestClose() {
		if (canClose()) finishClose();
	}
</script>

{#snippet branch(node: TreeDir, depth: number)}
	{#each node.dirs as dir (dir.path)}
		{@const open = searching || expanded.has(dir.path)}
		<button
			type="button"
			class="flex w-full items-center gap-1.5 rounded-md py-1.25 pr-2 text-left transition-colors duration-150 hover:bg-hover disabled:opacity-50"
			style="padding-left:{depth * 16 + 6}px"
			aria-expanded={open}
			title={dir.path}
			disabled={locked}
			onclick={() => toggleDir(dir.path)}
		>
			<Icon
				name="chevron"
				size={12}
				class="shrink-0 text-faint transition-transform duration-150 {open ? 'rotate-90' : ''}"
			/>
			<Icon name="folder" size={14} class="shrink-0 text-muted" />
			<span class="min-w-0 flex-1 truncate">{dir.name}</span>
			<span class="shrink-0 text-[11.5px] text-faint">
				{m.blueprint_folder_count({ count: dir.count })}
			</span>
		</button>
		{#if open}
			{@render branch(dir, depth + 1)}
		{/if}
	{/each}
	{#each node.files as f (f.relPath)}
		{@const active = pickedFile === f.relPath}
		<button
			type="button"
			class="flex w-full items-center gap-1.5 rounded-md py-1.25 pr-2 text-left transition-colors duration-150 disabled:opacity-50
				{active ? 'bg-brand-soft text-ink shadow-[inset_2px_0_0_var(--color-brand)]' : 'hover:bg-hover'}"
			style="padding-left:{depth * 16 + 6}px"
			aria-pressed={active}
			title={f.relPath}
			disabled={locked}
			onclick={() => selectInstanceFile(f.relPath)}
		>
			<span class="w-3 shrink-0"></span>
			<Icon name="blocks" size={14} class="shrink-0 text-muted" />
			<span class="min-w-0 flex-1 truncate">{f.name}</span>
			<span class="shrink-0 text-[11.5px] text-faint">{formatSize(f.size)}</span>
		</button>
	{/each}
{/snippet}

<Dialog title={m.blueprint_upload_title()} width="580px" canclose={canClose} onclose={finishClose}>
	<div
		class="relative flex min-h-0 flex-1 flex-col overflow-y-auto px-5 py-4"
		aria-busy={!!busy}
	>
		<Field label={m.blueprint_file()}>
			<div class="flex gap-1" role="group" aria-label={m.blueprint_file()}>
				{#each SOURCES as [id, label] (id)}
					<button
						type="button"
						class="rounded-full px-3 py-0.75 text-[12px] font-medium transition-colors duration-150 disabled:opacity-40
							{source === id ? 'bg-brand-soft text-brand-fg' : 'bg-btn text-muted not-disabled:hover:bg-btn-hi not-disabled:hover:text-ink'}"
						aria-pressed={source === id}
						disabled={locked || (id === 'instance' && app.instances.length === 0)}
						onclick={() => setSource(id)}
					>
						{label()}
					</button>
				{/each}
			</div>
		</Field>

		{#if source === 'file'}
			<Field label="" for="bp-file" class="items-start!">
				<div class="flex min-w-0 flex-col gap-1">
					{#if path}
						<div
							class="flex items-center gap-2.5 rounded-lg border px-3 py-2 transition-colors duration-150
								{dragging ? 'border-brand-line bg-brand-soft' : 'border-line bg-deep'}"
						>
							<Icon name="blocks" size={18} class="shrink-0 text-brand-fg" />
							<div class="min-w-0 flex-1">
								<div class="flex items-center gap-1.5">
									<span class="truncate font-medium text-ink" title={path}>{fileName}</span>
									{#if fileFormat}
										<span
											class="shrink-0 rounded-sm bg-btn px-1.5 py-px font-mono text-[10.5px] text-muted uppercase"
										>
											{fileFormat}
										</span>
									{/if}
								</div>
							</div>
							<Button id="bp-file" disabled={locked} onclick={pickFile}>
								{m.blueprint_file_replace()}
							</Button>
							<Button
								icon="close"
								disabled={locked}
								aria-label={m.blueprint_file_clear()}
								title={m.blueprint_file_clear()}
								onclick={clearFile}
							></Button>
						</div>
					{:else}
						<button
							id="bp-file"
							type="button"
							disabled={locked}
							onclick={pickFile}
							class="flex flex-col items-center justify-center gap-1 rounded-lg border border-dashed px-4 py-4 text-center transition-colors duration-150 disabled:opacity-50
								{dragging
								? 'border-brand-line bg-brand-soft text-brand-fg'
								: 'border-line bg-deep text-muted hover:border-line-hi hover:text-ink'}"
						>
							<Icon name="upload" size={18} />
							<span class="font-medium">
								{dragging ? m.blueprint_drop_release() : m.blueprint_drop_prompt()}
							</span>
							<span class="text-[11.5px] text-faint">{m.blueprint_drop_hint()}</span>
						</button>
					{/if}
					{#if !validFile}
						<p class="text-[11.5px] text-muted">{m.blueprint_validation_missing_file()}</p>
					{/if}
					{#if dropNotice}
						<p class="text-[11.5px] leading-[1.5] text-danger" role="alert">{dropNotice}</p>
					{/if}
				</div>
			</Field>
		{:else}
			<Field label={m.blueprint_instance()} for="bp-instance">
				<Select id="bp-instance" bind:value={instanceId} disabled={locked}>
					{#each app.instances as inst (inst.id)}
						<option value={inst.id}>{inst.name} ({inst.versionId})</option>
					{/each}
				</Select>
			</Field>
			<Field label="" for="bp-instance-file" class="items-start!">
				{#if instanceFiles === null}
					<span class="flex items-center gap-2 text-muted">
						<Spinner />{m.blueprint_loading_files()}
					</span>
				{:else if instanceFiles.length === 0}
					<span class="text-faint">{m.blueprint_instance_no_files()}</span>
				{:else}
					<div class="flex min-w-0 flex-col gap-1.5">
						<TextInput
							id="bp-instance-file"
							bind:value={fileQuery}
							disabled={locked}
							onkeydown={(e) => {
								if (e.key === 'Escape' && fileQuery) {
									e.preventDefault();
									e.stopPropagation();
									fileQuery = '';
								}
							}}
							placeholder={m.blueprint_search_files()}
							aria-label={m.blueprint_search_files()}
						/>
						<div
							class="h-40 overflow-y-auto rounded-md border border-line bg-deep p-1"
							aria-label={m.blueprint_pick_instance_file()}
						>
							{#if matchedFiles.length}
								{@render branch(fileTree, 0)}
							{:else}
								<p class="px-2 py-3 text-center text-faint">{m.blueprint_files_no_match()}</p>
							{/if}
						</div>
						{#if !validFile}
							<p class="text-[11.5px] text-muted">{m.blueprint_validation_missing_file()}</p>
						{/if}
						{#if dropNotice}
							<p class="text-[11.5px] leading-[1.5] text-danger" role="alert">{dropNotice}</p>
						{/if}
					</div>
				{/if}
			</Field>
		{/if}

		<BlueprintFields
			bind:this={fields}
			bind:name
			bind:description
			bind:tags
			bind:mcVersionMin
			bind:mcVersionMax
			disabled={locked}
			onnameinput={() => (userEditedName = true)}
			namePlaceholder={stemFromBlueprintPath(path) || m.blueprint_name_from_file()}
			minPlaceholder={m.blueprint_version_from_file()}
		/>

		<Field label={m.blueprint_screenshots()} class="items-start!">
			<div class="flex min-w-0 flex-col gap-1.5">
				<div class="flex items-center justify-between text-[11.5px] text-faint">
					<span>{m.blueprint_screenshots_hint()}</span>
					<span class="shrink-0 font-medium text-muted">
						{images.length} / {MAX_BLUEPRINT_IMAGES}
					</span>
				</div>

				<div class="grid grid-cols-[repeat(auto-fill,minmax(92px,1fr))] gap-2">
					{#each images as image (image.path)}
						<div
							class="group relative aspect-[16/10] overflow-hidden rounded-md border border-line bg-deep"
							title={image.name}
						>
							<img
								src={image.preview}
								alt={image.name}
								class="size-full object-cover"
							/>
							<button
								type="button"
								disabled={locked}
								aria-label={m.blueprint_remove_screenshot({ name: image.name })}
								title={m.common_remove()}
								onclick={() => removeImage(image.path)}
								class="absolute top-1 right-1 grid size-5.5 place-items-center rounded-sm bg-scrim text-white transition-colors duration-150 hover:bg-danger disabled:opacity-40"
							>
								<Icon name="close" size={12} />
							</button>
						</div>
					{/each}

					{#if images.length < MAX_BLUEPRINT_IMAGES}
						<button
							type="button"
							disabled={locked}
							onclick={pickImages}
							aria-label={m.blueprint_add_screenshots()}
							class="flex aspect-[16/10] flex-col items-center justify-center gap-1 rounded-md border border-dashed border-line bg-deep px-1 text-[11.5px] text-muted transition-colors duration-150 hover:border-line-hi hover:text-ink disabled:opacity-40"
						>
							<Icon name="plus" size={16} />
							<span class="truncate">{m.blueprint_add_screenshot_tile()}</span>
						</button>
					{/if}
				</div>

				{#if imageNotices.length > 0}
					<div class="flex flex-col gap-0.5 text-[11.5px] leading-[1.5] text-danger" role="alert">
						{#each imageNotices as notice, i (i)}
							<p>{notice}</p>
						{/each}
					</div>
				{/if}
			</div>
		</Field>
	</div>

	<!-- 放在捲動區外，表單捲到哪裡都看得到失敗原因。 -->
	{#if uploaded && screenshotError}
		<div class="shrink-0 border-t border-line bg-danger-soft px-5 py-2.5 leading-[1.6]" role="alert">
			<p class="font-medium text-ink">{m.blueprint_partial_upload_title({ name: uploaded.name })}</p>
			<p class="text-[12px] text-danger">{screenshotError}</p>
		</div>
	{:else if error}
		<p class="shrink-0 border-t border-line px-5 py-2.5 leading-[1.6] text-danger" role="alert">{error}</p>
	{/if}

	{#snippet footer()}
		{#if confirmingClose}
			<span class="mr-auto text-[12px] text-ink" role="alert">
				{m.blueprint_close_confirm()}
			</span>
			<Button onclick={() => (confirmingClose = false)}>{m.blueprint_close_keep()}</Button>
			<Button variant="destructive" onclick={onclose}>{m.blueprint_close_discard()}</Button>
		{:else if uploaded}
			{#if busy}
				<span class="mr-auto flex items-center gap-2 text-muted"><Spinner />{busy}</span>
			{/if}
			<Button
				variant="primary"
				icon="refresh"
				disabled={!!busy}
				onclick={() => uploaded && uploadScreenshots(uploaded)}
			>
				{m.blueprint_retry_screenshots()}
			</Button>
			<Button disabled={!!busy} onclick={() => uploaded && onuploaded(uploaded)}>
				{m.blueprint_finish_without_screenshots()}
			</Button>
		{:else}
			{#if busy}
				<span class="mr-auto flex items-center gap-2 text-muted"><Spinner />{busy}</span>
			{:else if disabledReason}
				<span
					class="mr-auto min-w-0 truncate text-[12px] {blockReason === 'version_error'
						? 'text-danger'
						: 'text-muted'}"
					title={disabledReason}
				>
					{disabledReason}
				</span>
			{/if}
			<Button
				variant="primary"
				icon="upload"
				disabled={!!busy || !!disabledReason}
				title={disabledReason || undefined}
				onclick={submit}
			>
				{m.blueprint_upload()}
			</Button>
			<Button disabled={!!busy} onclick={requestClose}>{m.common_cancel()}</Button>
		{/if}
	{/snippet}
</Dialog>
