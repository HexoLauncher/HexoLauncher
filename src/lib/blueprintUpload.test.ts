import { describe, expect, it, vi } from 'vitest';
import {
	MAX_BLUEPRINT_IMAGES,
	applyAutoName,
	blueprintFormatOf,
	classifyBlueprintDrop,
	collectValidatedImages,
	hasUnsavedUpload,
	stemFromBlueprintPath,
	uploadBlockReason
} from './blueprintUpload';
import { isModpackDropSuppressed, suppressModpackDrop } from './modpackDrop';

describe('blueprintUpload helpers', () => {
	it('extracts stem and format from blueprint paths', () => {
		expect(stemFromBlueprintPath('C:\\builds\\Sugar Farm.litematic')).toBe('Sugar Farm');
		expect(stemFromBlueprintPath('/tmp/castle.SCHEM')).toBe('castle');
		expect(stemFromBlueprintPath('')).toBe('');
		expect(blueprintFormatOf('a.litematic')).toBe('litematic');
		expect(blueprintFormatOf('a.SCHEM')).toBe('schem');
		expect(blueprintFormatOf('a.nbt')).toBeNull();
	});

	it('updates auto name on file changes and never overwrites a user-edited name', () => {
		expect(applyAutoName('', false, 'C:\\a\\Tree.litematic')).toBe('Tree');
		expect(applyAutoName('Tree', false, 'C:\\a\\House.schem')).toBe('House');
		expect(applyAutoName('House', false, '')).toBe('');

		// 使用者手動編輯過後，換檔或清除都不覆蓋
		expect(applyAutoName('My Build', true, 'C:\\a\\Other.litematic')).toBe('My Build');
		expect(applyAutoName('My Build', true, '')).toBe('My Build');
	});

	it('classifies dropped blueprint files, screenshots, and unsupported files', () => {
		expect(
			classifyBlueprintDrop(['C:\\dir\\farm.litematic', 'C:\\dir\\shot1.PNG', 'C:\\dir\\notes.txt'])
		).toEqual({
			blueprint: 'C:\\dir\\farm.litematic',
			extraBlueprints: [],
			images: ['C:\\dir\\shot1.PNG'],
			unsupported: ['notes.txt']
		});

		// 同時拖入兩個藍圖檔時不任意挑選，改由 extraBlueprints 回報
		expect(classifyBlueprintDrop(['a.litematic', 'b.schem', 'c.webp'])).toEqual({
			blueprint: null,
			extraBlueprints: ['a.litematic', 'b.schem'],
			images: ['c.webp'],
			unsupported: []
		});
	});

	it('validates screenshots, skips duplicates and invalid files, and reports overflow past 10', async () => {
		const readImage = vi.fn(async (path: string) => {
			if (path.includes('bad')) throw new Error('invalid format');
			return `data:image/png;base64,${path}`;
		});

		const existing = Array.from({ length: MAX_BLUEPRINT_IMAGES - 2 }, (_, i) => `e${i}.png`);
		const incoming = [
			'e0.png', // 重複，忽略
			'bad.png', // 驗證失敗，不佔名額
			'n1.png',
			'n2.png',
			'n3.png', // 超過 10 張，略過
			'n4.png' // 超過 10 張，略過
		];

		const result = await collectValidatedImages(existing, incoming, readImage);
		expect(result.added.map((i) => i.path)).toEqual(['n1.png', 'n2.png']);
		expect(result.rejected.map((r) => r.name)).toEqual(['bad.png']);
		expect(result.overflow).toBe(2);
		expect(readImage).toHaveBeenCalledTimes(3);
	});

	it('detects unsaved input while ignoring untouched auto-filled values', () => {
		const base = {
			path: '',
			initialPath: '',
			name: '',
			initialName: '',
			userEditedName: false,
			description: '',
			tagsCount: 0,
			mcVersionMin: '1.21.4',
			initialMinVersion: '',
			autoVersion: '1.21.4',
			mcVersionMax: '',
			imagesCount: 0
		};
		expect(hasUnsavedUpload(base)).toBe(false);
		expect(hasUnsavedUpload({ ...base, path: 'a.litematic' })).toBe(true);
		expect(hasUnsavedUpload({ ...base, userEditedName: true, name: 'Custom' })).toBe(true);
		expect(hasUnsavedUpload({ ...base, description: 'hello' })).toBe(true);
		expect(hasUnsavedUpload({ ...base, tagsCount: 1 })).toBe(true);
		expect(hasUnsavedUpload({ ...base, mcVersionMin: '1.20.1' })).toBe(true);
		expect(hasUnsavedUpload({ ...base, mcVersionMax: '1.21.4' })).toBe(true);
		expect(hasUnsavedUpload({ ...base, imagesCount: 1 })).toBe(true);
	});

	it('reports upload block reason in priority order', () => {
		expect(uploadBlockReason(false, '')).toBe('missing_file');
		expect(uploadBlockReason(true, 'min > max')).toBe('version_error');
		expect(uploadBlockReason(true, '')).toBeNull();
	});

	it('tracks nested modpack drop suppression counts safely', () => {
		expect(isModpackDropSuppressed()).toBe(false);
		const releaseA = suppressModpackDrop();
		const releaseB = suppressModpackDrop();
		expect(isModpackDropSuppressed()).toBe(true);
		releaseA();
		// 重複呼叫還原不會提早歸零
		releaseA();
		expect(isModpackDropSuppressed()).toBe(true);
		releaseB();
		expect(isModpackDropSuppressed()).toBe(false);
	});
});
