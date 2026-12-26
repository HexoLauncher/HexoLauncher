import { invoke } from '@tauri-apps/api/core';
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { RichTextFormat } from '$lib/richtext';
import type { ThemeConfig } from '$lib/theme';
import { m } from '$lib/paraglide/messages.js';

export type LoaderKind = 'vanilla' | 'fabric' | 'forge' | 'neoforge';

export interface NolauncherCmdError {
	kind: string;
	message: string;
	code?: string;
	params?: Record<string, string>;
}

export function errorMessage(error: unknown): string {
	if (error && typeof error === 'object') {
		const { code, params, message } = error as Partial<NolauncherCmdError>;
		if (code) {
			const translate = (m as unknown as Record<string, unknown>)[`err_${code}`];
			if (typeof translate === 'function') return String(translate(params ?? {}));
		}
		if (message !== undefined) return String(message);
	}
	return String(error);
}

export interface UiConfig {
	instanceToolbar: boolean;
	statusBar: boolean;
	runningBadge: boolean;
	includeSnapshots: boolean;
}

export interface GameConfig {
	minMemoryMb: number;
	maxMemoryMb: number;
	jvmArgs: string;
	optimizeJvm: boolean;
	recordPlayTime: boolean;

	showProgressWindow: boolean;

	closeProgressWhenDone: boolean;

	keepLogLines: number;
}

export interface JavaConfig {
	path: string;
}

export interface CommandsConfig {
	preLaunch: string;
	postExit: string;
}

export interface ApiConfig {
	curseforgeApiKey: string;
}

export type DownloadSource = 'official' | 'bmclapi' | 'custom';

export interface DownloadConfig {
	source: DownloadSource;
	customUrl: string;
}

export interface SchematicsConfig {
	sync: boolean;
}

export type ReplayPreviewMode = 'auto' | 'manual';

export interface ManualPreviewClient {
	backend: string;
	minecraft: string;
	protocol: number | null;
	instance: string;
	address: string;
}

export interface ReplayPreviewConfig {
	mode: ReplayPreviewMode;
	idleTimeoutMinutes: number;
	manualClients: ManualPreviewClient[];
	/** Keep Iris (shader loader) in the managed preview instances. */
	installIris: boolean;
}

export interface LauncherConfig {
	formatVersion: number;

	baseDir: string;
	ui: UiConfig;
	theme: ThemeConfig;
	game: GameConfig;
	java: JavaConfig;
	commands: CommandsConfig;
	api: ApiConfig;
	schematics: SchematicsConfig;
	download: DownloadConfig;
	replayPreview: ReplayPreviewConfig;
	onboarded: boolean;
}

export interface Paths {
	baseDir: string;
	defaultBaseDir: string;
	storeDir: string;
}

export const resolvePaths = () => invoke<Paths>('resolve_paths');

export const getLauncherConfig = () => invoke<LauncherConfig>('get_launcher_config');

export const saveLauncherConfig = (config: LauncherConfig) =>
	invoke<LauncherConfig>('save_launcher_config', { config });

export const prepareBaseDir = (baseDir: string) => invoke<void>('prepare_base_dir', { baseDir });

export type LauncherFolder = 'base' | 'instances' | 'libraries' | 'assets' | 'java' | 'store';

export const openLauncherFolder = (target: LauncherFolder) =>
	invoke<void>('open_launcher_folder', { target });

export const openExternal = (url: string) => invoke<void>('open_external', { url });

export type NewsItem = {
	title: string;
	link: string | null;
	description: string | null;
	pubDate: string | null;
};

export const newsLatest = () => invoke<NewsItem | null>('news_latest');

export const setBackgroundImage = (source: string) =>
	invoke<string>('set_background_image', { source });

export const backgroundImagePath = (name: string) =>
	invoke<string>('background_image_path', { name });

export const clearBackgroundImage = () => invoke<void>('clear_background_image');

export const emitThemeChanged = (theme: ThemeConfig) => emit('nolauncher://theme-changed', theme);

export const onThemeChanged = (handler: (theme: ThemeConfig) => void): Promise<UnlistenFn> =>
	listen<ThemeConfig>('nolauncher://theme-changed', (event) => handler(event.payload));

export type AccountKind = 'microsoft' | 'offline';

export interface AccountView {
	id: string;
	kind: AccountKind;
	playerName: string;
	uuid: string;

	expiresAt: number;
	expired: boolean;
	needsRelogin: boolean;
	selected: boolean;
}

export const listAccounts = () => invoke<AccountView[]>('list_accounts');

export const emitAccountsChanged = () => emit('nolauncher://accounts-changed');

export const onAccountsChanged = (handler: () => void): Promise<UnlistenFn> =>
	listen('nolauncher://accounts-changed', () => handler());

export const addOfflineAccount = (playerName: string) =>
	invoke<AccountView[]>('add_offline_account', { playerName });

export const removeAccount = (accountId: string) =>
	invoke<AccountView[]>('remove_account', { accountId });

export const selectAccount = (accountId: string) =>
	invoke<AccountView[]>('select_account', { accountId });

export const refreshAccount = (accountId: string) =>
	invoke<AccountView[]>('refresh_account', { accountId });

export interface DeviceCode {
	sessionId: string;
	userCode: string;
	verificationUri: string;
	message: string;
	expiresIn: number;
}

export const msLoginStart = () => invoke<DeviceCode>('ms_login_start');

export const msLoginPoll = (sessionId: string) =>
	invoke<AccountView[]>('ms_login_poll', { sessionId });

export const msLoginCancel = (sessionId: string) => invoke<void>('ms_login_cancel', { sessionId });

export interface VersionSummary {
	id: string;

	versionType: string;
	releaseTime: string;
}

export interface VersionList {
	latestRelease: string;
	latestSnapshot: string;
	versions: VersionSummary[];
}

export const listVersions = (includeSnapshots = false) =>
	invoke<VersionList>('list_versions', { includeSnapshots });

export const listLoaderVersions = (loader: LoaderKind, mcVersion: string) =>
	invoke<string[]>('list_loader_versions', { loader, mcVersion });

export interface InstanceSettings {
	overrideMemory: boolean;
	minMemoryMb: number;
	maxMemoryMb: number;
	overrideJvmArgs: boolean;
	jvmArgs: string;
	overrideCommands: boolean;
	preLaunch: string;
	postExit: string;
}

export interface InstanceView {
	id: string;
	name: string;
	icon: string;
	iconImage: string | null;

	group: string;
	notes: string;
	versionId: string;
	loader: LoaderKind;
	loaderVersion: string;
	javaVersion: number;
	assetsId: string;
	mainClass: string;
	dir: string;
	minecraftDir: string;
	modCount: number;

