// Settings → Assistant (src/ui/panels/settings-panel.ts; the native side src-tauri/src/assistant.rs) in Settings' own
// window on the fake desktop host: muted headless Chrome, its own $TMPDIR profile, no app window, no sound. Every state
// the page shows, as each assistant's own settings would say it:
//   - No access switches: Connect, then What they can do (the door to Skills, which turns the page to Skills).
//   - The screen: last used "Not yet", then "<client>" in lamps with when and the skill it ran, from note-mcp's record;
//     its readout line counts the connected assistants and the skills.
//   - Claude Code and the Claude app, one Setting each (its state line under its name, one key): Not connected → Connect
//     (the native side asked once, by id) → connected (lamp lit, the key Disconnect; the app's line says to quit and
//     reopen Claude) → Disconnect → Not connected. Another copy's path: "Connected to an older copy of NOTE", the key
//     reads Update and fixes it. The Claude app not installed, or its settings unreadable: Connect greyed, the reason in
//     its line. A change that fails: an alert with the native side's sentence, the state as it was.
//   - Claude Code with no `claude` found: the line to paste (with --scope user, the path with its space quoted) and Copy;
//     an older entry's line removes it first.
//   - Any other assistant: Copy setup copies the snippet, the path's space kept, exactly.
//   - Skills: Built in and Yours, choosing by keyboard (Return opens the chosen one's window), the screen's phrase (or a
//     summary), the ⋯ Menu (Copy to Yours; Show in Finder, Remove… asked first), Add… (a file, a refusal, the pop-up).
//   node tests/desktop-ui/assistant-settings.mjs [shots-dir]     (needs the TypeScript build; with a folder, a real-size
//                                                                 picture of the page in each state goes there)
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launch, sleep} from '../lib/browser.mjs';
import {installFakeDesktop} from '../lib/fake-desktop.mjs';

const ROOT = resolve(fileURLToPath(new URL('../../', import.meta.url)));
const SHOTS = process.argv[2] ? resolve(process.argv[2]) : null;
if (SHOTS) mkdirSync(SHOTS, {recursive: true});
const ok = text => console.log('ok', text);
const J = JSON.stringify;
const SERVER = '/Volumes/My Drive/NOTE.app/Contents/MacOS/note-mcp';
const ADD = `claude mcp add --scope user note -- '${SERVER}'`, REMOVE = 'claude mcp remove --scope user note';

