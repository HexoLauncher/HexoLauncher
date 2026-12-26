import { flushSync } from 'svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render } from 'vitest-browser-svelte';
import type { FileDropEvent } from '$lib/api';

const { onFileDropMock, unlistenMock } = vi.hoisted(() => ({
	onFileDropMock: vi.fn<(handler: (event: FileDropEvent) => void) => Promise<() => void>>(),
	unlistenMock: vi.fn<() => void>()
}));

vi.mock('$lib/api', () => ({
	onFileDrop: onFileDropMock
}));

import { suppressModpackDrop } from '$lib/modpackDrop';
import ModpackDrop from './ModpackDrop.svelte';

describe('ModpackDrop', () => {
	let emitEvent: ((event: FileDropEvent) => void) | null = null;

	beforeEach(() => {
		emitEvent = null;
		onFileDropMock.mockReset();
		unlistenMock.mockReset();
		onFileDropMock.mockImplementation(async (handler) => {
			emitEvent = handler;
			return unlistenMock;
		});
	});

	function dispatch(event: FileDropEvent) {
		expect(emitEvent).not.toBeNull();
		emitEvent!(event);
		flushSync();
	}

	it('shows file name on enter, keeps it on over, and hides on leave', async () => {
		const onpack = vi.fn();
		const onreject = vi.fn();
		const screen = render(ModpackDrop, { onpack, onreject });

		await vi.waitFor(() => expect(emitEvent).not.toBeNull());
		expect(screen.getByRole('status').query()).toBeNull();

		dispatch({ type: 'enter', paths: ['C:\\Downloads\\Create Pack.mrpack'] });
		const status = screen.getByRole('status');
		await expect.element(status).toBeInTheDocument();
		await expect.element(status).toHaveTextContent('Create Pack.mrpack');

		dispatch({ type: 'over' });
		await expect.element(status).toHaveTextContent('Create Pack.mrpack');

		dispatch({ type: 'leave' });
		await expect.element(screen.getByRole('status')).not.toBeInTheDocument();
		expect(onpack).not.toHaveBeenCalled();
		expect(onreject).not.toHaveBeenCalled();
	});

	it('calls onpack once and hides on valid modpack drop', async () => {
		const onpack = vi.fn();
		const onreject = vi.fn();
		const screen = render(ModpackDrop, { onpack, onreject });
		const packPath = 'C:\\Downloads\\Modpack.ZIP';

		await vi.waitFor(() => expect(emitEvent).not.toBeNull());

		dispatch({ type: 'enter', paths: [packPath] });
		await expect.element(screen.getByRole('status')).toHaveTextContent('Modpack.ZIP');

		dispatch({ type: 'drop', paths: [packPath] });
		await expect.element(screen.getByRole('status')).not.toBeInTheDocument();
		expect(onpack).toHaveBeenCalledTimes(1);
		expect(onpack).toHaveBeenCalledWith(packPath);
		expect(onreject).not.toHaveBeenCalled();
	});

	it('calls onreject for unsupported and multiple files', async () => {
		const onpack = vi.fn();
		const onreject = vi.fn();
		const screen = render(ModpackDrop, { onpack, onreject });

		await vi.waitFor(() => expect(emitEvent).not.toBeNull());

		dispatch({ type: 'enter', paths: ['C:\\Downloads\\mod.jar'] });
		await expect.element(screen.getByRole('status')).toBeInTheDocument();
		dispatch({ type: 'drop', paths: ['C:\\Downloads\\mod.jar'] });
		await expect.element(screen.getByRole('status')).not.toBeInTheDocument();
		expect(onreject).toHaveBeenCalledWith('unsupported');

		dispatch({ type: 'enter', paths: ['a.mrpack', 'b.mrpack'] });
		await expect.element(screen.getByRole('status')).toBeInTheDocument();
		dispatch({ type: 'drop', paths: ['a.mrpack', 'b.mrpack'] });
		await expect.element(screen.getByRole('status')).not.toBeInTheDocument();
		expect(onreject).toHaveBeenCalledWith('multiple');
		expect(onreject).toHaveBeenCalledTimes(2);
		expect(onpack).not.toHaveBeenCalled();
	});

	it('ignores empty paths and unlistens when unmounted before subscription resolves', async () => {
		let resolveSub!: (unlisten: () => void) => void;
		onFileDropMock.mockImplementationOnce(
			(handler) =>
				new Promise((resolve) => {
					emitEvent = handler;
					resolveSub = resolve;
				})
		);

		const onpack = vi.fn();
		const onreject = vi.fn();
		const screen = render(ModpackDrop, { onpack, onreject });

		await vi.waitFor(() => expect(emitEvent).not.toBeNull());
		dispatch({ type: 'enter', paths: [] });
		expect(screen.getByRole('status').query()).toBeNull();
		dispatch({ type: 'drop', paths: [] });
		expect(onpack).not.toHaveBeenCalled();
		expect(onreject).not.toHaveBeenCalled();

		screen.unmount();
		resolveSub(unlistenMock);
		await vi.waitFor(() => expect(unlistenMock).toHaveBeenCalledTimes(1));
	});

	it('stays quiet while modpack drop is suppressed', async () => {
		const onpack = vi.fn();
		const onreject = vi.fn();
		const screen = render(ModpackDrop, { onpack, onreject });

		await vi.waitFor(() => expect(emitEvent).not.toBeNull());

		const release = suppressModpackDrop();
		try {
			dispatch({ type: 'enter', paths: ['C:\\Downloads\\Pack.mrpack'] });
			expect(screen.getByRole('status').query()).toBeNull();
			dispatch({ type: 'drop', paths: ['C:\\Downloads\\Pack.mrpack'] });
			expect(onpack).not.toHaveBeenCalled();
			expect(onreject).not.toHaveBeenCalled();
		} finally {
			release();
		}

		dispatch({ type: 'drop', paths: ['C:\\Downloads\\Pack.mrpack'] });
		expect(onpack).toHaveBeenCalledTimes(1);
	});
});