	lastPlayed: number;
	playTimeSeconds: number;
	launchCount: number;
	installed: boolean;

	healthy: boolean;
	javaPath: string;
	settings: InstanceSettings;

	isModpack: boolean;
	modpack: ModpackSource | null;
	linkedTo: string | null;
}

export interface ModpackSource {
	platform: ModpackPlatform | null;
	projectId: string;
	versionId: string;
	versionName: string;
}

export interface MetaPatch {
	name?: string;
	icon?: string;
	group?: string;
	notes?: string;
	settings?: InstanceSettings;

	javaPath?: string;
}

export const listInstances = (baseDir: string) =>
	invoke<InstanceView[]>('list_instances', { baseDir });

export const getInstance = (baseDir: string, instanceName: string) =>
	invoke<InstanceView>('get_instance', { baseDir, instanceName });

export const saveInstanceMeta = (baseDir: string, instanceName: string, patch: MetaPatch) =>
	invoke<InstanceView>('save_instance_meta', { baseDir, instanceName, patch });

export const deleteInstance = (baseDir: string, instanceName: string) =>
	invoke<void>('delete_instance', { baseDir, instanceName });

export const duplicateInstance = (baseDir: string, instanceName: string, newName: string) =>
	invoke<InstanceView>('duplicate_instance', { baseDir, instanceName, newName });

export const suggestInstanceId = (baseDir: string, name: string) =>
	invoke<string>('suggest_instance_id', { baseDir, name });

export type InstanceFolder =
	| 'instance'
	| 'minecraft'
	| 'mods'
	| 'resourcepacks'
	| 'shaderpacks'
	| 'saves'
	| 'screenshots'
	| 'logs'
	| 'config'
	| 'schematics';

export const readImageFile = (path: string) => invoke<string>('read_image_file', { path });

export const setInstanceIconImage = (baseDir: string, instanceName: string, path: string) =>
	invoke<string>('set_instance_icon_image', { baseDir, instanceName, path });

export const playerSkin = (uuid: string) => invoke<string | null>('player_skin', { uuid });

export type SkinVariant = 'classic' | 'slim';

export interface WardrobeSkin {
	id: string;
	name: string;
	variant: SkinVariant;
	legacy: boolean;
	image: string;
	sha256: string;
}

export interface SkinProfile {
	skin: { variant: SkinVariant; legacy: boolean; image: string; sha256: string } | null;
	capes: { id: string; alias: string; active: boolean; image: string }[];
}

export const wardrobeList = () => invoke<WardrobeSkin[]>('wardrobe_list');

export const wardrobeAdd = (path: string, name: string, variant: SkinVariant) =>
	invoke<WardrobeSkin[]>('wardrobe_add', { path, name, variant });

export const wardrobeUpdate = (id: string, name: string, variant: SkinVariant) =>
	invoke<WardrobeSkin[]>('wardrobe_update', { id, name, variant });

export const wardrobeRemove = (id: string) => invoke<WardrobeSkin[]>('wardrobe_remove', { id });

export const wardrobeSaveCurrent = (accountId: string, name: string) =>
	invoke<WardrobeSkin[]>('wardrobe_save_current', { accountId, name });

export const wardrobeApply = (accountId: string, id: string) =>
	invoke<SkinProfile>('wardrobe_apply', { accountId, id });

export const skinProfile = (accountId: string) =>
	invoke<SkinProfile>('skin_profile', { accountId });

export const setCape = (accountId: string, capeId: string | null) =>
	invoke<SkinProfile>('set_cape', { accountId, capeId });

export const openInstanceFolder = (
	baseDir: string,
	instanceName: string,
	target: InstanceFolder = 'minecraft'
) => invoke<void>('open_instance_folder', { baseDir, instanceName, target });

export interface CreateRequest {
	baseDir: string;

	name: string;
	icon?: string | null;
	iconPath?: string | null;
	group?: string | null;
	mcVersion: string;
	loader: LoaderKind;
	loaderVersion?: string | null;
}

export const createInstance = (request: CreateRequest) =>
	invoke<InstanceView>('create_instance', { request });

export interface ExportRequest {
	baseDir: string;
	instanceName: string;

	targetPath: string;
	includeSaves: boolean;
	includeScreenshots: boolean;
}

export interface ExportResult {
	path: string;
	fileCount: number;
	bytes: number;
}

export const exportInstance = (request: ExportRequest) =>
	invoke<ExportResult>('export_instance', { request });

export const importInstance = (baseDir: string, zipPath: string, name?: string | null) =>
	invoke<InstanceView>('import_instance', { baseDir, zipPath, name });

export type ImportMode = 'copy' | 'link';

export interface ForeignLauncher {
	kind: string;
	name: string;
	path: string;
	instanceCount: number;
}

export interface ForeignInstance {
	path: string;
	name: string;
	notes: string;
	mcVersion: string;
	loader: LoaderKind;
	loaderVersion: string;
	modCount: number;
	lastPlayed: number;
	playTimeSeconds: number;
	/** 我們不支援的模組載入器，匯入後要自己換掉。 */
	unsupportedLoader: string | null;
}

export interface ForeignImportRequest {
	baseDir: string;
	paths: string[];
	mode: ImportMode;
	group?: string | null;
}

export interface ForeignImportFailure extends NolauncherCmdError {
	path: string;
	name: string;
}

export interface ForeignImportResult {
	imported: InstanceView[];
	failed: ForeignImportFailure[];
}

export const detectForeignLaunchers = () => invoke<ForeignLauncher[]>('detect_foreign_launchers');

export const listForeignInstances = (path: string) =>
	invoke<ForeignInstance[]>('list_foreign_instances', { path });

export const importForeignInstances = (request: ForeignImportRequest) =>
	invoke<ForeignImportResult>('import_foreign_instances', { request });

export type ModpackFormat =
	| 'modrinth'
	| 'curseforge'
	| 'hmcl'
	| 'mcbbs'
	| 'multimc'
	| 'atlauncher'
	| 'ftb';

export interface ModpackPreview {
	format: ModpackFormat;
	name: string;
	version: string | null;
	mcVersion: string;
	loader: LoaderKind;

	loaderVersion: string | null;
	fileCount: number;
}

export interface PackTarget {
	baseDir: string;

	name?: string | null;
	icon?: string | null;
	iconPath?: string | null;
	iconUrl?: string | null;
	group?: string | null;
}

export interface ManualDownload {
	name: string;
	fileName: string;
	website: string | null;

	dest: string;
	folder: InstanceFolder;
	sha1: string | null;
}

export interface ManualDownloadWatch {
	downloadsDir: string;
	done: string[];
}

