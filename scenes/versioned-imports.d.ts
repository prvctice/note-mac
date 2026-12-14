/* Imports that carry a dev cache key (`./fish.js?v=opal61`). The runtime URL must stay exactly as written (in a dev
   checkout two keys are two module instances; releases stamp every ?v= alike), but TypeScript cannot resolve a
   specifier with a query, so each one is declared here as the module it names. One line per distinct specifier; a
   new or changed key needs its line. Types only. */
declare module '*/fish.js?v=opal61' { const m: typeof import('./aquarium/fish.js'); export = m; }
declare module '*/light-rig.js?v=opal61' { const m: typeof import('./aquarium/light-rig.js'); export = m; }
declare module '*/logo.js?v=opal61' { const m: typeof import('./aquarium/logo.js'); export = m; }
declare module '*/optics.js?v=opal61' { const m: typeof import('./aquarium/optics.js'); export = m; }
declare module '*/performance.js?v=opal61' { const m: typeof import('./aquarium/performance.js'); export = m; }
declare module '*/water.js?v=opal61' { const m: typeof import('./aquarium/water.js'); export = m; }
declare module '*/lighting.js?v=optical40' { const m: typeof import('./aquarium/lighting.js'); export = m; }
declare module '*/opal.js?v=opal61' { const m: typeof import('./aquarium/opal.js'); export = m; }
declare module '*/performance.js?v=optical40' { const m: typeof import('./aquarium/performance.js'); export = m; }
declare module '*/refraction.js?v=optical40' { const m: typeof import('./aquarium/refraction.js'); export = m; }
declare module '*/shop-light.js?v=opal61' { const m: typeof import('./aquarium/shop-light.js'); export = m; }
declare module '*/film.js?v=opal61' { const m: typeof import('./aquarium/film.js'); export = m; }
declare module '*/glare.js?v=opal61' { const m: typeof import('./aquarium/glare.js'); export = m; }
declare module '*/glass-optics.js?v=opal61' { const m: typeof import('./aquarium/glass-optics.js'); export = m; }
declare module '*/app-scene.js?v=opal61' { const m: typeof import('./aquarium/app-scene.js'); export = m; }
declare module '*/logo.js?v=drift2' { const m: typeof import('./constellation/logo.js'); export = m; }
declare module '*/overflow-physics.js?v=2' { const m: typeof import('./overflow/overflow-physics.js'); export = m; }
declare module '*/waves.js?v=rotational-drift' { const m: typeof import('./shared-pool/waves.js'); export = m; }
declare module '*/atmosphere.js?v=steady-air' { const m: typeof import('./shared-pool/atmosphere.js'); export = m; }
declare module '*/beams.js?v=crimson-1' { const m: typeof import('./shared-pool/beams.js'); export = m; }
declare module '*/dreams.js?v=room-light-2' { const m: typeof import('./shared-pool/dreams.js'); export = m; }
declare module '*/logo.js?v=drag-1' { const m: typeof import('./shared-pool/logo.js'); export = m; }
declare module '*/overflow-scene.js?v=10' { const m: typeof import('./overflow/overflow-scene.js'); export = m; }
