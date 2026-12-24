import { describe, expect, it } from 'vitest';
import { classifyDrop, dropFileName, isModpackPath } from './modpackDrop';

describe('isModpackPath', () => {
	it('accepts .mrpack and .zip case-insensitively', () => {
		expect(isModpackPath('C:\\Downloads\\pack.mrpack')).toBe(true);
		expect(isModpackPath('C:\\Downloads\\PACK.MRPACK')).toBe(true);
		expect(isModpackPath('/home/user/我的 模組包/Create.zip')).toBe(true);
		expect(isModpackPath('/tmp/AllTheMods.Zip')).toBe(true);
	});

	it('rejects other extensions and empty paths', () => {
		expect(isModpackPath('C:\\Downloads\\mod.jar')).toBe(false);
		expect(isModpackPath('pack.mrpack.bak')).toBe(false);
		expect(isModpackPath('C:\\Downloads\\mrpack')).toBe(false);
		expect(isModpackPath('notes.txt')).toBe(false);
		expect(isModpackPath('')).toBe(false);
	});
});

describe('classifyDrop', () => {
	it('returns pack when exactly one modpack path is given', () => {
		const path = 'C:\\Users\\玩家\\My Pack.MRPACK';
		expect(classifyDrop([path])).toEqual({ kind: 'pack', path });
		expect(classifyDrop(['/tmp/pack.zip'])).toEqual({ kind: 'pack', path: '/tmp/pack.zip' });
	});

	it('returns multiple when more than one path is given', () => {
		expect(classifyDrop(['a.mrpack', 'b.mrpack'])).toEqual({ kind: 'multiple' });
		expect(classifyDrop(['a.mrpack', 'readme.txt'])).toEqual({ kind: 'multiple' });
		expect(classifyDrop(['a.txt', 'b.txt'])).toEqual({ kind: 'multiple' });
	});

	it('returns unsupported for a single non-modpack or empty list', () => {
		expect(classifyDrop(['mod.jar'])).toEqual({ kind: 'unsupported' });
		expect(classifyDrop([])).toEqual({ kind: 'unsupported' });
	});
});

describe('dropFileName', () => {
	it('extracts the basename across Windows and POSIX separators', () => {
		expect(dropFileName('C:\\Users\\玩家\\My Pack.mrpack')).toBe('My Pack.mrpack');
		expect(dropFileName('/home/user/packs/create.zip')).toBe('create.zip');
		expect(dropFileName('plain.mrpack')).toBe('plain.mrpack');
	});
});
