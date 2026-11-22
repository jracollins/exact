import { test, expect } from 'bun:test';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { runTests } from '../../scripts/agent-test.mjs';
import { suiteBrowser } from '../../scripts/agent-launch.mjs';
import { webCompiler } from './module.mjs';

const root = resolve(import.meta.dir, '../..');

async function build(dir) {
  const run = Bun.spawn([process.execPath, 'host/web-js/build.mjs', dir, '--out', resolve(dir, 'dist'), '--render', 'none'], {
    cwd: root, env: { ...process.env, EXACT_APP_DIR: dir }, stdout: 'pipe', stderr: 'pipe',
  });
  const [status, stdout, stderr] = await Promise.all([run.exited, new Response(run.stdout).text(), new Response(run.stderr).text()]);
  expect({ status, error: status ? stdout + stderr : '' }).toEqual({ status: 0, error: '' });
  return Bun.serve({ hostname: '127.0.0.1', port: 0, async fetch(req) {
    const path = new URL(req.url).pathname, file = Bun.file(resolve(dir, 'dist', path === '/' ? 'index.html' : path.slice(1)));
    return await file.exists() ? new Response(file) : new Response('not found', { status: 404 });
  } });
}

// `a and b and c` binds each left operand as a local that both arms of its choice drop; the choice
// written as `(c?a:b)` (code.rs `ternary`) must leave the locals as the arms do, or the second `and`
// binds one local and reads the first, and is `a and c`. Here that fired the task while `locked`,
// and `check` said "all"; in an app, an action handed an empty path parameter and trapped.
test('a chain of ands reads each operand, in a task condition and in an action that calls another', async () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const dir = mkdtempSync(resolve(root, 'target/and-chain-test-'));
  let page;
  try {
    writeFileSync(resolve(dir, 'app.json'), JSON.stringify({ name: 'And Chain', app: { id: 'test.and-chain', name: 'And Chain' }, host: { web: {} } }));
    writeFileSync(resolve(dir, 'app.contract'), `fn pickOf(list: string[], tab: string, otherwise: string): string =
  match first(list.filter(x => x.startsWith(\`\${tab}:\`))) { case some(x) => x.slice(tab.length + 1), case none => otherwise }

component App
  state split = true
  state locked = true
  state tab = "chat"
  state opened = ["work:w1", "chat:abc"]
  state out = "none"
  state hands = 0
  task pushes when split and not locked and pickOf(opened, tab, "") != ""
    after(1, hand)
  action show(name: string, id: string)
    out = \`\${name} \${id}\`
  action hand
    show(tab, pickOf(opened, tab, ""))
    hands = hands + 1
  action unlock
    locked = false
  action check
    out = split and not locked and tab != "" ? "all" : "not all"
  view
    column
      button "unlock" press=unlock testId="unlock"
      button "check" press=check testId="check"
      text \`\${out} \${hands}\` testId="out"
`);
    const file = resolve(dir, 'app.test.contract');
    writeFileSync(file, `test "each operand counts"
  clock +10
  tap "check"
  expect text "out" == "not all 0"
  tap "unlock"
  clock +10
  expect text "out" == "chat abc 1"
  tap "check"
  expect text "out" == "all 1"
`);
    page = await build(dir);
    const r = await runTests({ host: 'web', file, app: dir, url: page.url.href });
    expect(r.results.map(x => x.failures)).toEqual([[]]);
  } finally {
    page?.stop(true);
    rmSync(dir, { recursive: true, force: true });
  }
}, 180_000);

// A component's `"symbol:icon." + name` with a literal `name` folds to a literal source (fn_fold.rs),
// which the lowering must write as the icon's source form, as it writes an authored literal one
// (symbols.rs `roles`): the web build writes a literal source in the element's attributes, and a
// bare `symbol:icon.<name>` there is no role and draws nothing.
test('an icon named by a literal prop is drawn at each use', async () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const dir = mkdtempSync(resolve(root, 'target/folded-icon-test-'));
  let page, browser;
  try {
    writeFileSync(resolve(dir, 'app.json'), JSON.stringify({ name: 'Folded Icon', app: { id: 'test.folded-icon', name: 'Folded Icon' }, host: { web: {} } }));
    mkdirSync(resolve(dir, 'assets/icons'), { recursive: true });
    writeFileSync(resolve(dir, 'assets/icons/square.svg'), '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 4H20V20H4Z"/></svg>');
    writeFileSync(resolve(dir, 'assets/icons/wide.svg'), '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 8H22V16H2Z"/></svg>');
    writeFileSync(resolve(dir, 'app.forma'), 'forma folded\n\nicons\n  icon.square = icon(svg "icons/square.svg")\n  icon.wide = icon(svg "icons/wide.svg")\n');
    writeFileSync(resolve(dir, 'app.contract'), `component App
  view
    column
      Icon(name="square", at="a")
      Icon(name="wide", at="b")
      Icon(name="square", at="c")

component Icon
  props
    name: string
    at: string
  view
    row
      image ("symbol:icon." + name) width=20 height=20 testId=\`icon-\${at}\`
`);
    page = await build(dir);
    browser = await suiteBrowser();
    const tab = await browser.newPage();
    await tab.goto(page.url.href);
    await tab.waitForFunction(() => document.querySelectorAll('img[data-testid^="icon-"]').length === 3);
    // Each drawn: its source an icon form, a path, and the mask the path makes.
    await tab.waitForFunction(() => [...document.querySelectorAll('img[data-testid^="icon-"]')].every(e => e.style.getPropertyValue('--exact-symbol-mask')));
    const drawn = await tab.evaluate(() => [...document.querySelectorAll('img[data-testid^="icon-"]')].map(e => [
      e.dataset.testid, e.getAttribute('data-symbol-source').split('|').at(-1), e.getAttribute('data-symbol-path')]));
    expect(drawn).toEqual([['icon-a', 'icons/square.svg', 'M4 4H20V20H4Z'], ['icon-b', 'icons/wide.svg', 'M2 8H22V16H2Z'], ['icon-c', 'icons/square.svg', 'M4 4H20V20H4Z']]);
  } finally {
    await browser?.close();
    page?.stop(true);
    rmSync(dir, { recursive: true, force: true });
  }
}, 180_000);

