'use strict';
// Made-up library requests for compare.cjs. Each one is answered by Node and Rust.
const P='11111111-1111-4111-8111-111111111111',Q='22222222-2222-4222-8222-222222222222',M='33333333-3333-4333-8333-333333333333',S='44444444-4444-4444-8444-444444444444';
const titles=['Amélie (2001)','EN - The Matrix (1999) [4K]','DE | Der Untergang 2004','Матрица','[FR] Léon','The.Office.S01','Alien³','ÅNGSTRÖM','A','Up','it','Spider-Man: No Way Home','Spiderman','Straße','İstanbul','100% Wolf','a_b','"Quoted" title','O\'Brien','  spaced   out  ','三体','الرسالة','Movie*Star','2012','1917 (2019)','AR| Film HD','Se7en','WALL·E','M*A*S*H','مسلسل','NL - Foo (2020) (NL)','Foo (2020)','Foo'];
const cat=(id,name)=>({category_id:String(id),category_name:name,parent_id:0});
const movie=(i,t,more)=>({num:i,name:t,stream_type:'movie',stream_id:i,stream_icon:i%5?`http://p.invalid/${i}.jpg`:'',rating:i%4?String((i%100)/10):i%8?'':null,added:i%7?String(1700000000+i*50):'',category_id:String(1+i%3),container_extension:'mp4',...more});
module.exports=async ask=>{
 const lists=async p=>{for(const k of ['movies','live','series']){await ask('DB_HAS_CATEGORIES',p,k);await ask('DB_GET_CATEGORIES',p,k);await ask('DB_GET_ALL_CATEGORIES',p,k);}for(const k of ['movie','live','series']){await ask('DB_HAS_CONTENT',p,k);await ask('DB_GET_CONTENT',p,k);}};
 const people=async p=>{for(const c of ['DB_GET_FAVORITES','DB_GET_FAVORITES_FOR_BACKUP','DB_GET_RECENT_ITEMS','DB_GET_ALL_PLAYBACK_POSITIONS','DB_LIST_VOD_SOURCE_PINS'])await ask(c,p);await ask('DB_GET_RECENT_ITEMS',p,{all:true});for(const c of ['DB_GET_GLOBAL_FAVORITES','DB_GET_ALL_GLOBAL_FAVORITES','DB_GET_RECENTLY_VIEWED'])await ask(c);};
 const books=async()=>{await ask('DB_GET_APP_PLAYLISTS');await ask('DB_GET_APP_PLAYLIST_METAS');for(const p of [P,Q,M,S,'none']){await ask('DB_GET_APP_PLAYLIST',p);await ask('DB_GET_PLAYLIST',p);await ask('DB_GET_APP_PLAYLIST_FAVORITE_CHANNELS',p);}};
 await books();await ask('PARENTAL_LOCK:SET_STATE',false);
 // Sources
 const x=(id,title,more)=>({_id:id,title,serverUrl:'http://p.invalid:8080',username:'u',password:'p&ss',count:0,importDate:'2024-05-01T10:00:00.000Z',lastUsage:'2024-05-02T10:00:00.000Z',autoRefresh:false,favorites:[],recentlyViewed:[],...more});
 await ask('DB_UPSERT_APP_PLAYLIST',x(P,'Account é',{updateDate:1714557600000,userAgent:'UA',position:2,xtreamContentTypes:['live','movie','series'],epgUrls:[],hiddenGroupTitles:['x'],extra:{a:[1,null]}}));
 await ask('DB_CREATE_PLAYLIST',{_id:Q,name:'Second',title:'Second',serverUrl:'http://q.invalid',username:'a',password:'b'});
 const item=(i,g)=>({id:'c'+i,name:'Channel '+i,url:`http://m.invalid/${i}.ts`,group:{title:g},tvg:{id:'t'+i,name:'n',url:'',logo:'http://m.invalid/l.png',rec:''},http:{referrer:'','user-agent':''},radio:'false'});
 const m3u={_id:M,title:'List ü',filename:'l.m3u',count:4,importDate:'2024-05-01T10:00:00.000Z',lastUsage:'2024-05-02T10:00:00.000Z',autoRefresh:true,url:'http://m.invalid/l.m3u',favorites:['http://m.invalid/1.ts','c2'],recentlyViewed:[],playlist:{header:{attrs:{'x-tvg-url':'http://m.invalid/g.xml'},raw:'#EXTM3U'},items:[1,2,3,4].map(i=>item(i,i%2?'News':'Spørt'))}};
 await ask('DB_UPSERT_APP_PLAYLISTS',[m3u,{_id:S,title:'Portal',macAddress:'00:1A:79:00:00:01',portalUrl:'http://s.invalid/c',count:0,importDate:'2024-05-01T10:00:00.000Z',lastUsage:'',autoRefresh:false,favorites:[{id:'9',cmd:'x'}],recentlyViewed:[],isFullStalkerPortal:true,stalkerToken:'t',hiddenStalkerCategories:{itv:['5'],vod:[]}}]);
 for(const h of [{itv:['5'],live:['1']},{itv:['*']},{itv:[' ']},{itv:'5'},{},null,{series:['a','b'],radio:[]}])await ask('DB_UPSERT_APP_PLAYLIST',{_id:S,title:'Portal',macAddress:'00:1A:79:00:00:01',portalUrl:'http://s.invalid/c',count:0,favorites:[],recentlyViewed:[],hiddenStalkerCategories:h}).then(()=>ask('DB_GET_APP_PLAYLIST',S));
 await ask('DB_MIGRATE_APP_PLAYLISTS',[m3u]);await ask('DB_UPSERT_APP_PLAYLISTS',[]);await books();
 for(const m of [{kind:'add',url:'http://m.invalid/3.ts',channelId:'c3'},{kind:'remove',url:'http://m.invalid/1.ts'},{kind:'reorder',channelIds:['c2','http://m.invalid/3.ts','zz']},{kind:'add',url:''},{kind:'x'},null])await ask('DB_MUTATE_M3U_FAVORITES',M,m);
 await ask('DB_MUTATE_M3U_FAVORITES','none',{kind:'add',url:'x'});
 const seen=i=>({source:'m3u',id:'http://m.invalid/'+i,url:'http://m.invalid/'+i,title:'C'+i,category_id:'live',added_at:'2024-01-01T00:00:00.000Z',channel_id:'c'+i});
 for(const i of [1,2,1])await ask('DB_TOUCH_M3U_HISTORY',M,seen(i));
 await ask('DB_TOUCH_M3U_HISTORY',M,{id:1});await ask('DB_TOUCH_M3U_HISTORY','none',seen(1));await books();
 // Lists
 await lists(P);
 await ask('DB_SAVE_CATEGORIES',P,[cat(1,'Zebra'),cat(2,'äpfel'),cat(3,'Action')],'movies',[2],[3]);
 await ask('DB_SAVE_CATEGORIES',P,[cat(1,'News'),cat(2,'Sport'),cat(3,'Kids')],'live',undefined,[]);
 await ask('DB_SAVE_CATEGORIES',P,[cat(1,'Drama'),cat(2,'')],'series');await ask('DB_SAVE_CATEGORIES',P,[],'series');
 await ask('DB_SAVE_CATEGORIES',Q,[cat(1,'Films'),cat(4,'More')],'movies');
 const films=titles.map((t,i)=>movie(i+1,t));films.push(movie(3,'Repeated number'),movie(200,'No category',{category_id:'99'}),movie(201,null),movie(202,'Ids',{category_id:null,category_ids:[2]}),movie(203,'Tmdb film',{tmdb:'603',year:'1999',o_name:'Orig'}),movie(204,'Number text',{stream_id:'204',rating:7.5,added:1700000001}));await ask('DB_SAVE_CONTENT',P,[movie(205,'Odd',{stream_id:'abc'})],'movie','op0');
 await ask('DB_SAVE_CONTENT',P,films,'movie','op1');await ask('DB_SAVE_CONTENT',P,films,'movie');await ask('DB_SAVE_CONTENT',P,[],'movie');
 const live=[];for(let i=1;i<=12;i++)live.push({num:i,name:i%2?'BBC '+i+' HD':'Канал '+i,stream_id:i,stream_icon:'',epg_channel_id:'e'+i,added:'1700000000',category_id:String(1+i%2),tv_archive:i%3?0:1,tv_archive_duration:i%3?'':'7',category_ids:[1+i%2,3]});
 live.push({...live[0],category_id:'3'});
 await ask('DB_SAVE_CONTENT',P,live,'live');
 await ask('DB_SAVE_CONTENT',P,[1,2,3].map(i=>({series_id:i,name:'Series '+i,cover:'http://p.invalid/s'+i,rating:'5',last_modified:'1700000'+i+'00',category_id:'1',releaseDate:'2011-04-17',backdrop_path:['http://p.invalid/b']})),'series');
 await ask('DB_SAVE_CONTENT',Q,titles.slice(0,20).map((t,i)=>movie(i+500,t,{category_id:'1'})),'movie');
 await lists(P);await lists(Q);
 for(const k of ['all','movie','series','live','vod'])for(const s of [undefined,'xtream','m3u'])await ask('DB_GET_GLOBAL_RECENTLY_ADDED',k,10,s);
 await ask('DB_GET_GLOBAL_RECENTLY_ADDED','all');
 // Visibility and locks
 const all=await ask('DB_GET_ALL_CATEGORIES',P,'movies')||[],ids=all.map(c=>c.id);
 await ask('DB_UPDATE_CATEGORY_VISIBILITY',ids.slice(0,1),true);await ask('DB_UPDATE_CATEGORY_VISIBILITY',ids,false,true);await ask('DB_UPDATE_CATEGORY_VISIBILITY',[],true);await ask('DB_UPDATE_CATEGORY_VISIBILITY',ids.slice(1,2),true);
 await ask('DB_SET_CATEGORY_LOCKS',P,'movies',[1]);await ask('DB_SET_CATEGORY_LOCKS',P,'live',[]);await ask('DB_SET_APP_STATE',`xtream-import-status:${P}:movie`,'completed');
 // Search
 const words=['a','up','it','matrix','MATRICA','матриц','amelie','Léon','spider','spiderman','spider man','strasse','straße','istanbul','İst','100%','a_b','_','%','"quoted','o\'brien','obrien','三体','三','الر','movie*','*','2012','the','','  ','foo 2020','wall-e','wall','m*a*s*h','mash','bbc','канал 2','se7en hd','series','repeated number','orig'];
 const search=async()=>{for(const w of words){await ask('DB_SEARCH_CONTENT',P,w,['movie','live','series'],false);await ask('DB_GLOBAL_SEARCH',w,['movie','live','series'],w.length%2>0,undefined,w.length%3?undefined:{limit:3,offset:1});}for(const s of [['xtream'],['m3u'],['stalker'],[]])await ask('DB_GLOBAL_SEARCH','channel',['live'],false,s);await ask('DB_SEARCH_CONTENT',P,'foo',['movie'],true);await ask('DB_SEARCH_CONTENT',P,'foo',[]);await ask('DB_GLOBAL_SEARCH','foo',['movie'],false,undefined,{limit:2});await ask('DB_GLOBAL_SEARCH','foo',['movie'],false,undefined,{limit:0,offset:-1});};
 await search();
 const match=async()=>{await ask('DB_MATCH_TITLES',[...titles,'The Matrix','nothing here','',...words]);await ask('DB_MATCH_TITLES',[]);for(const t of titles)await ask('DB_FIND_TITLE_SOURCES',{title:t,year:null,excludePlaylistId:P,keepContentId:null});for(const [title,year] of [['Foo',2020],['Foo',1999],['The Matrix',1999],['The Matrix',null]])await ask('DB_FIND_TITLE_SOURCES',{title,year});await ask('DB_FIND_TITLE_SOURCES',{title:'Foo',excludePlaylistId:P,keepContentId:33});};
 await match();
 // One item
 for(const a of [[1,P],[1,P,'live'],[1,P,'live',undefined,3],[1,P,'live',undefined,2,undefined,true],[1,P,'live',undefined,77,undefined,true],[2,P,'live',undefined,77,undefined,true],[2,P,'live',undefined,0],[1,P,'movie',undefined,undefined,true],[203,P,'movie',{tmdbId:603}],[203,P,'movie',{tmdbId:9}],[203,P,'movie',{releaseYear:1999}],[9999,P]])await ask('DB_GET_CONTENT_BY_XTREAM_ID',...a);
 const lc=(await ask('DB_GET_CATEGORIES',P,'live')||[]),row=n=>lc.find(c=>c.xtream_id===n)?.id;await ask('DB_GET_CONTENT_BY_XTREAM_ID',1,P,'live',undefined,row(1),undefined,true);
 const one=await ask('DB_GET_CONTENT_BY_XTREAM_ID',2,P,'movie'),two=await ask('DB_GET_CONTENT_BY_XTREAM_ID',203,P,'movie'),tv=await ask('DB_GET_CONTENT_BY_XTREAM_ID',1,P,'live',undefined,row(2)),tv3=await ask('DB_GET_CONTENT_BY_XTREAM_ID',1,P,'live',undefined,row(3));
 for(const m of [{backdropUrl:'http://t/b.jpg'},{tmdbId:42,releaseYear:1999,originalTitle:'O'},{tmdbId:'x',releaseYear:-1},{posterUrl:'http://t/p'},{},undefined])await ask('DB_SET_CONTENT_METADATA_IF_MISSING',one.id,m);
 // Favorites
 await ask('DB_ADD_FAVORITE',one.id,P,'http://t/2.jpg');await ask('DB_ADD_FAVORITE',one.id,P);await ask('DB_ADD_FAVORITE',two.id,P);await ask('DB_ADD_FAVORITE',tv.id,P);await ask('DB_ADD_FAVORITE',one.id,Q);await ask('DB_ADD_FAVORITE',99999,P);
 for(const c of [one,tv,tv3])await ask('DB_IS_FAVORITE',c.id,P);
 const favs=await ask('DB_GET_FAVORITES',P)||[];
 await ask('DB_REORDER_GLOBAL_FAVORITES',[{favorite_id:favs[0].favorite_id,playlist_id:P,position:5},{content_id:tv3.id,playlist_id:P,position:1}]);await people(P);
 // History
 for(const [id,at] of [[one.id,'2024-06-01T10:00:00.000Z'],[two.id],[one.id,'2023-01-01T00:00:00.000Z'],[tv.id,'2024-06-01T10:00:00.000Z'],[tv3.id,'2024-06-02T10:00:00.000Z'],[tv.id,'2024-06-01T12:00:00.000Z'],[one.id,'nonsense']])await ask('DB_ADD_RECENT_ITEM',id,P,undefined,at);
 await people(P);
 const later=i=>({kind:'live',xtreamId:i,viewedAt:'2024-07-0'+i+'T10:00:00.000Z',liveCategoryXtreamId:1});
 for(const i of [3,4])await ask('DB_ADD_RECENT_ITEM',later(i),P);
 await ask('DB_ADD_RECENT_ITEM',{xtreamId:0,viewedAt:'x'},P);await ask('DB_ADD_RECENT_ITEM',later(3),M);
 await ask('DB_GET_APP_STATE','xtream-history-recovery:'+P);
 await ask('DB_RESTORE_XTREAM_USER_DATA',P,[],[],'op2');await people(P);await ask('DB_GET_APP_STATE','xtream-history-recovery:'+P);
 await ask('DB_ADD_RECENT_ITEM',one.id,P);await ask('DB_REMOVE_RECENT_ITEM',tv.id,P);await ask('DB_REMOVE_RECENT_ITEMS_BATCH',[{contentId:two.id,playlistId:P},{liveXtreamId:4,playlistId:P}]);await ask('DB_REMOVE_RECENT_ITEMS_BATCH',[]);
 await ask('DB_GET_APP_STATE','xtream-history-recovery:'+P);await people(P);
 // Backup
 const snap=(t,more)=>({title:t,posterUrl:null,backdropUrl:null,tmdbId:null,releaseYear:null,originalTitle:null,...more});
 const back=[{contentType:'movie',xtreamId:5,addedAt:'2024-01-01T00:00:00.000Z',position:3,snapshot:snap('Old name')},{contentType:'movie',xtreamId:203,snapshot:snap('Other',{tmdbId:1})},{contentType:'series',xtreamId:77,snapshot:snap('Gone',{releaseYear:1990,catalogMissingReason:'identity_conflict'})},{contentType:'movie',xtreamId:6}];
 await ask('DB_RESTORE_XTREAM_FAVORITES',P,back,'backup-1');await ask('DB_RESTORE_XTREAM_FAVORITES',P,back,'backup-1');await ask('DB_RESTORE_XTREAM_FAVORITES',P,[{contentType:'x',xtreamId:1}],'backup-2');await ask('DB_RESTORE_XTREAM_FAVORITES',Q,back);
 await ask('DB_RESTORE_XTREAM_USER_DATA',Q,[],[{xtreamId:501,contentType:'movie',viewedAt:'2024-01-01T00:00:00.000Z'},{xtreamId:9,contentType:'movie',viewedAt:'2024-01-01T00:00:00.000Z'}]);
 await people(P);await people(Q);
 // Positions
 const pos=(i,more)=>({contentXtreamId:i,contentType:'vod',positionSeconds:12,durationSeconds:100,...more});
 await ask('DB_SAVE_PLAYBACK_POSITION',P,pos(1));await ask('DB_SAVE_PLAYBACK_POSITION',P,pos(1,{positionSeconds:50.5}));await ask('DB_SAVE_PLAYBACK_POSITIONS_BATCH',P,[pos(2),pos(3,{contentType:'episode',seriesXtreamId:9,seasonNumber:1,episodeNumber:2})]);await ask('DB_SAVE_PLAYBACK_POSITION','new-source',pos(7,{playlistType:'xtream'}));await ask('DB_SAVE_PLAYBACK_POSITIONS_BATCH',P,[]);
 await ask('DB_GET_PLAYBACK_POSITION',P,1,'vod');await ask('DB_GET_PLAYBACK_POSITION',P,1,'episode');await ask('DB_GET_SERIES_PLAYBACK_POSITIONS',P,9);await ask('DB_GET_ALL_PLAYBACK_POSITIONS',P);await ask('DB_CLEAR_PLAYBACK_POSITION',P,2,'vod');await ask('DB_CLEAR_PLAYBACK_POSITIONS_BATCH',P,[{contentXtreamId:3,contentType:'episode'}]);await ask('DB_GET_RECENT_PLAYBACK_POSITIONS',P,1);await ask('DB_REPLACE_ALL_PLAYBACK_POSITIONS',Q,[pos(5)]);await ask('DB_GET_ALL_PLAYBACK_POSITIONS',Q);await ask('DB_CLEAR_ALL_PLAYBACK_POSITIONS',Q);
 // Film details and pins
 const tm={mediaType:'movie',lookupKey:'k:é',language:'en-US',tmdbId:5,payload:'{"a":"é"}'};
 await ask('DB_SET_TMDB_METADATA',tm);await ask('DB_SET_TMDB_METADATA',{...tm,tmdbId:null,payload:'null'});await ask('DB_SET_TMDB_METADATA',{...tm,mediaType:'bad'});await ask('DB_GET_TMDB_METADATA','movie','k:é','en-US');await ask('DB_GET_TMDB_METADATA','movie','x','en-US');await ask('DB_GET_TMDB_CACHE_STATS');await ask('DB_CLEAR_TMDB_METADATA');await ask('DB_GET_TMDB_CACHE_STATS');
 const pin={matchKey:'tmdb:1',playlistId:P,contentId:2,portalType:'xtream'};
 await ask('DB_SET_VOD_SOURCE_PIN',pin,['old'],['title:a:1']);await ask('DB_SET_VOD_SOURCE_PIN',{...pin,matchKey:'tmdb:2'},['tmdb:1'],[]);await ask('DB_SET_VOD_SOURCE_PIN',{...pin,matchKey:''});await ask('DB_GET_VOD_SOURCE_PIN',['none','title:a:1']);await ask('DB_GET_VOD_SOURCE_PIN',[]);await ask('DB_LIST_VOD_SOURCE_PINS',P);await ask('DB_CLEAR_VOD_SOURCE_PIN',['tmdb:2']);await ask('DB_CLEAR_VOD_SOURCE_PIN',[]);await ask('DB_REPLACE_VOD_SOURCE_PINS',P,[pin,{...pin,matchKey:'',contentId:1},{...pin,matchKey:'z',contentId:'x'}]);await ask('DB_LIST_VOD_SOURCE_PINS',P);await ask('DB_CLEAR_VOD_SOURCE_PINS_FOR_PLAYLIST',Q);await ask('DB_CLEAR_VOD_SOURCE_PINS_FOR_PLAYLIST','');
 // Locked
 await ask('PARENTAL_LOCK:SET_STATE',true);await lists(P);await people(P);await search();await match();await ask('DB_GET_CONTENT_BY_XTREAM_ID',3,P,'movie',undefined,undefined,true);await ask('DB_GET_GLOBAL_RECENTLY_ADDED','all',50);await ask('PARENTAL_LOCK:SET_STATE',false);
 // Settings and changes of a source
 for(const [k,v] of [['a','1'],['a','2'],['b',''],['é','ü']])await ask('DB_SET_APP_STATE',k,v);await ask('DB_GET_APP_STATE','a');await ask('DB_GET_APP_STATE','nope');
 const c={playlistId:P,serverUrl:'http://p.invalid:8080/',username:'u',password:'p&ss',userAgent:'UA'};
 for(const m of [{},{password:'other'},{userAgent:''},{serverUrl:'http://p.invalid:8080/player_api.php'},{playlistId:'none'}]){await ask('DB_CHECK_XTREAM_CATALOG_CONNECTION',{...c,...m});await ask('DB_SET_APP_STATE','xtream-import-status:'+P+':live','completed',{...c,...m});}
 await ask('DB_SET_PLAYLIST_SERVER_TIMEZONE',P,{serverUrl:'http://p.invalid:8080',username:'u',password:'p&ss'},'Europe/Berlin');await ask('DB_SET_PLAYLIST_SERVER_TIMEZONE',P,{serverUrl:'http://p.invalid:8080',username:'u',password:'no'},'Asia/Tokyo');
 for(const u of [{name:'New name'},{updateDate:1720000000000},{username:'u2',password:'x'},{nonsense:1},{}])await ask('DB_UPDATE_PLAYLIST',P,u);
 await ask('DB_UPDATE_PLAYLIST',P,{updateDate:5},{...c,playlistId:Q});await books();
 // Removing
 await ask('DB_CANCEL_OPERATION','nothing');await ask('DB_CANCEL_OPERATION','');
 await ask('DB_REMOVE_FAVORITE',one.id,P);await ask('DB_REMOVE_FAVORITE',{favoriteId:favs.at(-1).favorite_id},P);await ask('DB_CLEAR_PLAYLIST_RECENT_ITEMS',P);await people(P);await ask('DB_CLEAR_RECENTLY_VIEWED');await people(Q);
 await ask('DB_SAVE_CATEGORIES',Q,[cat(8,'Once'),cat(8,'Twice')],'live');await ask('DB_GET_CATEGORIES',Q,'live');
 await ask('DB_CLEAR_XTREAM_IMPORT_CACHE',P,'series');await lists(P);
 await ask('DB_DELETE_PLAYLIST',P,'op3');await lists(P);await people(P);await books();
 await ask('DB_DELETE_ALL_PLAYLISTS','op4');await books();
};
