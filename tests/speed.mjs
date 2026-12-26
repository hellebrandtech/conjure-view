// Conjure View and Playwright MCP through the same steps, over the same protocol an AI uses.
// node tests/speed.mjs plugin\server\conjure.exe        (Windows open on screen. Playwright drives the Chrome you have.)
import http from 'node:http'; import { spawn, execSync } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os';
const PLAYWRIGHT = '@playwright/mcp@' + (process.argv[3] ?? 'latest'), sleep = ms => new Promise(r => setTimeout(r, ms)), home = fs.mkdtempSync(os.tmpdir() + '/conjure-speed-');
const env = { ...process.env, CONJURE_PIPE: 'conjure-speed', USERPROFILE: home }, seen = {}; let n = 0, orders = 0;
const FORM = `<!doctype html><title>Order beans</title><h1>Order beans</h1><label>Name <input></label><label>Blend <select><option>Choose<option>Oat Hill</select></label><label>Bags <input></label><label>Note <input id=note></label><label><input type=checkbox> Gift</label><button onclick="fetch('/ordered?'+encodeURIComponent(note.value));this.textContent='Ordered'">Order</button>`;
const srv = http.createServer((q, r) => { const u = new URL(q.url, 'http://x'), id = u.searchParams.get('n'); if (u.pathname === '/ordered') { if (u.search === '?make%20it%20strong') orders++; return r.end(); } if (u.pathname === '/done') { seen[id]?.(performance.now()); return r.end(); }
  r.setHeader('content-type', 'text/html'); r.end(u.pathname === '/form' ? FORM : `<h1>Page ${id}</h1><script>requestAnimationFrame(()=>requestAnimationFrame(()=>fetch('/done?n=${id}')))</script>`); }).listen(0, '127.0.0.1');
await sleep(50); const U = `http://127.0.0.1:${srv.address().port}/`;
function connect(cmd, args, env) { const p = spawn(cmd, args, { env, stdio: ['pipe', 'pipe', 'ignore'], shell: cmd === 'npx' }), w = {}; let buf = '', k = 0;
  p.stdout.on('data', d => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const m = JSON.parse(buf.slice(0, i)); buf = buf.slice(i + 1); w[m.id]?.(m.result); } });
  const ask = (method, params) => new Promise((r, j) => { w[++k] = r; p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: k, method, params }) + '\n'); setTimeout(() => j(new Error('no answer: ' + JSON.stringify(params))), 40000).unref(); });
  return { p, ask, call: async (name, args = {}) => { const m = await ask('tools/call', { name, arguments: args }), t = m.content.map(c => c.text ?? '').join('\n'); if (m.isError) throw new Error(name + ': ' + t); return t; }, start: async () => { const i = await ask('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'speed', version: '1' } }); p.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n'); return i.serverInfo; } }; }
const shown = async go => { const id = ++n, t = performance.now(), p = new Promise(r => seen[id] = r); await Promise.all([p, go(U + '?n=' + id)]); return (await p) - t; };
const mid = a => a.sort((x, y) => x - y)[a.length >> 1], ref = (t, re) => t.match(re)[1];
const at = { size: '900x700', at: 'center' };
const serving = () => procs().filter(p => /conjure\.exe/.test(p.Name) && / serve/.test(p.CommandLine)).map(p => p.ProcessId);
const TOOLS = {
  'Conjure View': { on: () => connect(process.argv[2], ['mcp'], env), open: (c, target) => c.call('show', { target, ...at }), read: c => c.call('read', { max: 1e6 }),
    form: async c => { const t = await c.call('read'), r = l => +ref(t, new RegExp(`\\[(\\d+)\\] [^\\n\\[]*?"${l}[ "]`)); for (const [l, text] of [['Name', 'Sam'], ['Blend', 'Oat Hill'], ['Bags', '3'], ['Note', 'make it strong']]) await c.call('type', { ref: r(l), text }); await c.call('click', { ref: r('Gift') }); await c.call('click', { ref: r('Order') }); } },
  Playwright: { on: () => connect('npx', ['-y', PLAYWRIGHT, '--isolated', '--browser=chrome', `--output-dir="${home}/pw"`], process.env), open: (c, url) => c.call('browser_navigate', { url }), read: c => c.call('browser_snapshot'),
    form: async c => { const t = await c.call('browser_snapshot'), r = l => ref(t, new RegExp(`"${l}" \\[ref=(\\w+)\\]`)); const target = l => ({ element: l, target: r(l) });
      await c.call('browser_fill_form', { fields: [['Name', 'textbox', 'Sam'], ['Blend', 'combobox', 'Oat Hill'], ['Bags', 'textbox', '3'], ['Note', 'textbox', 'make it strong'], ['Gift', 'checkbox', 'true']].map(([name, type, value]) => ({ ...target(name), name, type, value })) }); await c.call('browser_click', target('Order')); } } };