// An icon's source form carries its whole path (`symbol:icon|sf|viewBox|path|svg`). Each literal
// source (a folded `"symbol:icon." + name`, an authored one, a choice of two) and the symbol table's
// entry for the icon are one module constant (attrs_object.rs, code.rs `Opcode::Str`, symbols.rs
// `table`), so the path is written once however many images show it: written at every use, a large
// app's icon strings grew from 6.7 KB to 324 KB, and gzip's window could not share far copies.
const PATHS = {
  history: 'M13 3a9 9 0 0 0-9 9H1l3.89 3.89.07.14L9 12H6c0-3.87 3.13-7 7-7s7 3.13 7 7-3.13 7-7 7c-1.93 0-3.68-.79-4.94-2.06l-1.42 1.42A8.954 8.954 0 0 0 13 21a9 9 0 0 0 0-18zm-1 5v5l4.28 2.54.72-1.21-3.5-2.08V8H12z',
  settings: 'M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z',
  plus: 'M19 13h-6v6h-2v-6H5v-2h6V5h2v6h6v2zM4.5 3.5h15c.55 0 1 .45 1 1v15c0 .55-.45 1-1 1h-15c-.55 0-1-.45-1-1v-15c0-.55.45-1 1-1z',
};
test('an icon shown at many uses writes its path once', async () => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const dir = mkdtempSync(resolve(root, 'target/icon-once-test-'));
  let page, browser;
  try {
    writeFileSync(resolve(dir, 'app.json'), JSON.stringify({ name: 'Icon Once', app: { id: 'test.icon-once', name: 'Icon Once' }, host: { web: {} } }));
    mkdirSync(resolve(dir, 'assets/icons'), { recursive: true });
    for (const [name, d] of Object.entries(PATHS)) writeFileSync(resolve(dir, `assets/icons/${name}.svg`), `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="${d}"/></svg>`);
    writeFileSync(resolve(dir, 'app.forma'), `forma once\n\nicons\n${Object.keys(PATHS).map(n => `  icon.${n} = icon(svg "icons/${n}.svg")\n`).join('')}`);
    const uses = ['history', 'settings', 'plus', 'settings', 'history', 'plus', 'settings'];
    writeFileSync(resolve(dir, 'app.contract'), `component App
  state on = true
  view
    column
${uses.map((n, i) => `      Icon(name="${n}", at="${i}")\n`).join('')}      image "symbol:icon.plus" width=20 height=20 testId="icon-lit"
      image (on ? "symbol:icon.history" : "symbol:icon.settings") width=20 height=20 testId="icon-choice"

component Icon
  props
    name: string
    at: string
  view
    row
      image ("symbol:icon." + name) width=20 height=20 testId=\`icon-\${at}\`
`);
    page = await build(dir);
    const js = await Bun.file(resolve(dir, 'dist/.gen/app.js')).text();
    expect(Object.fromEntries(Object.entries(PATHS).map(([n, d]) => [n, js.split(d).length - 1]))).toEqual({ history: 1, settings: 1, plus: 1 });
    browser = await suiteBrowser();
    const tab = await browser.newPage();
    await tab.goto(page.url.href);
    await tab.waitForFunction(`document.querySelectorAll('img[data-testid^="icon-"]').length === ${uses.length + 2}`);
    await tab.waitForFunction(() => [...document.querySelectorAll('img[data-testid^="icon-"]')].every(e => e.style.getPropertyValue('--exact-symbol-mask')));
    const drawn = await tab.evaluate(() => Object.fromEntries([...document.querySelectorAll('img[data-testid^="icon-"]')].map(e => [
      e.dataset.testid, [e.getAttribute('data-symbol-source').split('|').at(-1), e.getAttribute('data-symbol-path')]])));
    const want = n => [`icons/${n}.svg`, PATHS[n]];
    expect(drawn).toEqual({ ...Object.fromEntries(uses.map((n, i) => [`icon-${i}`, want(n)])), 'icon-lit': want('plus'), 'icon-choice': want('history') });
  } finally {
    await browser?.close();
    page?.stop(true);
    rmSync(dir, { recursive: true, force: true });
  }
}, 180_000);
