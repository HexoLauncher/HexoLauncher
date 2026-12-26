import { userEvent } from '@vitest/browser/context';
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { Blueprint, FileDropEvent, InstanceView } from '$lib/api';
import { m } from '$lib/paraglide/messages.js';
import { isModpackDropSuppressed } from '$lib/modpackDrop';
import { app } from '$lib/state.svelte';

const {
	onFileDropMock,
	unlistenMock,
	blueprintUploadMock,
	blueprintAddImagesMock,
	blueprintReadImageMock,
	listSchematicsMock,
	listVersionsMock
} = vi.hoisted(() => ({
	onFileDropMock: vi.fn<(handler: (event: FileDropEvent) => void) => Promise<() => void>>(),
	unlistenMock: vi.fn<() => void>(),
	blueprintUploadMock: vi.fn(),
	blueprintAddImagesMock: vi.fn(),
	blueprintReadImageMock: vi.fn(),
	listSchematicsMock: vi.fn(),
	listVersionsMock: vi.fn()
}));

vi.mock('$lib/api', () => ({
	onFileDrop: onFileDropMock,
	blueprintUpload: blueprintUploadMock,
	blueprintAddImages: blueprintAddImagesMock,
	blueprintReadImage: blueprintReadImageMock,
	listSchematics: listSchematicsMock,
	listVersions: listVersionsMock,
	errorMessage: (e: unknown) => (e instanceof Error ? e.message : String(e))
}));

import BlueprintUploadDialog from './BlueprintUploadDialog.svelte';

function makeBlueprint(overrides: Partial<Blueprint> = {}): Blueprint {
	return {
		id: '0b6f6a1e-2c2f-4a57-9b7e-3f7c1d2a9e10',
		owner: { uuid: 'u1', username: 'Steve' },
		name: 'Sugar Farm',
		description: '',
		format: 'litematic',
		tags: [],
		mcVersions: { min: null, max: null },
		dataVersion: null,
		size: null,
		totalBlocks: null,
		file: { name: 'Sugar Farm.litematic', size: 100, sha256: 'abc' },
		cover: { url: null, source: null, imageId: null },
		render: { status: 'pending', url: null, error: null, mcVersion: null },
		images: [],
		downloadCount: 0,
		viewCount: 0,
		likeCount: 0,
		favoriteCount: 0,
		viewer: null,
		createdAt: '2026-01-01T00:00:00Z',
		updatedAt: '2026-01-01T00:00:00Z',
		...overrides
	};
}

