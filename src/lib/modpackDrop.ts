export type DropClassification =
	| { kind: 'pack'; path: string }
	| { kind: 'multiple' }
	| { kind: 'unsupported' };

export function isModpackPath(path: string): boolean {
	return /\.(mrpack|zip)$/i.test(path);
}

export function classifyDrop(paths: string[]): DropClassification {
	if (paths.length > 1) return { kind: 'multiple' };
	if (paths.length === 1 && isModpackPath(paths[0])) {
		return { kind: 'pack', path: paths[0] };
	}
	return { kind: 'unsupported' };
}

export function dropFileName(path: string): string {
	const parts = path.split(/[/\\]/);
	return parts[parts.length - 1] || path;
}

let suppressed = 0;

export function isModpackDropSuppressed(): boolean {
	return suppressed > 0;
}

/** 暫停全域模組包拖放（例如藍圖上傳對話框開啟中），回傳還原函式。 */
export function suppressModpackDrop(): () => void {
	suppressed++;
	let released = false;
	return () => {
		if (released) return;
		released = true;
		suppressed = Math.max(0, suppressed - 1);
	};
}
