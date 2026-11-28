// setToken, setTokens and clearTokens on the JS target (commands.js
// `tokenCommand`): a choice is over the scheme's value, refused whole when an
// entry is not a colour token or a colour, kept across a reload and forgotten
// by clearTokens, in a production build and a development one, and in a
// production page rendered at build time once its runtime has started.
import { test, expect } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { webCompiler } from './module.mjs';
import { suiteBrowser } from '../../scripts/agent-launch.mjs';

const FORMA = 'forma tokens\n\ntheme\n  surface.page = light-dark(#102030, #203040)\n';
const CONTRACT = `shape Choice
  name: string
  value: string

component App
  action red
    setToken("surface.page", "#ff0000")
  action bad
    setTokens([Choice(name="surface.page", value="#00ff00"), Choice(name="missing", value="#00ff00")])
  action pair
    setTokens([Choice(name="surface.page", value="light-dark(#00ff00, #0000ff)")])
  action dark
    setScheme("dark")
  action clear
    clearTokens()
  view
    column testId="page" background-color="surface.page"
      button "Red" press=red testId="red"
      button "Bad" press=bad testId="bad"
      button "Pair" press=pair testId="pair"
      button "Dark" press=dark testId="dark"
      button "Clear" press=clear testId="clear"
`;

test.each([[false, 'none'], [true, 'none'], [true, 'build']])('token commands override, refuse, persist and clear (production: %s, render: %s)', async (production, render) => {
  if (webCompiler().cmd === 'cargo') throw new Error('build the compiler first: cargo build -p exact-web-js');
  const root = resolve(import.meta.dir, '../..'), dir = mkdtempSync(resolve(root, 'target/token-commands-'));
  const dist = resolve(dir, 'dist');
  let browser, server;
  try {
    writeFileSync(resolve(dir, 'app.json'), JSON.stringify({ name: 'Tokens', app: { id: 'test.token-commands', name: 'Tokens' } }));
    writeFileSync(resolve(dir, 'app.forma'), FORMA);
    writeFileSync(resolve(dir, 'app.contract'), CONTRACT);
    const built = spawnSync(process.execPath, ['host/web-js/build.mjs', 'tokens', '--out', dist, '--render', render,
      ...(production ? ['--production'] : [])], { cwd: root, env: { ...process.env, EXACT_APP_DIR: dir }, encoding: 'utf8' });
    expect(built.status, built.stdout + built.stderr).toBe(0);
    server = Bun.serve({ hostname: '127.0.0.1', port: 0, fetch(request) {
      const path = new URL(request.url).pathname;
      return new Response(Bun.file(resolve(dist, path === '/' ? 'index.html' : path.slice(1))));
    } });
    browser = await suiteBrowser();
    const page = await browser.newPage({ colorScheme: 'light' }), errors = [];
    page.on('pageerror', error => errors.push(error.message));
    const colour = () => page.getByTestId('page').evaluate(el => getComputedStyle(el).backgroundColor);
    const press = id => page.getByTestId(id).dispatchEvent('click');
    await page.goto(server.url.href);
    expect(await colour()).toBe('rgb(16, 32, 48)');
    await press('red');
    expect(await colour()).toBe('rgb(255, 0, 0)');
    // One entry naming no colour token refuses the whole list.
    await press('bad');
    expect(await colour()).toBe('rgb(255, 0, 0)');
    // A choice with both schemes follows the scheme, over the design's own.
    await press('pair');
    expect(await colour()).toBe('rgb(0, 255, 0)');
    await press('dark');
    expect(await colour()).toBe('rgb(0, 0, 255)');
    await page.reload();
    expect(await colour()).toBe('rgb(0, 0, 255)');
    await press('clear');
    expect(await colour()).toBe('rgb(32, 48, 64)');
    expect(await page.evaluate(() => Object.keys(localStorage).filter(k => k.endsWith('#tokens')))).toEqual([]);
    await page.reload();
    expect(await colour()).toBe('rgb(32, 48, 64)');
    expect(errors).toEqual([]);
  } finally {
    await browser?.close(); server?.stop(true); rmSync(dir, { recursive: true, force: true });
  }
}, 60000);
