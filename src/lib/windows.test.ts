import { describe, expect, it } from 'vitest';
import { REPLAY_EDITOR_LABEL, decodeRef, labelFor, windowSpecs, windowUrl } from './windows';

describe('replayEditor window spec and ref encoding', () => {
	it('keeps a fixed label and preserves spaces and Chinese characters in hash query', () => {
		const pathA = 'C:\\Users\\測試玩家\\我的 錄影\\2026-12-03T21_33_27.zip';
		const pathB = 'C:\\Users\\測試玩家\\Replay Mod\\clip 02.mcpr';

		const specA = windowSpecs.replayEditor(pathA);
		const specB = windowSpecs.replayEditor(pathB);

		expect(specA.label).toBe(REPLAY_EDITOR_LABEL);
		expect(specB.label).toBe(REPLAY_EDITOR_LABEL);
		expect(labelFor(specA.path)).toBe(labelFor(specB.path));
		expect(specA.width).toBe(1440);
		expect(specA.height).toBe(900);

		const urlA = new URL(windowUrl(specA.path, 'https://tauri.localhost/#/tools/replays'));
		expect(urlA.search).toBe('');
		expect(urlA.hash.startsWith('#/replay-editor?ref=')).toBe(true);

		const refA = new URLSearchParams(urlA.hash.split('?')[1]).get('ref');
		expect(refA).toBeTruthy();
		expect(decodeRef(refA!)).toBe(pathA);

		const urlB = new URL(windowUrl(specB.path, 'http://localhost:5173/#/'));
		const refB = new URLSearchParams(urlB.hash.split('?')[1]).get('ref');
		expect(decodeRef(refB!)).toBe(pathB);
	});
});
