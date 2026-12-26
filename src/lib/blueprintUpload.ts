export const MAX_BLUEPRINT_IMAGES = 10;
export const MAX_BLUEPRINT_TAGS = 5;
export const MAX_BLUEPRINT_DESCRIPTION = 5000;

export function isBlueprintPath(path: string): boolean {
	return /\.(litematic|schem)$/i.test(path);
}

export function isImagePath(path: string): boolean {
	return /\.(png|jpe?g|webp)$/i.test(path);
}

export function fileNameOf(path: string): string {
	const parts = path.split(/[\\/]/);
	return parts[parts.length - 1] || path;
}

export function blueprintFormatOf(path: string): 'litematic' | 'schem' | null {
	const lower = path.toLowerCase();
	if (lower.endsWith('.litematic')) return 'litematic';
	if (lower.endsWith('.schem')) return 'schem';
	return null;
}

export function stemFromBlueprintPath(path: string): string {
	if (!path) return '';
	return fileNameOf(path).replace(/\.(litematic|schem)$/i, '');
}

/** 依使用者是否曾手動編輯名稱，決定變更或清除檔案後的新名稱。 */
export function applyAutoName(currentName: string, userEdited: boolean, nextPath: string): string {
	if (userEdited) return currentName;
	return stemFromBlueprintPath(nextPath);
}

export interface BlueprintDropResult {
	blueprint: string | null;
	extraBlueprints: string[];
	images: string[];
	unsupported: string[];
}

/** 分類拖進上傳對話框的檔案：單一藍圖檔、截圖、多餘藍圖檔與不支援的檔案。 */
export function classifyBlueprintDrop(paths: string[]): BlueprintDropResult {
	const blueprints: string[] = [];
	const images: string[] = [];
	const unsupported: string[] = [];

	for (const path of paths) {
		if (!path) continue;
		if (isBlueprintPath(path)) blueprints.push(path);
		else if (isImagePath(path)) images.push(path);
		else unsupported.push(fileNameOf(path));
	}

	if (blueprints.length === 1) {
		return { blueprint: blueprints[0], extraBlueprints: [], images, unsupported };
	}
	return {
		blueprint: null,
		extraBlueprints: blueprints.map(fileNameOf),
		images,
		unsupported
	};
}

export interface ValidatedImage {
	path: string;
	name: string;
	preview: string;
}

export interface CollectImagesResult {
	added: ValidatedImage[];
	rejected: { name: string; error: unknown }[];
	overflow: number;
}

/** 逐一驗證並讀取候選圖片（去重、限制上限），不合規的項目不佔用名額。 */
export async function collectValidatedImages(
	existingPaths: string[],
	incomingPaths: string[],
	readImage: (path: string) => Promise<string>,
	max = MAX_BLUEPRINT_IMAGES
): Promise<CollectImagesResult> {
	const seen = new Set(existingPaths);
	const unique: string[] = [];
	for (const path of incomingPaths) {
		if (!path || seen.has(path)) continue;
		seen.add(path);
		unique.push(path);
	}

	const added: ValidatedImage[] = [];
	const rejected: { name: string; error: unknown }[] = [];
	let overflow = 0;

	for (const path of unique) {
		if (existingPaths.length + added.length >= max) {
			overflow++;
			continue;
		}
		const name = fileNameOf(path);
		try {
			const preview = await readImage(path);
			added.push({ path, name, preview });
		} catch (error) {
			rejected.push({ name, error });
		}
	}

	return { added, rejected, overflow };
}

export interface UploadDirtyState {
	path: string;
	initialPath: string;
	name: string;
	initialName: string;
	userEditedName: boolean;
	description: string;
	tagsCount: number;
	mcVersionMin: string;
	initialMinVersion: string;
	autoVersion: string;
	mcVersionMax: string;
	imagesCount: number;
}

/** 判斷表單是否有尚未上傳的使用者輸入。 */
export function hasUnsavedUpload(state: UploadDirtyState): boolean {
	if (state.path !== state.initialPath) return true;
	if (state.userEditedName && state.name.trim() !== state.initialName.trim()) return true;
	if (state.description.trim() !== '') return true;
	if (state.tagsCount > 0) return true;
	if (
		state.mcVersionMin !== '' &&
		state.mcVersionMin !== state.initialMinVersion &&
		state.mcVersionMin !== state.autoVersion
	) {
		return true;
	}
	if (state.mcVersionMax !== '') return true;
	if (state.imagesCount > 0) return true;
	return false;
}

export type UploadBlockReason = 'missing_file' | 'version_error' | null;

export function uploadBlockReason(validFile: boolean, versionError: string): UploadBlockReason {
	if (!validFile) return 'missing_file';
	if (versionError) return 'version_error';
	return null;
}