const {page, close} = await launch({root: ROOT, width: 720, height: 760});
const errors = [];
page.on(m => {
  if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description?.split('\n')[0] || m.params.exceptionDetails.text);
  if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') errors.push('console.error: ' + m.params.args.map(a => a.value ?? a.description).join(' ').slice(0, 200));
});
const read = e => page.eval(e);
const set = patch => read(`__fakeDesktop.set(${J(patch)}), true`);
const fakeState = () => read(`__fakeDesktop.state()`);
const status = () => read(`document.getElementById('side-panel-status').textContent`);
const text = id => read(`document.getElementById(${J(id)}).textContent`);
const lit = id => read(`document.querySelector('#${id} .lamp').classList.contains('on')`);
/** What the foot screen's graphic drew (its data-graphic). */
const screen = () => read(`document.querySelector('#side-panel .kit-display')?.dataset.graphic ?? null`);
/** Whether a control's Setting row shows. */
const shown = id => read(`(e => !!e && !e.closest('.kit-setting').hidden && !e.closest('.kit-section').hidden)(document.getElementById(${J(id)}))`);
/** An assistant's key: its words and whether it can be pressed. */
const keyOf = slug => read(`(b => [b.textContent, !b.disabled])(document.getElementById('settings-${slug}-key'))`);
const untouched = async () => { await read(`document.activeElement?.blur?.(), true`); await page.mouse('mouseMoved', 700, 30); await sleep(250); };
const click = async id => {
  await read(`document.getElementById(${J(id)}).scrollIntoView({block: 'center'}), true`); await sleep(200);
  await page.clickOn('#' + id); await sleep(500); await untouched();
};
/** The page shown anew (another page, then Assistant): read again from what the native side says now. */
async function reopen() {
  const turn = async name => { await read(`[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Settings pages"] [role=radio]')].find(b => b.textContent === ${J(name)}).click(), true`); await sleep(400); };
  await turn('General'); await turn('Assistant');
  await sleep(300); await untouched();
}
async function shot(name) {
  if (!SHOTS) return;
  await untouched();
  const {data} = await page.send('Page.captureScreenshot', {format: 'png'});
  const file = resolve(SHOTS, name + '.png'); writeFileSync(file, Buffer.from(data, 'base64')); console.log(file);
}
try {
  await installFakeDesktop(page);
  await page.goto(page.url(`panel.html?desktop=1&panel=settings&test&mute=1&deal=sunny`));
  await page.waitFor(`!!document.querySelector('#side-panel:not([hidden]) .settings-view')`, {what: 'the Settings window'});
  await set({settings: {mcp: SERVER}});
  await page.send('Browser.grantPermissions', {permissions: ['clipboardReadWrite', 'clipboardSanitizedWrite'], origin: new URL(page.url('')).origin}).catch(() => {});
  await reopen();

  // ---- Nothing yet: no assistant has used it; every assistant not connected, each with Connect (the first the primary).
  assert.equal(await read(`[...document.querySelectorAll('#side-panel .settings-page[data-page=assistant] .kit-section > .sh')].map(e => e.textContent).join(' | ')`),
    'Connect | What they can do');
  assert.equal(await read(`document.querySelectorAll('#side-panel [role=switch]').length`), 0, 'no access switches');
  await page.waitFor(`document.querySelector('#side-panel .kit-display')?.dataset.graphic === 'last used none'`, {what: 'the screen: not used yet'});
  for (const a of ['codex', 'claude-code', 'claude-app']) {
    assert.equal(await text('settings-' + a), 'Not connected', a);
    assert.equal(await lit('settings-' + a), false, a);
    assert.deepEqual(await keyOf(a), ['Connect', true], a + ': Connect');
  }
  assert.deepEqual(await read(`[...document.querySelectorAll('#side-panel .settings-page[data-page=assistant] .kit-key.primary')].map(b => b.id)`), ['settings-claude-code-key'], 'one primary key: the first to connect');
  assert.equal(await shown('settings-claude-code-copy'), false, 'claude found: no line to paste');
  assert.equal(await text('settings-skills-count'), '5 recipes they follow in NOTE');
  await page.waitFor(`/connected 0 of 3, skills 5/.test(document.getElementById('side-panel-status').textContent)`, {what: 'the readout: connected and skills'});
  await shot('1-not-connected');
  ok('nothing yet: no switches; the screen says not yet; every assistant not connected, the first Connect the primary; the Skills door counts 5');

  // ---- The door to Skills: the page turns to Skills.
  await click('settings-show-skills');
  assert.equal(await read(`document.querySelector('#side-panel [role=radiogroup][aria-label="Settings pages"] [aria-checked=true]').textContent`), 'Skills');
  assert.equal(await read(`!document.querySelector('#side-panel .settings-page[data-page=skills]').hidden`), true);
  await reopen();
  ok('Show skills turns the page to Skills');

  // ---- Connect each: asked once by id; connected, lit, the key now Disconnect; the app says to quit and reopen Claude.
  await click('settings-claude-code-key');
  assert.deepEqual((await fakeState()).settings.assistant.changes, ['connect claudeCode']);
  assert.equal(await text('settings-claude-code'), 'Connected for every new session');
  assert.equal(await lit('settings-claude-code'), true);
  assert.deepEqual(await keyOf('claude-code'), ['Disconnect', true]);
  assert.match(await status(), /connected: start a new (Claude Code )?session/);
  await click('settings-claude-app-key');
  assert.deepEqual((await fakeState()).settings.assistant.changes, ['connect claudeCode', 'connect claudeApp']);
  assert.equal(await text('settings-claude-app'), 'Connected: quit and reopen Claude to finish');
  assert.equal(await lit('settings-claude-app'), true);
  assert.match(await status(), /quit and reopen Claude/);
  const commands = (await read(`__fakeDesktop.commands()`)).filter(c => c.name === 'desktop_settings' && /connect/.test(c.args.request.action));
  assert.ok(commands.length === 2 && commands.every(c => J(Object.keys(c.args.request).sort()) === J(['action', 'assistant'])), 'an assistant by id, never a path');
  await shot('2-both-connected');
  ok('Connect: the native side asked once by id; connected and lit, the key Disconnect; the Claude app says quit and reopen');

  // ---- Last used: note-mcp's record, named and timed, with the skill it ran; read again when the window comes back.
  await set({settings: {assistant: {lastUsed: {client: 'Claude Code', at: Date.now() - 5 * 60_000, skill: 'Build a drum groove', skillAt: Date.now() - 6 * 60_000}}}});
  await read(`window.dispatchEvent(new Event('focus')), true`); await sleep(500);
  assert.equal(await screen(), 'last used Claude Code ran Build a drum groove');
  assert.match(await status(), /connected 2 of 3/);
  assert.equal(await text('settings-claude-app'), 'Connected: quit and reopen Claude to finish', 'still says to reopen Claude');
  await shot('3-connected-last-used');
  ok('Last used: Claude Code on the screen, with the skill it ran; read again when the window comes back');

  // ---- Disconnect the app: not connected again.
  await click('settings-claude-app-key');
  assert.equal(await text('settings-claude-app'), 'Not connected');
  assert.deepEqual(await keyOf('claude-app'), ['Connect', true]);
  assert.deepEqual((await fakeState()).settings.assistant.changes.at(-1), 'disconnect claudeApp');
  ok('Disconnect: taken out, Connect offered again');

  // ---- An older copy (the app moved): Update fixes it.
  await set({settings: {assistant: {claudeCode: 'older', claudeApp: 'older'}}});
  await reopen();
  for (const a of ['claude-code', 'claude-app']) {
    assert.equal(await text('settings-' + a), 'Connected to an older copy of NOTE', a);
    assert.equal(await lit('settings-' + a), false, a);
    assert.deepEqual(await keyOf(a), ['Update', true], a);
  }
  await shot('4-older-copy');
  await click('settings-claude-code-key');
  assert.equal(await text('settings-claude-code'), 'Connected for every new session');
  assert.deepEqual((await fakeState()).settings.assistant.changes.at(-1), 'connect claudeCode', 'Update is a connect');
  ok('an older copy: "Connected to an older copy of NOTE", Update connects this one');

  // ---- The Claude app not installed, or its settings unreadable: Connect greyed, the reason said.
  await set({settings: {assistant: {claudeApp: 'missing'}}});
  await reopen();
  assert.equal(await text('settings-claude-app'), 'Not installed: install Claude and open it once');
  assert.deepEqual(await keyOf('claude-app'), ['Connect', false]);
  await shot('5-app-not-installed');
  await set({settings: {assistant: {claudeApp: 'unreadable'}}});
  await reopen();
  assert.equal(await text('settings-claude-app'), 'Its settings file is not valid; NOTE leaves it alone');
  assert.deepEqual(await keyOf('claude-app'), ['Connect', false]);
  ok('the Claude app not installed, or its settings unreadable: Connect greyed, the reason in its line');

  // ---- A change that fails: an alert with the native side's sentence; the state as it was.
  await set({settings: {assistant: {claudeApp: 'none', fail: 'The Claude app was not connected. NOTE could not write its settings: the disk is full.'}}});
  await reopen();
  await click('settings-claude-app-key');
  const alerts = (await fakeState()).alerts;
  assert.deepEqual(alerts.at(-1) && [alerts.at(-1).message, alerts.at(-1).detail], ['The Claude app was not connected.', 'NOTE could not write its settings: the disk is full.']);
  assert.equal(await text('settings-claude-app'), 'Not connected', 'the state as it was');
  assert.deepEqual(await keyOf('claude-app'), ['Connect', true], 'Connect usable again');
  ok('a failed change: an alert with the sentence; the state as it was, Connect usable');

  // ---- No `claude` found: the line to paste, with --scope user and the path's space quoted, and Copy.
  await set({settings: {assistant: {claudeCode: 'none', found: false}}});
  await reopen();
  assert.equal(await text('settings-claude-code'), 'Not connected: Claude Code was not found on this Mac');
  assert.deepEqual([...await keyOf('claude-code'), await shown('settings-claude-code-copy')], ['Connect', false, true], 'the line instead of Connect');
  assert.equal(await read(`document.getElementById('settings-claude-code-line').title`), ADD);
  await click('settings-claude-code-copy');
  assert.equal(await read(`navigator.clipboard.readText()`), ADD, 'the exact line on the clipboard');
  assert.match(await status(), /copied: paste it in Terminal/);
  await shot('6-claude-code-not-found');
  await set({settings: {assistant: {claudeCode: 'older'}}});
  await reopen();
  assert.equal(await read(`document.getElementById('settings-claude-code-line').title`), REMOVE + ' && ' + ADD, 'an older entry goes first');
  await set({settings: {assistant: {claudeCode: 'connected'}}});
  await reopen();
  assert.deepEqual([...await keyOf('claude-code'), await shown('settings-claude-code-copy')], ['Disconnect', true, false], 'connected: no line, Disconnect');
  const asked = (await fakeState()).settings.assistant.changes.length;
  await click('settings-claude-code-key');
  assert.equal(await read(`navigator.clipboard.readText()`), REMOVE, 'Disconnect copies the line that removes it');
  assert.equal((await fakeState()).settings.assistant.changes.length, asked, 'and asks the native side nothing');
  ok('no claude found: the line (--scope user, the space quoted) to copy; an older entry removed first; Disconnect copies its line');

  await set({settings: {assistant: {codex: 'none'}}});
  await reopen();
  assert.deepEqual(await keyOf('codex'), ['Connect', true]);
  await click('settings-codex-key');
  assert.equal((await fakeState()).settings.assistant.changes.at(-1), 'connect codex');
  assert.equal(await text('settings-codex'), 'Configured for new Codex sessions');
  await click('settings-codex-key');
  assert.equal((await fakeState()).settings.assistant.changes.at(-1), 'disconnect codex');
  await set({settings: {assistant: {codex: 'occupied'}}});
  await reopen();
  assert.deepEqual(await keyOf('codex'), ['Connect', false]);
  ok('Codex connects and disconnects. A conflicting server name is protected.');

  // ---- Any other assistant: Copy setup, the snippet exact, the space kept.
  await click('settings-mcp-snippet-copy');
  assert.equal(await read(`navigator.clipboard.readText()`), J({mcpServers: {note: {command: SERVER}}}));
  ok('any other assistant: Copy setup copies the snippet exactly, the space kept');

  // ---- Settings → Skills: the folders, choosing, Return opens the chosen one in its own window, the ⋯ Menu, Add….
  const dialogs = async () => (await fakeState()).dialogs;
  const turnTo = async name => { await read(`[...document.querySelectorAll('#side-panel [role=radiogroup][aria-label="Settings pages"] [role=radio]')].find(b => b.textContent === ${J(name)}).click(), true`); await sleep(500); };
  await set({skills: {yours: [{name: 'lo-fi-tape-version', title: 'Lo-fi tape version', summary: 'Your song, warm and worn like a cassette', description: 'Tape.', say: null, icon: 'tape', intro: '', steps: ['Master it quietly.'], notes: []}]}});
  await turnTo('Skills');
  await page.waitFor(`document.querySelectorAll('.skill-row').length === 6`, {what: 'five built in and one of yours'});
  assert.deepEqual(await read(`[...document.querySelectorAll('.skills-view .sound-folder')].map(f => f.querySelector('.name').textContent + ' ' + f.querySelector('.count').textContent)`), ['Built in 5', 'Yours 1']);
  assert.equal(await read(`document.querySelector('.skill-row.lit > .main').dataset.skill`), 'drums-from-a-song', 'the first is chosen');
  assert.equal(await read(`document.querySelector('.skill-row[data-skill=drums-from-a-song] .name').textContent`), 'Build a drum groove');
  assert.equal(await read(`document.querySelector('.skill-row[data-skill=make-an-instrument] .name').textContent`), 'Describe a sound');
  assert.equal(await read(`document.querySelector('.skill-row[data-skill=instrument-from-a-record] .name').textContent`), 'Build an instrument');
  assert.equal(await screen(), 'say “Build a groove with my kit”');
  // The keyboard: Down to the next row, Space chooses it (its phrase on the screen), Return opens it.
  await read(`document.querySelector('.skill-row > .main[data-skill=drums-from-a-song]').focus(), true`);
  await page.key('ArrowDown'); await page.key(' '); await sleep(300);
  assert.equal(await read(`document.querySelector('.skill-row.lit > .main').dataset.skill`), 'make-an-instrument');
  assert.equal(await read(`document.activeElement.dataset.skill`), 'make-an-instrument', 'focus stays on the chosen row');
  assert.match(await screen(), /^say “Make me a warm/);
  await page.key('Enter'); await sleep(300);
  assert.equal((await dialogs()).skill?.asked, 1, 'Return on the chosen row opens its window');
  assert.equal(await read(`localStorage.getItem('note.skill-window.v1')`), 'make-an-instrument');
  // A skill with no phrase: its summary, unquoted.
  await read(`document.querySelector('.skill-row > .main[data-skill=lo-fi-tape-version]').click(), true`); await sleep(300);
  assert.match(await screen(), /^say Your song, warm and \/? ?worn like a cassette$/, 'its summary, no quotes');
  // The ⋯ Menu: NOTE's own copy; Yours show and remove (asked first).
  const menuOf = async skill => { await page.clickOn(`.skill-row[data-skill=${skill}] .skill-more`); await page.waitFor(`!!document.querySelector(".kit-pop [role=menuitem]")`, {what: "the skill’s menu"});
    const items = await read(`[...document.querySelectorAll('.kit-pop [role=menuitem]')].map(r => r.dataset.label)`); await page.key('Escape'); await sleep(200); return items; };
  assert.deepEqual(await menuOf('lo-fi-tape-version'), ['Open', 'Show in Finder', 'Remove…']);
  await read(`document.querySelector('.skill-row > .main[data-skill=master-my-song]').click(), true`); await sleep(300);
  assert.deepEqual(await menuOf('master-my-song'), ['Open', 'Copy to Yours']);
  await page.clickOn('.skill-row[data-skill=master-my-song] .skill-more'); await page.waitFor(`!!document.querySelector('.kit-pop [role=menuitem]')`, {what: 'the skill’s menu'});
  await read(`[...document.querySelectorAll('.kit-pop [role=menuitem]')].find(r => r.dataset.label === 'Copy to Yours').click(), true`);
  await page.waitFor(`document.querySelector('.skill-row.lit > .main')?.dataset.skill === 'master-my-song-mine'`, {what: 'the copy chosen'});
  assert.equal(await read(`document.querySelector('.skill-row.lit .name').textContent`), 'Master my song, my version');
  await set({confirmAnswer: false});
  // The copy joins the end of Yours, below the list's window: scrolled to, as a person would.
  // (Asked again until its ⋯ is what a click there would hit: the list may still be settling.)
  await page.waitFor(`(() => { const row = document.querySelector('.skill-row[data-skill=master-my-song-mine]'); row.scrollIntoView({block: 'nearest'});
    const more = row.querySelector('.skill-more'), r = more.getBoundingClientRect(); return more.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)); })()`, {what: 'the copy\'s menu key in view'});
  await sleep(200);
  await page.clickOn('.skill-row[data-skill=master-my-song-mine] .skill-more'); await page.waitFor(`!!document.querySelector('.kit-pop [role=menuitem]')`, {what: 'the skill’s menu'});
  await read(`[...document.querySelectorAll('.kit-pop [role=menuitem]')].find(r => r.dataset.label === 'Remove…').click(), true`); await sleep(400);
  assert.equal((await fakeState()).alerts.at(-1).confirm, 'Remove', 'asked first');
  assert.equal(await read(`document.querySelectorAll('.skill-row').length`), 7, 'Cancel: nothing removed');
  await set({confirmAnswer: true});
  await page.clickOn('.skill-row[data-skill=master-my-song-mine] .skill-more'); await page.waitFor(`!!document.querySelector('.kit-pop [role=menuitem]')`, {what: 'the skill’s menu'});
  await read(`[...document.querySelectorAll('.kit-pop [role=menuitem]')].find(r => r.dataset.label === 'Remove…').click(), true`);
  await page.waitFor(`document.querySelectorAll('.skill-row').length === 6`, {what: 'the copy removed'});
  assert.deepEqual((await fakeState()).skills.trash.map(s => s.name), ['master-my-song-mine']);
  // Add…: the kit Menu; Choose a file… imports (a refusal is an alert with its sentence); Ask your assistant… opens the pop-up.
  await page.clickOn('#skills-add'); await sleep(300);
  assert.deepEqual(await read(`[...document.querySelectorAll('.kit-pop [role=menuitem]')].map(r => r.dataset.label)`), ['Choose a file…', 'Ask your assistant…']);
  await page.key('Escape'); await sleep(200);
  await set({skills: {choose: {error: 'NOTE can\'t add it as a skill. It has no name.'}}});
  await page.clickOn('#skills-add'); await sleep(300); await page.key('ArrowDown'); await page.key('Enter'); await sleep(500);
  assert.deepEqual([(await fakeState()).alerts.at(-1).message, (await fakeState()).alerts.at(-1).detail], ['NOTE can\'t add it as a skill.', 'It has no name.']);
  await set({skills: {choose: null}});
  await set({skills: {choose: {name: 'voice-memo-to-piano', title: 'Voice memo to piano', summary: 'A hummed tune, played back on the piano', description: 'Voice.', say: 'Turn this voice memo into a piano part', icon: 'mic'}}});
  await page.clickOn('#skills-add'); await sleep(300); await page.key('ArrowDown'); await page.key('Enter');
  await page.waitFor(`document.querySelector('.skill-row.lit > .main')?.dataset.skill === 'voice-memo-to-piano'`, {what: 'the added skill chosen'});
  await page.clickOn('#skills-add'); await sleep(300); await page.key('ArrowDown'); await page.key('ArrowDown'); await page.key('Enter'); await sleep(300);
  assert.equal((await dialogs())['skill-add']?.asked, 1, 'Ask your assistant… opens the pop-up');
  await shot('7-skills');
  ok('Skills: folders, choosing by keyboard, Return opens its window, a phrase or its summary on the screen, the ⋯ Menu, Copy to Yours, Remove… asked first, Add… (a file, a refusal, the pop-up)');

  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS Settings → Assistant: no switches, the Skills door, last used with its skill, connect, disconnect, older copy, not installed, unreadable, a failure, no claude, Copy setup; Skills');
} finally { close(); }