export const watchManualDownloads = (
	baseDir: string,
	instanceName: string,
	items: ManualDownload[]
) =>
	invoke<ManualDownloadWatch>('watch_manual_downloads', {
		baseDir,
		instanceName,
		items: items.map((item) => ({ dest: item.dest, fileName: item.fileName, sha1: item.sha1 }))
	});

export const stopManualDownloads = (instanceName: string) =>
	invoke<void>('stop_manual_downloads', { instanceName });

export const onManualDownloadFound = (
	handler: (found: { instanceName: string; dest: string }) => void
): Promise<UnlistenFn> =>
	listen<{ instanceName: string; dest: string }>('nolauncher://manual-download-found', (event) =>
		handler(event.payload)
	);

export interface ModpackInstallResult {
	instance: InstanceView;
	manualDownloads: ManualDownload[];
	skipped: string[];
}

export const inspectModpack = (packPath: string) =>
	invoke<ModpackPreview>('inspect_modpack', { packPath });

export interface ModpackUpdateResult extends ModpackInstallResult {
	/** 舊版模組包帶進來、這次更新之後被刪掉的檔案（相對 .minecraft）。 */
	removedFiles: string[];
	preservedFiles: string[];
}

export const installModpackFile = (target: PackTarget, packPath: string) =>
	invoke<ModpackInstallResult>('install_modpack_file', { target, packPath });

export const updateModpackFile = (baseDir: string, instanceName: string, packPath: string) =>
	invoke<ModpackUpdateResult>('update_modpack_file', { baseDir, instanceName, packPath });

export interface ModpackUpdateCheck {
	current: ModpackSource;
	currentVersionFound: boolean;
	versions: RemoteVersion[];
}

export const checkModpackUpdate = (baseDir: string, instanceName: string) =>
	invoke<ModpackUpdateCheck>('check_modpack_update', { baseDir, instanceName });

export const modpackMissingFiles = (baseDir: string, instanceName: string) =>
	invoke<string[]>('modpack_missing_files', { baseDir, instanceName });

export const updateRemoteModpack = (
	baseDir: string,
	instanceName: string,
	versionId: string,
	versionName: string,
	link?: { platform: ModpackPlatform; packId: string }
) =>
	invoke<ModpackUpdateResult>('update_remote_modpack', {
		baseDir,
		instanceName,
		versionId,
		versionName,
		platform: link?.platform ?? null,
		packId: link?.packId ?? null
	});

export type ModpackPlatform = 'modrinth' | 'curseforge' | 'atlauncher' | 'ftb';

export type ModpackSort = 'relevance' | 'downloads' | 'updated' | 'name';

export interface ModpackSearchRequest {
	platform: ModpackPlatform;
	query: string;
	sort: ModpackSort;
	mcVersion?: string | null;
	offset: number;
}

export interface PackHit {
	id: string;
	name: string;
	author: string;
	summary: string;
	iconUrl: string | null;

	downloads: number;
	website: string | null;
}

export interface SearchPage {
	hits: PackHit[];
	total: number;
	nextOffset: number | null;
}

export type ReleaseType = 'release' | 'beta' | 'alpha' | 'archived';

export interface RemoteVersion {
	id: string;
	name: string;
	mcVersion: string;
	gameVersions: string[];
	loaders: string[];
	releaseType: ReleaseType;

	published: number;
	fileName: string;
	/** false = 作者不允許第三方下載 */
	downloadable: boolean;
}

export const searchModpacks = (request: ModpackSearchRequest) =>
	invoke<SearchPage>('search_modpacks', { request });

export const listModpackVersions = (platform: ModpackPlatform, packId: string) =>
	invoke<RemoteVersion[]>('list_modpack_versions', { platform, packId });

export const installRemoteModpack = (
	target: PackTarget,
	platform: ModpackPlatform,
	packId: string,
	versionId: string,
	versionName: string,
	includeOptional: boolean
) =>
	invoke<ModpackInstallResult>('install_remote_modpack', {
		target,
		platform,
		packId,
		versionId,
		versionName,
		includeOptional
	});

export type ContentKind = 'mod' | 'resourcepack' | 'shader';

export type ContentPlatform = 'modrinth' | 'curseforge';

export interface ContentSearchRequest {
	platform: ContentPlatform;
	kind: ContentKind;
	query: string;
	sort: ModpackSort;
	mcVersion?: string | null;
	loader?: LoaderKind | null;
	offset: number;
}

export type ContentVersion = RemoteVersion;

export interface InstalledContent {
	fileName: string;
	path: string;
}

export interface ModInstallPlan {
	id: string;
	items: {
		name: string;
		fileName: string;
		version: string;
		dependency: boolean;
		installed: boolean;
		conflict: string | null;
		replaces: string[];
	}[];
	missing: {
		modId: string;
		required: boolean;
		neededBy: string;
	}[];
}

export const prepareModInstall = (args: {
	baseDir: string;
	instanceName: string;
	platform: ContentPlatform;
	projectId: string;
	versionId: string;
	includeOptional: boolean;
	replaceFile?: string | null;
}) => invoke<ModInstallPlan>('prepare_mod_install', args);

export interface ModSource {
	platform: ContentPlatform;
	projectId: string;
	versionId: string;
}

export const identifyMod = (baseDir: string, instanceName: string, fileName: string) =>
	invoke<ModSource | null>('identify_mod', { baseDir, instanceName, fileName });

export const commitModInstall = (planId: string) =>
	invoke<InstalledContent>('commit_mod_install', { planId });

export const discardModInstall = (planId: string) =>
	invoke<void>('discard_mod_install', { planId });

export interface GalleryImage {
	url: string;
	title: string;
}

export interface ContentLink {
	kind: 'website' | 'source' | 'issues' | 'wiki' | 'discord';
	url: string;
}

export interface ContentDetail {
	id: string;
	name: string;
	summary: string;
	description: string;
	descriptionFormat: RichTextFormat;
	iconUrl: string | null;

	downloads: number;
	follows: number;
	categories: string[];
	gameVersions: string[];
	loaders: string[];
	license: string | null;

	updated: number;
	gallery: GalleryImage[];
	links: ContentLink[];
}

export const getContentDetail = (args: {
	platform: ContentPlatform;
	kind: ContentKind;
	projectId: string;
}) => invoke<ContentDetail>('get_content_detail', args);

export const getModpackDetail = (platform: ModpackPlatform, packId: string) =>
	invoke<ContentDetail>('get_modpack_detail', { platform, packId });

export const searchContent = (request: ContentSearchRequest) =>
	invoke<SearchPage>('search_content', { request });

export const listContentVersions = (args: {
	platform: ContentPlatform;
	kind: ContentKind;
	projectId: string;
	mcVersion?: string | null;
	loader?: LoaderKind | null;
}) => invoke<ContentVersion[]>('list_content_versions', args);

