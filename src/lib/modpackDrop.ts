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
