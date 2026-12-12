import { page } from '@vitest/browser/context';
import { expect, test, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import { m } from '$lib/paraglide/messages.js';
import ReplayPreviewBanner from './ReplayPreviewBanner.svelte';

test('renders installRequired, installing and error with retry and log toggle; starting shows no banner', async () => {
	const onInstall = vi.fn();
	const onRetry = vi.fn();
	const onDismiss = vi.fn();

	const { rerender } = render(ReplayPreviewBanner, {
		phase: {
			kind: 'installRequired',
			specId: 'replay-preview-flashback-26.1.2',
			backend: 'flashback',
			mcVersion: '26.1.2',
			displayName: 'Flashback 26.1.2',
			estimatedDownloadMb: 500
		},
		onInstall,
		onRetry,
		onDismiss
	});

	await expect
		.element(
			page.getByText(m.replay_preview_install_prompt({ name: 'Flashback 26.1.2', mb: 500 }))
		)
		.toBeVisible();
	await page.getByRole('button', { name: m.replay_preview_install_btn() }).click();
	expect(onInstall).toHaveBeenCalledWith('replay-preview-flashback-26.1.2');

	await rerender({
		phase: {
			kind: 'installing',
			specId: 'replay-preview-flashback-26.1.2',
			done: 45,
			total: 100,
			message: '正在下載 Flashback…'
		},
		onInstall,
		onRetry,
		onDismiss
	});
	await expect.element(page.getByText('正在下載 Flashback…')).toBeVisible();
	await expect.element(page.getByText('45%')).toBeVisible();

	// The editor's camera panel already shows the starting state: no top banner for it.
	await rerender({
		phase: {
			kind: 'starting',
			specId: 'replay-preview-flashback-26.1.2',
			message: '正在啟動 Flashback 26.1.2 預覽客戶端…'
		},
		onInstall,
		onRetry,
		onDismiss
	});
	expect(document.querySelector('[data-preview-banner]')).toBeNull();
	expect(document.body.textContent).not.toContain('正在啟動 Flashback 26.1.2 預覽客戶端…');

	await rerender({
		phase: {
			kind: 'error',
			specId: 'replay-preview-flashback-26.1.2',
			message: '等待預覽客戶端就緒逾時（180 秒）',
			logTail: ['[OUT] Loading Minecraft 26.1.2', '[ERR] OutOfMemoryError']
		},
		onInstall,
		onRetry,
		onDismiss
	});
	await expect.element(page.getByText('等待預覽客戶端就緒逾時（180 秒）')).toBeVisible();
	await page.getByRole('button', { name: m.replay_preview_show_log() }).click();
	await expect.element(page.getByText(/OutOfMemoryError/)).toBeVisible();
	await page.getByRole('button', { name: m.replay_preview_retry() }).click();
	expect(onRetry).toHaveBeenCalledWith('replay-preview-flashback-26.1.2');
});