export const installContent = (args: {
	baseDir: string;
	instanceName: string;
	platform: ContentPlatform;
	kind: ContentKind;
	projectId: string;
	versionId: string;
}) => invoke<InstalledContent>('install_content', args);

export interface InstallRequest {
	baseDir: string;

	instanceName: string;

	name?: string | null;
	icon?: string | null;
	group?: string | null;
	mcVersion: string;
	loader: LoaderKind;
	loaderVersion?: string | null;
	javaPath?: string | null;
}

export const installInstance = (request: InstallRequest) =>
	invoke<InstanceView>('install_instance', { request });

export const repairInstance = (baseDir: string, instanceName: string) =>
	invoke<InstanceView>('repair_instance', { baseDir, instanceName });

export interface JavaInfo {
	path: string;
	version: number;
}

export const detectJava = (requiredVersion = 21) =>
	invoke<JavaInfo | null>('detect_java', { requiredVersion });

export interface JavaCandidate extends JavaInfo {
	fullVersion: string;
	vendor: string;

	arch: string;
}

export const detectJavaCandidates = () => invoke<JavaCandidate[]>('detect_java_candidates');

export const testJava = (path: string) => invoke<JavaInfo>('test_java', { path });

export type JavaVendorId = 'temurin' | 'zulu';

export interface JavaVendor {
	id: JavaVendorId;
	name: string;
}

export interface JavaRelease {
	version: number;
	lts: boolean;
}

export const javaVendors = () => invoke<JavaVendor[]>('java_vendors');

export const listJavaReleases = (vendor: JavaVendorId) =>
	invoke<JavaRelease[]>('list_java_releases', { vendor });

export const installJava = (baseDir: string, version: number, vendor?: JavaVendorId) =>
	invoke<JavaInfo>('install_java', { baseDir, version, vendor });

export const ensureJava = (baseDir: string, requiredVersion: number, allowDownload = false) =>
	invoke<JavaInfo>('ensure_java', { baseDir, requiredVersion, allowDownload });

export interface JavaCheck {
	required: number;

	java: JavaInfo | null;
}

export const checkInstanceJava = (baseDir: string, instanceName: string) =>
	invoke<JavaCheck>('check_instance_java', { baseDir, instanceName });

export interface LaunchRequest {
	baseDir: string;
	instanceName: string;

	accountId?: string | null;
}

export interface LaunchInfo {
	instanceName: string;
	pid: number;
	javaPath: string;
	javaVersion: number;
	playerName: string;
	online: boolean;
}

export interface RunningGame {
	instanceName: string;
	pid: number;

	startedAt: number;
	playerName: string;
	online: boolean;
}

export interface GameLogLine {
	seq: number;
	kind: 'stdout' | 'stderr';
	line: string;
}

export const launchInstance = (options: LaunchRequest) =>
	invoke<LaunchInfo>('launch_instance', { options });

export const stopInstance = (instanceName: string) =>
	invoke<boolean>('stop_instance', { instanceName });

export const runningInstances = () => invoke<RunningGame[]>('running_instances');

export const gameLog = (instanceName: string) =>
	invoke<GameLogLine[]>('game_log', { instanceName });

export const clearGameLog = (instanceName: string) =>
	invoke<void>('clear_game_log', { instanceName });

export interface ModEntry {
	fileName: string;
	filePath: string;
	modId: string;
	name: string;
	version: string;
	loader: string;
	description: string | null;
	enabled: boolean;
}

export interface ModDependency {
	modId: string;
	version: string | null;
	kind: 'required' | 'optional' | 'incompatible';
}

export type ModDependencyStatus = 'installed' | 'disabled' | 'missing' | 'runtime';

export interface ModDependencyEdge {
	fileName: string;
	modId: string;
	modName: string;
	dependencyId: string;
	requirement: string | null;
	kind: ModDependency['kind'];
	status: ModDependencyStatus;
	providers: { fileName: string; version: string; enabled: boolean }[];
}

export interface ModDependencyReport {
	relationships: ModDependencyEdge[];
	unrecognizedFiles: string[];
}

export const checkModDependencies = (baseDir: string, instanceName: string) =>
	invoke<ModDependencyReport>('check_mod_dependencies', { baseDir, instanceName });

export interface ModDetails extends ModEntry {
	size: number;
	modified: number;
	authors: string[];
	license: string | null;
	homepage: string | null;
	sources: string | null;
	issues: string | null;
	/** data URL */
	icon: string | null;
	dependencies: ModDependency[];
}

export interface ModUpdateEntry {
	id: string;
	modId: string;
	name: string;
	currentVersion: string;
	newVersion: string;
	newFileName: string | null;
	source: 'modrinth' | 'curseforge';
}

export interface PackEntry {
	icon: string | null;
	name: string;
	path: string;
	fileName: string;
	isFolder: boolean;
	size: number;
	modified: number;
	active: boolean;
}

export type WorldGameMode = 'survival' | 'creative' | 'adventure' | 'spectator' | 'unknown';

export interface WorldEntry {
	name: string;
	folder: string;
	path: string;

	icon: string | null;
	gameMode: WorldGameMode | null;
	hardcore: boolean;
	cheats: boolean;
	version: string | null;
	lastPlayed: number;
	size: number;
}

export interface ServerEntry {
	name: string;
	address: string;

	icon: string | null;
	acceptTextures: boolean;
}

export interface FileEntry {
	name: string;
	path: string;
	size: number;

	modified: number;
}

export const listMods = (baseDir: string, instanceName: string) =>
	invoke<ModEntry[]>('list_mods', { baseDir, instanceName });

export const modDetails = (baseDir: string, instanceName: string, fileName: string) =>
	invoke<ModDetails>('mod_details', { baseDir, instanceName, fileName });

export const setModEnabled = (
	baseDir: string,
	instanceName: string,
	fileName: string,
	enabled: boolean
) => invoke<void>('set_mod_enabled', { baseDir, instanceName, fileName, enabled });

export const checkModUpdates = (args: {
	baseDir: string;
	instanceName: string;
	mcVersion?: string | null;
	curseforgeApiKey?: string | null;
	modIdMap?: Record<string, number> | null;
}) => invoke<ModUpdateEntry[]>('check_mod_updates', args);

export const applyModUpdate = (baseDir: string, instanceName: string, updateId: string) =>
	invoke<void>('apply_mod_update', { baseDir, instanceName, updateId });

export const deleteMod = (baseDir: string, instanceName: string, fileName: string) =>
	invoke<void>('delete_mod', { baseDir, instanceName, fileName });

