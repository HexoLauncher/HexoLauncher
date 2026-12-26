import { userEvent } from '@vitest/browser/context';
import { createRawSnippet } from 'svelte';
import { describe, expect, it, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import { m } from '$lib/paraglide/messages.js';
import Dialog from './Dialog.svelte';

const body = createRawSnippet(() => ({
	render: () => '<p>Dialog body</p>'
}));

describe('Dialog', () => {
	it('calls onclose exactly once when closed via the X button', async () => {
		const onclose = vi.fn();
		const screen = render(Dialog, { title: 'Test dialog', onclose, children: body });

		const dialog = screen.getByRole('dialog', { name: 'Test dialog' });
		await expect.element(dialog).toBeVisible();

		await screen.getByRole('button', { name: m.common_close() }).click();
		expect(onclose).toHaveBeenCalledTimes(1);
	});

	it('calls onclose exactly once when closed via Escape', async () => {
		const onclose = vi.fn();
		const screen = render(Dialog, { title: 'Escape dialog', onclose, children: body });

		const dialog = screen.getByRole('dialog', { name: 'Escape dialog' });
		await expect.element(dialog).toBeVisible();

		await userEvent.keyboard('{Escape}');
		await vi.waitFor(() => expect(onclose).toHaveBeenCalledTimes(1));
	});

	it('keeps dialog open and does not call onclose when canclose returns false', async () => {
		let allow = false;
		const canclose = vi.fn(() => allow);
		const onclose = vi.fn();
		const screen = render(Dialog, {
			title: 'Guarded dialog',
			canclose,
			onclose,
			children: body
		});

		const dialog = screen.getByRole('dialog', { name: 'Guarded dialog' });
		await expect.element(dialog).toBeVisible();

		await screen.getByRole('button', { name: m.common_close() }).click();
		expect(canclose).toHaveBeenCalledTimes(1);
		expect(onclose).not.toHaveBeenCalled();
		await expect.element(dialog).toBeVisible();

		await userEvent.keyboard('{Escape}');
		await vi.waitFor(() => expect(canclose).toHaveBeenCalledTimes(2));
		expect(onclose).not.toHaveBeenCalled();
		await expect.element(dialog).toBeVisible();

		allow = true;
		await screen.getByRole('button', { name: m.common_close() }).click();
		expect(onclose).toHaveBeenCalledTimes(1);
	});

	it('stays open when Escape is pressed twice in a row with canclose returning false', async () => {
		const canclose = vi.fn(() => false);
		const onclose = vi.fn();
		const screen = render(Dialog, {
			title: 'Double Escape dialog',
			canclose,
			onclose,
			children: body
		});

		const dialog = screen.getByRole('dialog', { name: 'Double Escape dialog' });
		await expect.element(dialog).toBeVisible();

		// 確認 Escape 在 keydown 階段就被攔截（preventDefault），避免 Chromium CloseWatcher 在連按時強制關閉 <dialog>
		const prevented: boolean[] = [];
		const onKeyDown = (e: KeyboardEvent) => {
			if (e.key === 'Escape') prevented.push(e.defaultPrevented);
		};
		window.addEventListener('keydown', onKeyDown);
		try {
			await userEvent.keyboard('{Escape}');
			await userEvent.keyboard('{Escape}');
		} finally {
			window.removeEventListener('keydown', onKeyDown);
		}
		await new Promise((r) => setTimeout(r, 50));

		expect(prevented).toEqual([true, true]);
		expect(canclose).toHaveBeenCalledTimes(2);
		expect(onclose).not.toHaveBeenCalled();
		expect((dialog.element() as HTMLDialogElement).open).toBe(true);
		await expect.element(dialog).toBeVisible();
	});
});
