'use strict';
// Verdict for every preload name without a direct route. The Angular screens still lack all of them.
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
const review=[
['panel','hosted','Hosted server panel. Optional connector itself never executed.','hostedCloudflareControl hostedServerControl hostedServerAccessCode hostedDeviceControl onRemoteControlCommand updateRemoteControlStatus getLocalIpAddresses onChannelChange'],
['panel','hosted','Connect to another server. Pair or token, DPAPI storage, manual exchange.','sourceSyncConnection sourceSyncSavedConnection sourceSyncRequest sourceSyncConfigure sourceSyncDisconnect sourceSyncForget sourceSyncLocalSources'],
['gap','','No automatic background sync, offline journal or resync after sleep. Exchange is manual.','onSourceSyncResume historyLocalRequest favoritesLocalRequest activityLocalRequest'],
['panel','embedded','Embedded player controls, recording, relative steps and fit.','onPlaybackPositionUpdate startEmbeddedMpvRecording stopEmbeddedMpvRecording onEmbeddedMpvSessionUpdate createEmbeddedMpvSession loadEmbeddedMpvPlayback setEmbeddedMpvBounds setEmbeddedMpvPaused seekEmbeddedMpv seekEmbeddedMpvBy setEmbeddedMpvVolume setEmbeddedMpvSpeed setEmbeddedMpvVideoFit setEmbeddedMpvAspect disposeEmbeddedMpvSession'],
['internal','embedded','Native child surface needs no renderer frame bridge or warm-up.','getEmbeddedMpvSupport prepareEmbeddedMpv attachEmbeddedMpvFrameView detachEmbeddedMpvFrameView'],
['panel','embedded --captions','CC panel. The interactive picker is bypassed by the fixture.','craftMedia setEmbeddedMpvAudioTrack setEmbeddedMpvSubtitleTrack addEmbeddedMpvSubtitle setEmbeddedMpvSubtitleDelay setEmbeddedMpvSubtitleStyle selectEmbeddedMpvSubtitleFile'],
['panel','catalog','Library Files view. The folder dialog is bypassed by the fixture.','getEmbeddedMpvDefaultRecordingFolder selectEmbeddedMpvRecordingFolder downloadsGetDefaultFolder downloadsSelectFolder downloadsClearCompleted downloadsUpdateMetadata'],
['panel','sources','Playlists and guide panel.','getEpgMapping getEpgMappingsBatch setEpgMapping deleteEpgMapping xtreamStartupRefreshVersion getEpgChannelMetadata getEpgChannels searchEpgChannels openEpgFileDialog clearEpgData reconcileEpgSources probeStreamUrl setUserAgent dbCreatePlaylist dbGetPlaylist dbUpsertAppPlaylist dbUpsertAppPlaylists dbGetAppPlaylists dbGetAppPlaylistMetas dbGetAppPlaylist dbUpdatePlaylist dbDeletePlaylist dbDeleteAllPlaylists dbSetPlaylistServerTimezone'],
['panel','catalog','Library favorites, history, pins, progress, details, groups and locks.','dbMutateM3uFavorites dbTouchM3uHistory dbGetAppPlaylistFavoriteChannels dbIsFavorite dbClearPlaylistRecentItems dbSetTmdbMetadata dbGetVodSourcePin dbGetSeriesPlaybackPositions setParentalLockState dbGetCategories dbGetAllCategories dbUpdateCategoryVisibility dbSetCategoryLocks dbGetContent dbSetContentMetadataIfMissing'],
['panel','profile','Profile import, storage and rollback.','dbMigrateAppPlaylists dbRecoverLegacyPlaylists updateSettings'],
['internal','sources','Atomic snapshots replace row writes, import caches and progress events.','dbHasCategories dbSaveCategories dbHasContent dbSaveContent dbCancelOperation onDbOperationEvent onDbSaveContentProgress removeDbSaveContentProgress dbDeleteXtreamContent dbClearXtreamImportCache dbGetContentByXtreamId dbCheckXtreamCatalogConnection dbRestoreXtreamUserData dbRestoreXtreamFavorites dbDeferXtreamLiveHistory compactM3uFavoritesEnabled compactM3uHistoryEnabled dbClearVodSourcePinsForPlaylist resetHostConnectivityGuard getEpgProgramCoverage onPlayerError'],
['gap','','No import or export of the Electron JSON backup. Whole-profile backup is command line only.','dbGetFavoritesForBackup dbGetAllPlaybackPositions dbReplaceAllPlaybackPositions dbListVodSourcePins dbReplaceVodSourcePins'],
['gap','','Local playlists must be selected again. No automatic update from a file path.','updatePlaylistFromFilePath'],
['gap','','No single switch for all guides. Automatic refresh is set per guide.','setEpgEnabled'],
['gap','','No portal debug event view.','onPortalDebugEvent'],
];
const names=new Set(require('./bridge-map.json').filter(x=>x.route==='disabled').map(x=>x.name)),rows=[];
for(const [verdict,suite,note,list] of review)for(const name of list.split(' ')){assert(names.delete(name),name);rows.push({name,verdict,suite,note});}
assert.deepEqual([...names],[]);
const counts={};for(const r of rows)counts[r.verdict]=(counts[r.verdict]||0)+1;
fs.writeFileSync(path.join(__dirname,'p15-routes.json'),JSON.stringify({counts,otherGaps:[
 'Angular screens cannot add or play online sources. They need these routes or a local gateway. Use the panels.',
 'No automatic reconnect or custom mpv options in embedded playback.',
 'Portal catalogs store the first 40 pages per type. Search portal reaches the rest.',
 'Imported Electron Stalker rows need the portal added again before playback.',
 'Saved downloads use generated file names.',
 'TMDB needs an ID from the provider. No title search.'
],rows},null,1)+'\n');
console.log(rows.length,counts);