export const listResourcePacks = (baseDir: string, instanceName: string) =>
	invoke<PackEntry[]>('list_resource_packs', { baseDir, instanceName });

export const listShaderPacks = (baseDir: string, instanceName: string) =>
	invoke<PackEntry[]>('list_shader_packs', { baseDir, instanceName });

export const setActiveShader = (baseDir: string, instanceName: string, fileName: string | null) =>
	invoke<void>('set_active_shader', { baseDir, instanceName, fileName });

export const deletePack = (
	baseDir: string,
	instanceName: string,
	kind: 'resourcepacks' | 'shaderpacks',
	fileName: string
) => invoke<void>('delete_pack', { baseDir, instanceName, kind, fileName });

export const listWorlds = (baseDir: string, instanceName: string) =>
	invoke<WorldEntry[]>('list_worlds', { baseDir, instanceName });

export const openWorldFolder = (baseDir: string, instanceName: string, folder: string) =>
	invoke<void>('open_world_folder', { baseDir, instanceName, folder });

export const deleteWorld = (baseDir: string, instanceName: string, folder: string) =>
	invoke<void>('delete_world', { baseDir, instanceName, folder });

export const listServers = (baseDir: string, instanceName: string) =>
	invoke<ServerEntry[]>('list_servers', { baseDir, instanceName });

export const listScreenshots = (baseDir: string, instanceName: string) =>
	invoke<FileEntry[]>('list_screenshots', { baseDir, instanceName });

export const listInstanceLogs = (baseDir: string, instanceName: string) =>
	invoke<FileEntry[]>('list_instance_logs', { baseDir, instanceName });

export const readInstanceLog = (baseDir: string, instanceName: string, fileName: string) =>
	invoke<string>('read_instance_log', { baseDir, instanceName, fileName });

export interface BlueprintUser {
	uuid: string;
	username: string;
	createdAt: string;
}

export interface BlueprintSession {
	server: string;
	/** 藍圖庫網站；沒有設定時為 null。 */
	web: string | null;
	/** 啟動器目前選的帳號；online = Microsoft 帳號，才能登入藍圖庫。 */
	account: { id: string; playerName: string; online: boolean } | null;
	user: BlueprintUser | null;
}

export interface BlueprintTag {
	slug: string;
	name: string;
}

export type RenderStatus = 'pending' | 'rendering' | 'done' | 'failed' | 'unsupported';

export interface BlueprintImage {
	id: string;
	url: string;
	width: number;
	height: number;
}

export interface Blueprint {
	id: string;
	owner: { uuid: string; username: string };
	name: string;
	description: string;
	format: 'litematic' | 'schem';
	tags: string[];
	/** min = null 表示未知；max = null 表示沒有上限 */
	mcVersions: { min: string | null; max: string | null };
	dataVersion: number | null;
	/** [x, y, z] */
	size: [number, number, number] | null;
	totalBlocks: number | null;
	file: { name: string; size: number; sha256: string };
	cover: { url: string | null; source: 'image' | 'render' | null; imageId: string | null };
	render: {
		status: RenderStatus;
		url: string | null;
		error: string | null;
		mcVersion: string | null;
	};
	images: BlueprintImage[];
	downloadCount: number;
	viewCount: number;
	likeCount: number;
	favoriteCount: number;
	/** 登入時才有：自己有沒有點讚／收藏。 */
	viewer: { liked: boolean; favorited: boolean } | null;
	createdAt: string;
	updatedAt: string;
}

export interface BlueprintList {
	items: Blueprint[];
	page: number;
	perPage: number;
	total: number;
}

export type BlueprintSort = 'new' | 'updated' | 'downloads' | 'views' | 'likes' | 'favorites';

export interface BlueprintQuery {
	q?: string;
	owner?: string | null;
	group?: string | null;
	sort?: BlueprintSort;
	tags?: string[];
	version?: string | null;
	page?: number;
	perPage?: number;
}

export interface InstalledBlueprint {
	fileName: string;
	path: string;
	existed: boolean;
}

export interface BlueprintUpload {
	path: string;
	name: string;
	description: string;
	tags: string[];
	mcVersionMin: string;
	mcVersionMax: string;
}

/** 整份送出；版本欄位空字串代表清除。 */
export interface BlueprintPatch {
	name: string;
	description: string;
	tags: string[];
	mcVersionMin: string;
	mcVersionMax: string;
}

export interface BlueprintTerms {
	version: string;
	content: string;
	accepted: boolean;
}

export const blueprintSession = () => invoke<BlueprintSession>('blueprint_session');

export const blueprintTerms = () => invoke<BlueprintTerms | null>('blueprint_terms');

export const blueprintLogin = (termsVersion?: string) =>
	invoke<BlueprintSession>('blueprint_login', { termsVersion: termsVersion ?? null });

export const blueprintLogout = () => invoke<BlueprintSession>('blueprint_logout');

export const blueprintTags = () => invoke<BlueprintTag[]>('blueprint_tags');

export const blueprintSearch = (query: BlueprintQuery) =>
	invoke<BlueprintList>('blueprint_search', { query });

export const blueprintGet = (id: string) => invoke<Blueprint>('blueprint_get', { id });

export const blueprintInstall = (baseDir: string, instanceName: string, id: string) =>
	invoke<InstalledBlueprint>('blueprint_install', { baseDir, instanceName, id });

export const blueprintSaveAs = (id: string, targetPath: string) =>
	invoke<string>('blueprint_save_as', { id, targetPath });

/** 3D 預覽用的方塊資料（base64），交給 `App.load_preview`。 */
export const blueprintPreview = (id: string, format: string) =>
	invoke<string>('blueprint_preview', { id, format });

export const blueprintUpload = (request: BlueprintUpload) =>
	invoke<Blueprint>('blueprint_upload', { request });

export const blueprintUpdate = (id: string, patch: BlueprintPatch) =>
	invoke<Blueprint>('blueprint_update', { id, patch });

export const blueprintDelete = (id: string) => invoke<void>('blueprint_delete', { id });

export const blueprintRerender = (id: string) => invoke<Blueprint>('blueprint_rerender', { id });

export const blueprintReadImage = (path: string) => invoke<string>('blueprint_read_image', { path });

export const blueprintAddImages = (id: string, paths: string[]) =>
	invoke<Blueprint>('blueprint_add_images', { id, paths });

export const blueprintDeleteImage = (id: string, imageId: string) =>
	invoke<Blueprint>('blueprint_delete_image', { id, imageId });

export const blueprintSetCover = (id: string, imageId: string | null) =>
	invoke<Blueprint>('blueprint_set_cover', { id, imageId });

export interface Paged<T> {
	items: T[];
	page: number;
	perPage: number;
	total: number;
}

