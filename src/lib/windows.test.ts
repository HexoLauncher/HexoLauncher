import { describe, expect, it } from 'vitest';
import {
	REPLAY_EDITOR_LABEL,
	decodeRef,
	encodeRef,
	labelFor,
	readRef,
	windowSpecs,
	windowUrl
} from './windows';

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

describe('newInstance window spec and readRef', () => {
	it('round-trips Chinese and space paths through newInstance and readRef with the same label', () => {
		const packPath = 'C:\\Users\\測試玩家\\我的 模組包\\Create Pack 1.21.mrpack';
		const plainSpec = windowSpecs.newInstance();
		const packSpec = windowSpecs.newInstance(packPath);

		expect(plainSpec.path).toBe('/new-instance');
		expect(packSpec.path.startsWith('/new-instance?ref=')).toBe(true);
		expect(labelFor(packSpec.path)).toBe(labelFor(plainSpec.path));

		const hashUrl = new URL(windowUrl(packSpec.path, 'https://tauri.localhost/#/'));
		expect(hashUrl.search).toBe('');
		expect(readRef(hashUrl)).toBe(packPath);

		const plainUrl = new URL(windowUrl(plainSpec.path, 'https://tauri.localhost/#/'));
		expect(readRef(plainUrl)).toBeUndefined();

		const queryUrl = new URL(`https://tauri.localhost/new-instance?ref=${encodeRef(packPath)}`);
		expect(readRef(queryUrl)).toBe(packPath);

		const badUrl = new URL('https://tauri.localhost/#/new-instance?ref=%%%');
		expect(readRef(badUrl)).toBeUndefined();
	});
});