const procs = () => JSON.parse(execSync('powershell -NoProfile -Command "Get-CimInstance Win32_Process | Select-Object Name,ProcessId,ParentProcessId,PrivatePageCount,CommandLine | ConvertTo-Json -Compress"', { maxBuffer: 1e9, encoding: 'utf8' }).replace(/[\x00-\x1f]/g, ' '));
const tree = (all, roots) => { const s = new Set(roots); for (let i = 0; i < 8; i++) for (const p of all) if (s.has(p.ParentProcessId)) s.add(p.ProcessId); return Math.round(all.filter(p => s.has(p.ProcessId)).reduce((a, p) => a + p.PrivatePageCount, 0) / 1048576); };
let inside; // the size of the page in the first tool's window, so that the second gets the same
const SITES = { 'This project': 'https://github.com/hellebrandtech/conjure-view', 'Hacker News': 'https://news.ycombinator.com/', Wikipedia: 'https://en.wikipedia.org/wiki/Rust_(programming_language)', 'GitHub repo': 'https://github.com/rust-lang/rust' }, rows = {};
const others = new Set(serving()); // yours, already open
for (const [name, tool] of Object.entries(TOOLS)) {
  let c, info; const first = []; for (let i = 0; i < 3; i++) { if (c) { c.p.stdin.end(); await sleep(1500); } c = tool.on(); info = await c.start(); await sleep(2500); first.push(await shown(u => tool.open(c, u))); }
  const out = rows[name] = { version: info.version }, list = await c.ask('tools/list', {}); out['tool descriptions, characters'] = JSON.stringify(list.tools).length; out['first page on screen, ms'] = Math.round(mid(first));
  const a = []; for (let i = 0; i < 15; i++) a.push(await shown(u => tool.open(c, u))); out['next page on screen, ms'] = Math.round(mid(a));
  const f = []; for (let i = 0; i < 5; i++) { await tool.open(c, U + 'form?' + i); const t = performance.now(); await tool.form(c); f.push(performance.now() - t); } await sleep(300); if (orders !== 5) throw new Error(`${name} sent ${orders} of 5 orders`); orders = 0; out['fill in and send a form, ms'] = Math.round(mid(f));
  await tool.open(c, U + '?n=0'); await sleep(1500); const all = procs(), mine = all.filter(p => p.ProcessId === c.p.pid || (name === 'Conjure View' && / serve/.test(p.CommandLine) && /conjure\.exe/.test(p.Name) && !others.has(p.ProcessId))).map(p => p.ProcessId); out['memory, one page open, MB'] = tree(all, mine);
  if (inside) await c.call('browser_resize', inside); else inside = JSON.parse((await c.call('run_js', { code: 'JSON.stringify({width:innerWidth,height:innerHeight})' })).match(/\{.*\}/)[0].replaceAll('\\', ''));
  for (const [site, url] of Object.entries(SITES)) { await tool.open(c, url); await sleep(1500); let t = await tool.read(c); const file = t.match(/\]\(([^)]+\.(?:yml|yaml|md))\)/); if (file) { out.note = 'snapshot comes as a file; its size is counted'; t = fs.readFileSync(fs.existsSync(file[1]) ? file[1] : home + '/pw/' + file[1].split(/[\\/]/).pop(), 'utf8'); } out[`${site} as the AI reads it, characters`] = t.length; if (process.env.SAVE && name === 'Conjure View') fs.writeFileSync(`${process.env.SAVE}/Page-${site.split(' ')[0]}.txt`, await c.call('run_js', { code: 'document.body.innerText' })); if (process.env.SAVE) fs.writeFileSync(`${process.env.SAVE}/${name.split(' ')[0]}-${site.split(' ')[0]}.txt`, t); }
  try { await c.call(name === 'Playwright' ? 'browser_close' : 'close'); } catch {} c.p.stdin.end(); await sleep(500);
}
console.table(Object.fromEntries(Object.keys(rows.Playwright).concat(Object.keys(rows['Conjure View'])).map(k => [k, { 'Conjure View': rows['Conjure View'][k], Playwright: rows.Playwright[k] }])));
try { execSync(`"${process.argv[2]}" quit`, { env, stdio: 'ignore' }); } catch {} // it may have left already
process.exit();