describe('BlueprintUploadDialog', () => {
	let emitDrop: ((event: FileDropEvent) => void) | null = null;

	beforeEach(() => {
		emitDrop = null;
		onFileDropMock.mockReset();
		unlistenMock.mockReset();
		blueprintUploadMock.mockReset();
		blueprintAddImagesMock.mockReset();
		blueprintReadImageMock.mockReset();
		listSchematicsMock.mockReset();
		listVersionsMock.mockReset();

		onFileDropMock.mockImplementation(async (handler) => {
			emitDrop = handler;
			return unlistenMock;
		});
		listSchematicsMock.mockResolvedValue([]);
		listVersionsMock.mockResolvedValue({
			latestRelease: '1.21.4',
			latestSnapshot: '1.21.4',
			versions: [
				{ id: '1.21.4', versionType: 'release', releaseTime: '2025-01-01' },
				{ id: '1.20.1', versionType: 'release', releaseTime: '2024-01-01' }
			]
		});
		blueprintReadImageMock.mockResolvedValue('data:image/png;base64,iVBORw0KGgo=');
	});

	afterEach(() => {
		app.instances = [];
		app.selectedId = null;
		app.baseDir = '';
	});

	function dispatchDrop(event: FileDropEvent) {
		expect(emitDrop).not.toBeNull();
		emitDrop!(event);
		flushSync();
	}

	it('shows disabled reason when missing file, suppresses ModpackDrop while open, and sets file + auto name on drop', async () => {
		const onclose = vi.fn();
		const onuploaded = vi.fn();
		const screen = render(BlueprintUploadDialog, { onclose, onuploaded });

		await vi.waitFor(() => expect(emitDrop).not.toBeNull());
		expect(isModpackDropSuppressed()).toBe(true);

		const uploadBtn = screen.getByRole('button', { name: m.blueprint_upload(), exact: true });
		await expect.element(uploadBtn).toBeDisabled();
		await expect.element(uploadBtn).toHaveAttribute('title', m.blueprint_validation_missing_file());

		// 拖入 .litematic 檔案會設為檔案並自動填入名稱，上傳按鈕隨即啟用
		dispatchDrop({ type: 'drop', paths: ['C:\\Builds\\Sugar Farm.litematic'] });
		await expect.element(screen.getByText('Sugar Farm.litematic')).toBeVisible();
		await expect.element(screen.getByLabelText(m.common_name())).toHaveValue('Sugar Farm');
		await expect.element(uploadBtn).toBeEnabled();

		screen.unmount();
		expect(isModpackDropSuppressed()).toBe(false);
		expect(unlistenMock).toHaveBeenCalledTimes(1);
	});

	it('keeps dialog open on screenshot failure and retries screenshots without re-uploading blueprint', async () => {
		const created = makeBlueprint();
		const withImages = makeBlueprint({
			images: [{ id: 'img-1', url: 'http://example/img.png', width: 100, height: 100 }]
		});
		blueprintUploadMock.mockResolvedValue(created);
		blueprintAddImagesMock
			.mockRejectedValueOnce(new Error('network blip'))
			.mockResolvedValueOnce(withImages);

		const onclose = vi.fn();
		const onuploaded = vi.fn();
		const screen = render(BlueprintUploadDialog, {
			initialPath: 'C:\\Builds\\Sugar Farm.litematic',
			onclose,
			onuploaded
		});

		await vi.waitFor(() => expect(emitDrop).not.toBeNull());

		// 拖入一張截圖
		dispatchDrop({ type: 'drop', paths: ['C:\\Shots\\preview.png'] });
		await vi.waitFor(() => expect(blueprintReadImageMock).toHaveBeenCalledTimes(1));
		await expect.element(screen.getByText('1 / 10')).toBeVisible();

		// 第一次送出：藍圖成功、截圖失敗 -> 對話框維持開啟並顯示重試與略過
		await screen.getByRole('button', { name: m.blueprint_upload(), exact: true }).click();
		await vi.waitFor(() => expect(blueprintAddImagesMock).toHaveBeenCalledTimes(1));
		expect(blueprintUploadMock).toHaveBeenCalledTimes(1);
		expect(onuploaded).not.toHaveBeenCalled();

		const retryBtn = screen.getByRole('button', { name: m.blueprint_retry_screenshots() });
		const finishBtn = screen.getByRole('button', {
			name: m.blueprint_finish_without_screenshots()
		});
		await expect.element(retryBtn).toBeVisible();
		await expect.element(finishBtn).toBeVisible();

		// 點擊重試截圖：只呼叫 blueprintAddImages，絕不再呼叫 blueprintUpload
		await retryBtn.click();
		await vi.waitFor(() => expect(onuploaded).toHaveBeenCalledTimes(1));
		expect(blueprintUploadMock).toHaveBeenCalledTimes(1);
		expect(blueprintAddImagesMock).toHaveBeenCalledTimes(2);
		expect(onuploaded).toHaveBeenCalledWith(withImages);
	});

	it('closes untouched form immediately and asks confirmation when closing with unsaved input', async () => {
		const onclose = vi.fn();
		const onuploaded = vi.fn();
		const screen = render(BlueprintUploadDialog, { onclose, onuploaded });

		await vi.waitFor(() => expect(emitDrop).not.toBeNull());

		// 未修改直接取消 -> 立即關閉
		await screen.getByRole('button', { name: m.common_cancel() }).click();
		expect(onclose).toHaveBeenCalledTimes(1);

		screen.unmount();

		// 有輸入後按取消 -> 在對話框內詢問確認
		onclose.mockReset();
		const screen2 = render(BlueprintUploadDialog, { onclose, onuploaded });
		await vi.waitFor(() => expect(emitDrop).not.toBeNull());

		dispatchDrop({ type: 'drop', paths: ['C:\\Builds\\Tower.schem'] });
		await screen2.getByRole('button', { name: m.common_cancel() }).click();
		expect(onclose).not.toHaveBeenCalled();
		await expect.element(screen2.getByText(m.blueprint_close_confirm())).toBeVisible();

		// 確認條顯示期間再按 X 或 Escape 都不可直接捨棄
		await screen2.getByRole('button', { name: m.common_close(), exact: true }).click();
		expect(onclose).not.toHaveBeenCalled();
		await userEvent.keyboard('{Escape}');
		expect(onclose).not.toHaveBeenCalled();
		await expect.element(screen2.getByText(m.blueprint_close_confirm())).toBeVisible();

		await screen2.getByRole('button', { name: m.blueprint_close_discard() }).click();
		expect(onclose).toHaveBeenCalledTimes(1);
	});

	it('disables upload and explains why when min version is higher than max version', async () => {
		const screen = render(BlueprintUploadDialog, {
			initialPath: 'C:\\Builds\\Sugar Farm.litematic',
			onclose: vi.fn(),
			onuploaded: vi.fn()
		});

		await vi.waitFor(() => expect(emitDrop).not.toBeNull());
		const minSelect = screen.getByLabelText(m.blueprint_version_min());
		const maxSelect = screen.getByLabelText(m.blueprint_version_max());
		await vi.waitFor(() =>
			expect(minSelect.element().querySelectorAll('option').length).toBeGreaterThan(2)
		);

		await minSelect.selectOptions('1.21.4');
		await maxSelect.selectOptions('1.20.1');

		const expected = m.blueprint_version_range_invalid({ min: '1.21.4', max: '1.20.1' });
		const uploadBtn = screen.getByRole('button', { name: m.blueprint_upload(), exact: true });
		await expect.element(uploadBtn).toBeDisabled();
		await expect.element(uploadBtn).toHaveAttribute('title', expected);
		await expect.element(screen.getByRole('alert')).toHaveTextContent(expected);
	});

	it('keeps selected instance file when picking from tree and typing a name, loading schematics once', async () => {
		app.baseDir = 'C:\\Launcher';
		app.instances = [
			{
				id: 'inst-1',
				name: 'Survival',
				versionId: '1.21.4'
			} as InstanceView
		];
		app.selectedId = 'inst-1';
		listSchematicsMock.mockResolvedValue([
			{
				name: 'Barn.litematic',
				relPath: 'Barn.litematic',
				path: 'C:\\Launcher\\instances\\inst-1\\schematics\\Barn.litematic',
				format: 'litematic',
				size: 2048,
				modified: 1700000000
			}
		]);

		const screen = render(BlueprintUploadDialog, {
			onclose: vi.fn(),
			onuploaded: vi.fn()
		});

		await vi.waitFor(() => expect(listSchematicsMock).toHaveBeenCalledTimes(1));

		const fileBtn = screen.getByRole('button', { name: /Barn\.litematic/ });
		await fileBtn.click();

		const uploadBtn = screen.getByRole('button', { name: m.blueprint_upload(), exact: true });
		await expect.element(fileBtn).toHaveAttribute('aria-pressed', 'true');
		await expect.element(uploadBtn).toBeEnabled();

		const nameInput = screen.getByLabelText(m.common_name());
		await nameInput.fill('My Red Barn');
		await expect.element(fileBtn).toHaveAttribute('aria-pressed', 'true');
		await expect.element(uploadBtn).toBeEnabled();
		expect(listSchematicsMock).toHaveBeenCalledTimes(1);
	});

	it('serializes rapid screenshot drops without duplicates or exceeding 10 and ignores reads finishing after upload starts', async () => {
		const resolvers: Array<() => void> = [];
		blueprintReadImageMock.mockImplementation(
			(path: string) =>
				new Promise<string>((resolve) => {
					resolvers.push(() => resolve(`data:image/png;base64,${path}`));
				})
		);

		const screen = render(BlueprintUploadDialog, {
			initialPath: 'C:\\Builds\\Sugar Farm.litematic',
			onclose: vi.fn(),
			onuploaded: vi.fn()
		});

		await vi.waitFor(() => expect(emitDrop).not.toBeNull());

		const batchA = Array.from({ length: 6 }, (_, i) => `C:\\Shots\\img-${i}.png`);
		const batchB = [
			'C:\\Shots\\img-0.png', // 重複
			...Array.from({ length: 6 }, (_, i) => `C:\\Shots\\img-${i + 6}.png`)
		];
		dispatchDrop({ type: 'drop', paths: batchA });
		dispatchDrop({ type: 'drop', paths: batchB });

		// 逐步釋放所有排隊中的圖片讀取
		for (let step = 0; step < 20; step++) {
			if (resolvers.length > 0) {
				resolvers.shift()!();
			}
			await new Promise((r) => setTimeout(r, 5));
		}

		await expect.element(screen.getByText('10 / 10')).toBeVisible();
		await expect
			.element(screen.getByRole('alert'))
			.toHaveTextContent(m.blueprint_screenshots_overflow({ count: 2, max: 10 }));

		screen.unmount();

		// 驗證圖片尚在讀取時就開始上傳，讀取完成後不可再加入截圖
		let resolveLateRead!: (url: string) => void;
		blueprintReadImageMock.mockImplementationOnce(
			() =>
				new Promise<string>((resolve) => {
					resolveLateRead = resolve;
				})
		);
		let resolveUpload!: (bp: Blueprint) => void;
		blueprintUploadMock.mockImplementationOnce(
			() =>
				new Promise<Blueprint>((resolve) => {
					resolveUpload = resolve;
				})
		);

		const onuploaded = vi.fn();
		const screen2 = render(BlueprintUploadDialog, {
			initialPath: 'C:\\Builds\\Sugar Farm.litematic',
			onclose: vi.fn(),
			onuploaded
		});
		await vi.waitFor(() => expect(emitDrop).not.toBeNull());

		dispatchDrop({ type: 'drop', paths: ['C:\\Shots\\late.png'] });
		await vi.waitFor(() => expect(resolveLateRead).toBeTypeOf('function'));

		await screen2.getByRole('button', { name: m.blueprint_upload(), exact: true }).click();
		resolveLateRead('data:image/png;base64,late');
		await new Promise((r) => setTimeout(r, 10));

		const created = makeBlueprint();
		resolveUpload(created);
		await vi.waitFor(() => expect(onuploaded).toHaveBeenCalledTimes(1));
		expect(blueprintAddImagesMock).not.toHaveBeenCalled();
	});

	it('keeps confirmation visible and preserves form values when pressing Escape twice on a dirty form', async () => {
		const onclose = vi.fn();
		const screen = render(BlueprintUploadDialog, {
			onclose,
			onuploaded: vi.fn()
		});

		await vi.waitFor(() => expect(emitDrop).not.toBeNull());
		dispatchDrop({ type: 'drop', paths: ['C:\\Builds\\Tower.schem'] });
		const nameInput = screen.getByLabelText(m.common_name());
		await nameInput.fill('Watchtower');

		await userEvent.keyboard('{Escape}');
		await expect.element(screen.getByText(m.blueprint_close_confirm())).toBeVisible();

		// 連續按第二次 Escape（無新的使用者互動）仍不可強制關閉或遺失輸入
		await userEvent.keyboard('{Escape}');
		expect(onclose).not.toHaveBeenCalled();
		await expect.element(screen.getByText(m.blueprint_close_confirm())).toBeVisible();
		await expect.element(nameInput).toHaveValue('Watchtower');
	});

	it('clears the instance file search query on Escape without closing or asking confirmation', async () => {
		app.baseDir = 'C:\\Launcher';
		app.instances = [
			{
				id: 'inst-1',
				name: 'Survival',
				versionId: '1.21.4'
			} as InstanceView
		];
		app.selectedId = 'inst-1';
		listSchematicsMock.mockResolvedValue([
			{
				name: 'Barn.litematic',
				relPath: 'Barn.litematic',
				path: 'C:\\Launcher\\instances\\inst-1\\schematics\\Barn.litematic',
				format: 'litematic',
				size: 2048,
				modified: 1700000000
			}
		]);

		const onclose = vi.fn();
		const screen = render(BlueprintUploadDialog, {
			onclose,
			onuploaded: vi.fn()
		});

		await vi.waitFor(() => expect(listSchematicsMock).toHaveBeenCalledTimes(1));
		const searchInput = screen.getByPlaceholder(m.blueprint_search_files());
		await searchInput.fill('Barn');
		await expect.element(searchInput).toHaveValue('Barn');

		await userEvent.keyboard('{Escape}');
		await expect.element(searchInput).toHaveValue('');
		expect(onclose).not.toHaveBeenCalled();
		await expect.element(screen.getByRole('dialog')).toBeVisible();
	});
});
