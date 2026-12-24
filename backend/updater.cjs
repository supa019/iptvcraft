'use strict';
// Self-updates are disabled in this portable edition, as in the reference build.
const {EventEmitter}=require('node:events');
const autoUpdater=Object.assign(new EventEmitter(),{autoDownload:false,logger:null,checkForUpdates:async()=>null,downloadUpdate:async()=>[],quitAndInstall(){},setFeedURL(){},isUpdaterActive:()=>false});
module.exports={autoUpdater,CancellationToken:class{cancel(){}}};
