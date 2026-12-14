// Loads scene-catalog.js into a vm context (as the page does, before main.js) and
// returns NoteScenes, also set as the context's global NoteScenes. Policy calls
// use the actual Rust core installed after the page's classic bootstrap.
const fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const {loadRustTestBackend}=require('./rust-test-backend.cjs');
const source=fs.readFileSync(path.join(__dirname,'../../src/core/scene-catalog.js'),'utf8');
module.exports=function catalog(context){
  vm.runInContext(source,context);
  context.NoteScenes=context.NoteScenes||context.window&&context.window.NoteScenes;
  loadRustTestBackend().installSceneCatalog(context.NoteScenes);
  return context.NoteScenes;
};
