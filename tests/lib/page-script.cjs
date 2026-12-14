// Run a page module (src/, scenes/) in a node:vm context, with import.meta.url set to `url` (default: the file's own
// file: URL). tests/lib/modules.cjs links its imports in the same context; this is its one-file form.
//
//   const {runPageScript} = require('./lib/page-script.cjs');
//   runPageScript('src/ui/scene-notice.js', context, {url: 'https://example.test/note/src/ui/scene-notice.js?v=…'});
const {run} = require('./modules.cjs');

function runPageScript(file, context, options) {
  return run(file, context, options);
}
module.exports = {runPageScript};
