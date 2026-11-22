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