export interface BlueprintReaction {
	active: boolean;
	count: number;
}

export interface BlueprintMaterials {
	items: { item: string; count: number }[];
	total: number;
}

export type BlueprintActivityKind = 'likes' | 'favorites' | 'views' | 'downloads';

export interface BlueprintActivity {
	blueprint: Blueprint;
	at: string;
	/** 瀏覽／下載次數；點讚與收藏為 null。 */
	count: number | null;
}

export type GroupRole = 'owner' | 'admin' | 'member';

export interface BlueprintProfile {
	uuid: string;
	username: string;
	bio: string;
	createdAt: string;
	stats: { blueprints: number; downloads: number; views: number; likes: number; favorites: number };
	groups: { id: string; name: string; kind: string; role: GroupRole; avatarUrl: string | null }[];
}

export type GroupLinkType =
	| 'website'
	| 'discord'
	| 'youtube'
	| 'bilibili'
	| 'twitch'
	| 'x'
	| 'github'
	| 'qq'
	| 'other';

export interface Group {
	id: string;
	name: string;
	description: string;
	kind: string;
	joinPolicy: 'open' | 'invite';
	avatarUrl: string | null;
	bannerUrl: string | null;
	links: { type: GroupLinkType; url: string; label?: string }[];
	owner: { uuid: string; username: string };
	memberCount: number;
	blueprintCount: number;
	viewerRole: GroupRole | null;
	viewerInvite: { id: string; role: 'admin' | 'member' } | null;
	createdAt: string;
	updatedAt: string;
}

export interface GroupMember {
	uuid: string;
	username: string;
	role: GroupRole;
	joinedAt: string;
}

export interface GroupQuery {
	q?: string;
	kind?: string | null;
	member?: string | null;
	sort?: 'new' | 'members' | 'blueprints';
	page?: number;
	perPage?: number;
}

export type InviteStatus = 'pending' | 'accepted' | 'declined' | 'cancelled';

type Person = { uuid: string; username: string };

/** 伺服器之後可能會加新的 kind，不認得的就略過。 */
export type BlueprintNotification = { id: string; readAt: string | null; createdAt: string } & (
	| {
			kind: 'group_invite';
			data: {
				inviteId: string;
				group: { id: string; name: string };
				invitedBy: Person;
				role: 'admin' | 'member';
				status: InviteStatus;
			};
	  }
	| {
			kind: 'group_invite_accepted' | 'group_invite_declined';
			data: { inviteId: string; group: { id: string; name: string }; user: Person };
	  }
	| { kind: 'unknown'; data: Record<string, unknown> }
);

export const blueprintView = (id: string) => invoke<void>('blueprint_view', { id });

export const blueprintReact = (id: string, kind: 'like' | 'favorite', on: boolean) =>
	invoke<BlueprintReaction>('blueprint_react', { id, kind, on });

export const blueprintMaterials = (id: string) =>
	invoke<BlueprintMaterials>('blueprint_materials', { id });

export const blueprintActivity = (kind: BlueprintActivityKind, page: number, perPage: number) =>
	invoke<Paged<BlueprintActivity>>('blueprint_activity', { kind, page, perPage });

export const blueprintProfile = (uuid: string | null = null) =>
	invoke<BlueprintProfile>('blueprint_profile', { uuid });

export const blueprintUpdateBio = (bio: string) =>
	invoke<BlueprintProfile>('blueprint_update_bio', { bio });

export const groupKinds = () => invoke<BlueprintTag[]>('group_kinds');

export const groupList = (query: GroupQuery) => invoke<Paged<Group>>('group_list', { query });

export const groupGet = (id: string) => invoke<Group>('group_get', { id });

export const groupMembers = (id: string, page = 1) =>
	invoke<Paged<GroupMember>>('group_members', { id, page });

export const groupJoin = (id: string) => invoke<Group>('group_join', { id });

export const groupLeave = (id: string) => invoke<void>('group_leave', { id });

export const groupInviteRespond = (id: string, accept: boolean) =>
	invoke<Group | null>('group_invite_respond', { id, accept });

export const notificationList = (page = 1, unread = false) =>
	invoke<Paged<BlueprintNotification> & { unread: number }>('notification_list', { page, unread });

export const notificationUnreadCount = () => invoke<number>('notification_unread_count');

/** id 為 null 時全部標為已讀。 */
export const notificationRead = (id: string | null) => invoke<void>('notification_read', { id });

export const notificationDelete = (id: string) => invoke<void>('notification_delete', { id });

export interface SchematicFile {
	name: string;
	/** 相對 schematics/，用 / 分隔 */
	relPath: string;
	path: string;
	format: 'litematic' | 'schem' | 'nbt';
	size: number;
	modified: number;
}

export const listSchematics = (baseDir: string, instanceName: string) =>
	invoke<SchematicFile[]>('list_schematics', { baseDir, instanceName });

export const deleteSchematic = (baseDir: string, instanceName: string, relPath: string) =>
	invoke<void>('delete_schematic', { baseDir, instanceName, relPath });

export const importSchematic = (baseDir: string, instanceName: string, source: string) =>
	invoke<SchematicFile>('import_schematic', { baseDir, instanceName, source });

export interface SchematicSyncReport {
	enabled: boolean;
	sharedDir: string;
	changed: string[];
	pending: string[];
	failed: (NolauncherCmdError & { instance: string })[];
	renamed: number;
}

export const setSchematicSync = (baseDir: string, enabled: boolean) =>
	invoke<SchematicSyncReport>('set_schematic_sync', { baseDir, enabled });

/** 本機 .litematic 內容（base64），給 3D 預覽用。 */
export const readSchematic = (path: string) => invoke<string>('read_schematic', { path });

/** 從本機已下載的 client jar 抽出方塊材質；沒有就回傳 null。 */
export const localBlockAssets = (baseDir: string, version: string, prefer?: string | null) =>
	invoke<string | null>('local_block_assets', { baseDir, version, prefer });

export const packBlockAssets = (path: string) => invoke<string>('pack_block_assets', { path });

export interface ModBlockAssets {
	/** 這個模組提供的方塊命名空間，例如 `create` */
	namespaces: string[];
	name: string;
	/** 只剩方塊素材的 zip */
	path: string;
	source: 'instance' | 'modrinth';
}

/** 找藍圖用到的模組方塊素材：先找各實例（依序）的 mods/，找不到再從 Modrinth 下載。 */
export const modBlockAssets = (
	baseDir: string,
	instances: string[],
	namespaces: string[],
	mcVersion: string | null,
	download = true
) =>
	invoke<{ found: ModBlockAssets[]; missing: string[] }>('mod_block_assets', {
		baseDir,
		instances,
		namespaces,
		mcVersion,
		download
	});

