// The small panels of debug builds (IPTVCRAFT_PANELS=1). checks/angular.cjs --release leaves them out.
export {mountHosted} from './hosted.js';
export {createPlayers,playerPanel} from './players.js';
export {createCatalog} from './catalog.js';
export {mountCatalog} from './catalog-ui.js';
export {createSources} from './sources.js';
export {mountSources} from './source-ui.js';
export {installSearch} from './search.js';
document.head.append(Object.assign(document.createElement('link'),{rel:'stylesheet',href:'catalog.css'}));
