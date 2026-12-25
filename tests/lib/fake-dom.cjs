// A small stand-in DOM for node tests of the modules main.js creates (the keyboard's keys, the takes shelf's rows,
// the readout, the recorder's status lines): elements with children, attributes, classes, style, dataset, listeners and
// the few queries those modules use ('.class', 'tag', 'option[value="x"]', '.a .b'); a document with getElementById
// over every element given an id (or made on demand), createElement, body, activeElement and its own listeners.
//
//   const {document, el} = require('./lib/fake-dom.cjs')();
//   el('takes-list')                       // the element with that id (made on first use)
//   document.createElement('button').fire('click')
//   find(root, '.take-row')                // first descendant matching; findAll(root, sel)
//   text(node)                             // textContent of a subtree
class ClassList {
  constructor() { this.set = new Set(); }
  add(...c) { c.forEach(x => this.set.add(x)); }
  remove(...c) { c.forEach(x => this.set.delete(x)); }
  toggle(c, on) { const want = on === undefined ? !this.set.has(c) : !!on; if (want) this.set.add(c); else this.set.delete(c); return want; }
  contains(c) { return this.set.has(c); }
  toString() { return [...this.set].join(' '); }
}
class Style {
  setProperty(k, v) { this[k] = v; }
  getPropertyValue(k) { return this[k]; }
  removeProperty(k) { delete this[k]; }
}
function matches(node, sel) {
  if (!node || !node.tagName) return false;
  const m = /^([a-z]*)(?:\.([\w-]+))?(?:\[([\w-]+)="([^"]*)"\])?$/i.exec(sel.trim());
  if (!m) throw Error('fake-dom: unsupported selector ' + sel);
  const [, tag, cls, attr, value] = m;
  if (tag && node.tagName !== tag.toUpperCase()) return false;
  if (cls && !node.classList.contains(cls)) return false;
  if (attr && String(node[attr] ?? node.attrs[attr]) !== value) return false;
  return true;
}
function walk(node, fn) { for (const c of node.children) { if (fn(c) === false) return false; if (walk(c, fn) === false) return false; } return true; }
function findAll(root, selector) {
  const parts = selector.trim().split(/\s+/), out = [];
  walk(root, n => { if (matches(n, parts[parts.length - 1])) {
    let ok = true, at = n.parent;
    for (let i = parts.length - 2; i >= 0 && ok; i--) { while (at && !matches(at, parts[i])) at = at.parent; ok = !!at; at = at && at.parent; }
    if (ok) out.push(n);
  } });
  return out;
}
const find = (root, selector) => findAll(root, selector)[0] || null;
const text = node => node.textContent || node.children.map(text).join('');

function fakeDom({hidden = false} = {}) {
  const byId = new Map(), docListeners = {};
  let doc;
  class El {
    constructor(tag) {
      this.tagName = String(tag).toUpperCase(); this.children = []; this.parent = null; this.attrs = {}; this.on = {};
      this.classList = new ClassList(); this.style = new Style(); this.dataset = {}; this.textContent = '';
      this.disabled = false; this.value = ''; this.hidden = false; this.rect = {left: 0, top: 0, width: 0, height: 0};
    }
    get className() { return this.classList.toString(); }
    set className(v) { this.classList = new ClassList(); String(v).split(/\s+/).filter(Boolean).forEach(c => this.classList.add(c)); }
    set innerHTML(_) { this.children.forEach(c => { c.parent = null; }); this.children = []; this.textContent = ''; }
    get innerHTML() { return ''; }
    adopt(k) { if (k.parent) k.parent.children.splice(k.parent.children.indexOf(k), 1); k.parent = this; return k; }
    append(...kids) { for (const k of kids) this.children.push(this.adopt(k)); }
    appendChild(k) { this.append(k); return k; }
    prepend(...kids) { for (const k of kids.reverse()) this.children.unshift(this.adopt(k)); }
    replaceChildren(...kids) { this.children.forEach(c => { c.parent = null; }); this.children = []; this.append(...kids); }
    before(...kids) { const p = this.parent; if (!p) return; for (const k of kids) { p.adopt(k); p.children.splice(p.children.indexOf(this), 0, k); } }
    replaceWith(other) { const p = this.parent; if (!p) return; const i = p.children.indexOf(this); p.adopt(other); p.children.splice(i, 1, other); this.parent = null; }
    remove() { if (this.parent) { this.parent.children.splice(this.parent.children.indexOf(this), 1); this.parent = null; } }
    setAttribute(k, v) { this.attrs[k] = String(v); if (k === 'id') byId.set(String(v), this); }
    getAttribute(k) { return k in this.attrs ? this.attrs[k] : null; }
    removeAttribute(k) { delete this.attrs[k]; if (k === 'src') this.src = ''; }
    addEventListener(t, f) { (this.on[t] ||= []).push(f); }
    removeEventListener(t, f) { this.on[t] = (this.on[t] || []).filter(x => x !== f); }
    fire(t, event = {}) { const e = {type: t, target: this, preventDefault() {}, stopPropagation() {}, ...event}; let out; for (const f of [...(this.on[t] || [])]) out = f.call(this, e); if (this['on' + t]) out = this['on' + t](e); return out; }
    click() { return this.fire('click'); }
    focus() { doc.activeElement = this; }
    blur() { if (doc.activeElement === this) doc.activeElement = null; }
    select() {}
    querySelector(sel) { return find(this, sel); }
    querySelectorAll(sel) { return findAll(this, sel); }
    closest(sel) { let at = this; while (at && !matches(at, sel)) at = at.parent; return at || null; }
    contains(n) { while (n) { if (n === this) return true; n = n.parent; } return false; }
    getBoundingClientRect() { return this.rect; }
    get selectedOptions() { return this.children.filter(o => o.value === this.value); }
  }
  doc = {
    hidden, activeElement: null, body: new El('body'),
    createElement: tag => new El(tag),
    getElementById(id) { if (!byId.has(id)) { const e = new El('div'); e.attrs.id = id; byId.set(id, e); } return byId.get(id); },
    addEventListener(t, f) { (docListeners[t] ||= []).push(f); },
    removeEventListener(t, f) { docListeners[t] = (docListeners[t] || []).filter(x => x !== f); },
    fire(t, e = {}) { for (const f of [...(docListeners[t] || [])]) f(e); },
    listeners: docListeners,
    querySelector: sel => find(doc.body, sel),
  };
  return {document: doc, el: id => doc.getElementById(id), El, find, findAll, text, has: id => byId.has(id)};
}
module.exports = Object.assign(fakeDom, {find, findAll, text});