export interface InstallProgress {
	instanceName: string;
	done: number;
	total: number;
	message: string;
}

export interface GameExit {
	instanceName: string;
	exitCode: number | null;
	seconds: number;
	crashed: boolean;
}

export type CrashCause =
	| { kind: 'javaTooOld'; requiredJava: number | null }
	| { kind: 'javaTooNew' }
	| { kind: 'outOfMemory' }
	| { kind: 'heapTooLarge' }
	| { kind: 'graphicsDriver' }
	| { kind: 'missingDependencies'; details: string[] }
	| { kind: 'incompatibleMods'; details: string[] }
	| { kind: 'duplicateMods'; details: string[] }
	| { kind: 'mixinFailure'; mods: string[] }
	| { kind: 'corruptedModFile'; files: string[] }
	| { kind: 'corruptedConfig'; files: string[] }
	| { kind: 'suspectedMods'; mods: string[] }
	| { kind: 'openJ9' }
	| { kind: 'nativeCrash'; frame: string | null };

export interface CrashAnalysis {
	instanceName: string;
	exitCode: number | null;
	causes: CrashCause[];
	crashReport: string | null;
	jvmReport: string | null;
	logTail: string[];
}

export const crashAnalysis = (instanceName: string) =>
	invoke<CrashAnalysis | null>('crash_analysis', { instanceName });

export const openCrashFile = (instanceName: string, kind: 'crashReport' | 'jvmReport') =>
	invoke<void>('open_crash_file', { instanceName, kind });

export interface GameOutput {
	instanceName: string;
	lines: GameLogLine[];
}

export const onInstallProgress = (
	handler: (progress: InstallProgress) => void
): Promise<UnlistenFn> =>
	listen<InstallProgress>('nolauncher://install-progress', (event) =>
		handler({ ...event.payload, message: progressMessage(event.payload.message) })
	);

function progressMessage(message: string): string {
	if (!message.startsWith('progress.')) return message;
	const translate = (m as unknown as Record<string, unknown>)[`progress_${message.slice(9)}`];
	return typeof translate === 'function' ? String(translate({})) : message;
}

export const onGameStart = (handler: (info: RunningGame) => void): Promise<UnlistenFn> =>
	listen<RunningGame>('nolauncher://game-start', (event) => handler(event.payload));

export const onGameExit = (handler: (exit: GameExit) => void): Promise<UnlistenFn> =>
	listen<GameExit>('nolauncher://game-exit', (event) => handler(event.payload));

export const onGameOutput = (handler: (output: GameOutput) => void): Promise<UnlistenFn> =>
	listen<GameOutput>('nolauncher://game-output', (event) => handler(event.payload));

export const onInstancesChanged = (handler: () => void): Promise<UnlistenFn> =>
	listen('nolauncher://instances-changed', () => handler());

export interface JavaProgress {
	version: number;

	done: number;

	total: number;

	message: string;
}

export const onJavaProgress = (handler: (progress: JavaProgress) => void): Promise<UnlistenFn> =>
	listen<JavaProgress>('nolauncher://java-progress', (event) => handler(event.payload));

export const onJavaInstalled = (handler: (java: JavaInfo) => void): Promise<UnlistenFn> =>
	listen<JavaInfo>('nolauncher://java-installed', (event) => handler(event.payload));

export interface ToolPlayerPos {
	uuid: string | null;
	x: number;
	y: number;
	z: number;
	dimension: string;
}

export interface ToolWorldInfo {
	name: string;
	/** 種子字串；level.dat 沒有種子時為 null。 */
	seed: string | null;
	dataVersion: number | null;
	/** 生成規則版本，例如 `1.21.4`、`26`；1.18 以前為 null。 */
	version: string | null;
	/** 有區域檔的維度 id。 */
	dimensions: string[];
	/** 遊戲正在使用這個世界。 */
	locked: boolean;
	players: ToolPlayerPos[];
	spawn: [number, number, number] | null;
}

export interface ToolChunkStat {
	x: number;
	z: number;
	status: string | null;
	inhabitedTime: number;
	lastUpdate: number;
	savedAt: number;
}

export interface ToolEditResult {
	report: { scanned: number; removed: number; bytesFreed: number };
	backup: string | null;
}

export interface ToolWorldRef {
	baseDir: string;
	instanceName: string;
	folder: string;
}

export interface ToolSpreadSet {
	name: string;
	dimension: string;
	spacing: number;
}

export interface ToolSlimeQuery {
	seed: string;
	centerX: number;
	centerZ: number;
	radius: number;
	step: number;
	limit: number;
	minSeparation: number;
	ringMin: number;
	ringMax: number;
}

export interface ToolSlimeSpot {
	x: number;
	z: number;
	slimeChunks: number;
	spawnableColumns: number;
	coverage: number;
	chunks: [number, number][];
}

export interface ToolClusterQuery {
	seed: string;
	version: string;
	set: string;
	centerX: number;
	centerZ: number;
	radius: number;
	minCount: number;
	ringMax: number;
	/** 覆蓋率模式下每座結構最少涵蓋比例（0–1）；null 表示整座都要在範圍內。 */
	minCoverage: number | null;
	checkBiomes: boolean;
}

export interface ToolStructureHit {
	set: string;
	structure: string | null;
	chunkX: number;
	chunkZ: number;
	blockX: number;
	blockZ: number;
}

export interface ToolStructureCluster {
	structures: ToolStructureHit[];
	afkX: number;
	afkZ: number;
	requiredRadius: number;
	coveredColumns: number;
	coverage: number;
	memberCoverage: number[];
}

export const toolsWorldInfo = (world: ToolWorldRef) =>
	invoke<ToolWorldInfo>('tools_world_info', { ...world });

export const toolsWorldRegions = (world: ToolWorldRef, dimension: string) =>
	invoke<[number, number][]>('tools_world_regions', { ...world, dimension });

/** 一個區域的 RGBA 俯視圖（512×512）；沒有區域檔時是空的。 */
export const toolsRenderRegion = (world: ToolWorldRef, dimension: string, rx: number, rz: number) =>
	invoke<ArrayBuffer>('tools_render_region', { ...world, dimension, rx, rz });

export const toolsRegionChunks = (world: ToolWorldRef, dimension: string, rx: number, rz: number) =>
	invoke<ToolChunkStat[]>('tools_region_chunks', { ...world, dimension, rx, rz });

/** 重新生成區塊：刪除存檔資料，遊戲下次載入時依種子重新生成。 */
export const toolsRegenerateChunks = (
	world: ToolWorldRef,
	dimension: string,
	chunks: [number, number][],
	backup: boolean
) => invoke<ToolEditResult>('tools_regenerate_chunks', { ...world, dimension, chunks, backup });

