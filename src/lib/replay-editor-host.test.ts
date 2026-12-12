import { describe, expect, it, vi } from 'vitest';
import type { EditorBackend } from 'mc-replay-editor';
import { withHostMethods, type HostDeps } from './replay-editor-host';

function makeDeps(overrides: Partial<HostDeps> = {}): HostDeps {
	return {
		pickDirectory: vi.fn(async () => 'D:\\out'),
		pickSavePath: vi.fn(async () => 'D:\\out\\clip.mp4'),
		pickShaderPacks: vi.fn(async () => ['C:\\packs\\a.zip', 'C:\\packs\\b.zip']),
		reveal: vi.fn(async () => {}),
		currentSpecId: vi.fn(async () => 'replay-preview-flashback-26.1.2'),
		installShaders: vi.fn(async () => {}),
		importShaderpacks: vi.fn(async (_id: string, paths: string[]) =>
			paths.map((p) => p.split('\\').pop()!)
		),
		notify: vi.fn(),
		messages: {
			noSpec: 'no spec',
			shadersInstalled: 'installed',
			packsImported: (count) => `imported ${count}`
		},
		...overrides
	};
}

class FakeBackend {
	base = 'http://127.0.0.1:1';
	describe() {
		return `backend@${this.base}`;
	}
}

describe('withHostMethods', () => {
	it('keeps the original backend members and prototype, and does not mutate it', () => {
		const original = new FakeBackend() as unknown as EditorBackend;
		const wrapped = withHostMethods(original, makeDeps());
		expect((wrapped as unknown as FakeBackend).describe()).toBe('backend@http://127.0.0.1:1');
		expect(Object.getPrototypeOf(wrapped)).toBe(FakeBackend.prototype);
		expect('pickDirectory' in original).toBe(false);
	});

	it('forwards the pickers and reveal with the suggested path', async () => {
		const deps = makeDeps();
		const wrapped = withHostMethods({} as EditorBackend, deps);
		expect(await wrapped.pickDirectory!('C:\\start')).toBe('D:\\out');
		expect(deps.pickDirectory).toHaveBeenCalledWith('C:\\start');
		expect(await wrapped.pickSavePath!('clip.mp4')).toBe('D:\\out\\clip.mp4');
		expect(deps.pickSavePath).toHaveBeenCalledWith('clip.mp4');
		await wrapped.revealPath!('D:\\out\\clip.mp4');
		expect(deps.reveal).toHaveBeenCalledWith('D:\\out\\clip.mp4');
	});

	it('installs shader support for the current spec and tells the user', async () => {
		const deps = makeDeps();
		const wrapped = withHostMethods({} as EditorBackend, deps);
		await wrapped.installShaderSupport!();
		expect(deps.installShaders).toHaveBeenCalledWith('replay-preview-flashback-26.1.2');
		expect(deps.notify).toHaveBeenCalledWith('installed');
	});

	it('imports the picked shader packs into the current spec', async () => {
		const deps = makeDeps();
		const wrapped = withHostMethods({} as EditorBackend, deps);
		expect(await wrapped.importShaderPacks!()).toBe(2);
		expect(deps.importShaderpacks).toHaveBeenCalledWith('replay-preview-flashback-26.1.2', [
			'C:\\packs\\a.zip',
			'C:\\packs\\b.zip'
		]);
		expect(deps.notify).toHaveBeenCalledWith('imported 2');
	});

	it('does nothing when the shader pack picker is cancelled', async () => {
		const deps = makeDeps({ pickShaderPacks: vi.fn(async () => []) });
		const wrapped = withHostMethods({} as EditorBackend, deps);
		expect(await wrapped.importShaderPacks!()).toBe(0);
		expect(deps.importShaderpacks).not.toHaveBeenCalled();
		expect(deps.notify).not.toHaveBeenCalled();
	});

	it('rejects shader actions when no preview client is active', async () => {
		const deps = makeDeps({ currentSpecId: vi.fn(async () => null) });
		const wrapped = withHostMethods({} as EditorBackend, deps);
		await expect(wrapped.installShaderSupport!()).rejects.toThrow('no spec');
		await expect(wrapped.importShaderPacks!()).rejects.toThrow('no spec');
		expect(deps.installShaders).not.toHaveBeenCalled();
		expect(deps.pickShaderPacks).not.toHaveBeenCalled();
	});

	it('propagates backend command failures to the editor', async () => {
		const deps = makeDeps({
			installShaders: vi.fn(async () => {
				throw new Error('下載 Iris 失敗');
			})
		});
		const wrapped = withHostMethods({} as EditorBackend, deps);
		await expect(wrapped.installShaderSupport!()).rejects.toThrow('下載 Iris 失敗');
		expect(deps.notify).not.toHaveBeenCalled();
	});
});