export interface ToolPruneCriteria {
	/** 居住時間低於這個刻數（1200 刻 = 1 分鐘）。 */
	maxInhabitedTicks: number | null;
	/** 超過這麼多天沒有載入。 */
	unloadedDays: number | null;
}

/** 依條件重新生成整個維度的區塊；兩個條件都給時要同時符合。 */
export const toolsPruneChunks = (
	world: ToolWorldRef,
	dimension: string,
	criteria: ToolPruneCriteria,
	dryRun: boolean,
	backup: boolean
) =>
	invoke<ToolEditResult>('tools_prune_chunks', {
		...world,
		dimension,
		...criteria,
		dryRun,
		backup
	});

export const toolsStructureSets = (version: string) =>
	invoke<ToolSpreadSet[]>('tools_structure_sets', { version });

/** 搜尋進度：`taskId` 是呼叫搜尋時給的 id。 */
export interface ToolProgress {
	taskId: string;
	done: number;
	total: number;
}

export const toolsSlimeSpots = (query: ToolSlimeQuery, taskId: string) =>
	invoke<ToolSlimeSpot[]>('tools_slime_spots', { query, taskId });

export const toolsStructureClusters = (query: ToolClusterQuery, taskId: string) =>
	invoke<ToolStructureCluster[]>('tools_structure_clusters', { query, taskId });

/** 取消搜尋；搜尋會以 `kind: 'cancelled'` 的錯誤結束。 */
export const toolsCancel = (taskId: string) => invoke<void>('tools_cancel', { taskId });

export const onToolsProgress = (handler: (progress: ToolProgress) => void) =>
	listen<ToolProgress>('nolauncher://tools-progress', (event) => handler(event.payload));

export function isCancelled(error: unknown) {
	return !!error && typeof error === 'object' && (error as NolauncherCmdError).kind === 'cancelled';
}

export interface BackupEntry {
	fileName: string;
	reason: string;
	createdAt: string;
	size: number;
}

export const createBackup = (baseDir: string, instanceName: string, reason = 'manual') =>
	invoke<string>('create_backup', { baseDir, instanceName, reason });

export const listBackups = (baseDir: string, instanceName: string) =>
	invoke<BackupEntry[]>('list_backups', { baseDir, instanceName });

export const deleteBackup = (baseDir: string, instanceName: string, fileName: string) =>
	invoke<void>('delete_backup', { baseDir, instanceName, fileName });

export const restoreBackup = (baseDir: string, instanceName: string, fileName: string) =>
	invoke<string>('restore_backup', { baseDir, instanceName, fileName });

export type ReplayKind = 'flashback' | 'replaymod';

export interface ReplayEntry {
	name: string;
	path: string;
	kind: ReplayKind;
	size: number;
	modified: number;
}

export const replayEditorPort = () => invoke<number>('replay_editor_port');

export const listInstanceReplays = (baseDir: string, instanceName: string) =>
	invoke<ReplayEntry[]>('list_instance_replays', { baseDir, instanceName });

export const emitReplayEditorOpen = (path: string) =>
	emit('nolauncher://replay-editor-open', { path });

export const onReplayEditorOpen = (handler: (payload: { path: string }) => void) =>
	listen<{ path: string }>('nolauncher://replay-editor-open', (event) => handler(event.payload));

export const emitModpackOpen = (path: string) => emit('nolauncher://modpack-open', { path });

export const onModpackOpen = (handler: (payload: { path: string }) => void) =>
	listen<{ path: string }>('nolauncher://modpack-open', (event) => handler(event.payload));

export type FileDropEvent =
	| { type: 'enter'; paths: string[] }
	| { type: 'over' }
	| { type: 'drop'; paths: string[] }
	| { type: 'leave' };

export async function onFileDrop(handler: (event: FileDropEvent) => void): Promise<UnlistenFn> {
	if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) {
		const { getCurrentWebview } = await import('@tauri-apps/api/webview');
		return getCurrentWebview().onDragDropEvent((event) => handler(event.payload));
	}
	return () => {};
}

export interface PreviewSpecInfo {
	id: string;
	backend: string;
	mcVersion: string;
	protocol: number;
	fabricLoader: string;
	javaVersion: number;
	displayName: string;
	estimatedDownloadMb: number;
	installed: boolean;
	running: boolean;
	diskSizeBytes: number;
	irisSupported: boolean;
	irisInstalled: boolean;
}

export type ReplayPreviewPhase =
	| { kind: 'idle' }
	| {
			kind: 'installRequired';
			specId: string;
			backend: string;
			mcVersion: string;
			displayName: string;
			estimatedDownloadMb: number;
	  }
	| {
			kind: 'installing';
			specId: string;
			done: number;
			total: number;
			message: string;
	  }
	| {
			kind: 'starting';
			specId: string;
			message: string;
	  }
	| {
			kind: 'ready';
			specId: string;
			address: string;
			port: number;
	  }
	| {
			kind: 'unsupported';
			backend: string;
			minecraft: string | null;
			reason: string;
	  }
	| {
			kind: 'error';
			specId: string | null;
			message: string;
			logTail: string[];
	  };

export interface ReplayPreviewStatusDto {
	mode: ReplayPreviewMode;
	idleTimeoutMinutes: number;
	phase: ReplayPreviewPhase;
	activeSpecId: string | null;
	specs: PreviewSpecInfo[];
}

export const replayPreviewStatus = () => invoke<ReplayPreviewStatusDto>('replay_preview_status');

export const replayPreviewInstall = (specId: string) =>
	invoke<void>('replay_preview_install', { specId });

export const replayPreviewStart = (specId: string) =>
	invoke<void>('replay_preview_start', { specId });

export const replayPreviewStop = () => invoke<void>('replay_preview_stop');

export const replayPreviewRemove = (specId: string) =>
	invoke<void>('replay_preview_remove', { specId });

/** Adds Iris to an installed preview instance (and turns the setting on); restarts a running client. */
export const replayPreviewInstallShaders = (specId: string) =>
	invoke<void>('replay_preview_install_shaders', { specId });

/** Copies shader pack zips / folders into the instance; resolves to the names written. */
export const replayPreviewImportShaderpacks = (specId: string, paths: string[]) =>
	invoke<string[]>('replay_preview_import_shaderpacks', { specId, paths });

export const revealPath = (path: string) => invoke<void>('replay_reveal_path', { path });

export const onReplayPreviewState = (handler: (phase: ReplayPreviewPhase) => void) =>
	listen<ReplayPreviewPhase>('nolauncher://replay-preview-state', (event) =>
		handler(event.payload)
	);
