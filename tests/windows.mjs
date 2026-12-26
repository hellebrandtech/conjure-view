import { spawn, execFileSync, spawnSync } from 'node:child_process';
const [exe, dir] = process.argv.slice(2); process.env.CONJURE_PIPE = 'conjure-test-windows'; let bad = 0;
const ok = (name, pass, got) => { if (!pass) bad++; console.log(pass ? 'ok  ' : 'FAIL', name, pass ? '' : JSON.stringify(got)); };
function session() {
  const p = spawn(exe, ['mcp']); let buf = '', n = 0; const wait = {};
  p.stdout.on('data', d => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const m = JSON.parse(buf.slice(0, i)); buf = buf.slice(i + 1); wait[m.id]?.(m); } });
  const rpc = (method, params) => new Promise((r, j) => { wait[++n] = r; p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: n, method, params }) + '\n'); setTimeout(() => j(new Error('timeout ' + method)), 15000); });
  const call = async (name, args = {}) => { const { result: r } = await rpc('tools/call', { name, arguments: args }); return { err: r.isError, text: r.content[0].text }; };
  return { p, rpc, call };
}
const cli = (...a) => spawnSync(exe, a, { encoding: 'utf8' }).stdout;
const a = session(), b = session();
const init = await a.rpc('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 't', version: '1' } });
ok('initialize', init.result.protocolVersion === '2025-06-18' && init.result.instructions, init);
a.p.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n');
ok('unknown version falls back', (await b.rpc('initialize', { protocolVersion: '2099-01-01' })).result.protocolVersion === '2025-11-25');
ok('9 tools', (await a.rpc('tools/list')).result.tools.length === 9);
ok('unknown method', (await a.rpc('nope')).error?.code === -32601);
const t0 = Date.now(); let r = await a.call('show', { target: dir + '/pic.png', monitor: 3, size: '400x300', at: 'top-left', mute: true });
ok('show (cold) ' + (Date.now() - t0) + ' ms', !r.err && r.text.startsWith('showing in main at'), r);
r = await b.call('show', { target: dir + '/notes.txt', monitor: 4, size: '400x300', at: 'top-left' }); ok('second session shows its own main', !r.err, r);
r = await a.call('screens'); const others = r.text.match(/"id": "(s\d+-main)"/g) || [];
ok('sees own main and the other one', r.text.includes('"id": "main"') && others.length === 1 && r.text.includes('1440x2560'), r);
r = await a.call('arrange', { size: '500x500', shape: 'circle', mute: false }); ok('arrange', !r.err && r.text.includes('500x500') && r.text.includes('reshaped') && r.text.includes('unmuted'), r);
for (const [n, args] of [['show', {}], ['show', { target: 'C:/nope.png' }], ['show', { target: dir + '/conjure.exe' }], ['arrange', {}], ['close', { window: 'ghost' }], ['show', { target: dir + '/pic.png', window: '../x' }], ['show', { target: dir + '/pic.png', monitor: 99, window: 'z' }], ['zap', {}]]) {
  r = await a.call(n, args); ok('refused: ' + r.text.split('\n')[0].slice(0, 70), r.err, r); }
execFileSync('taskkill', ['/PID', String(a.p.pid), '/T', '/F']); await new Promise(r => setTimeout(r, 700));
ok('windows survive a killed session', (JSON.parse(cli('list'))).length === 2, cli('list'));
r = await b.call('close', { window: `s${a.p.pid}-main` }); ok('another session can close the leftover', !r.err, r);
r = await b.call('close'); ok('close own', !r.err, r);
const exited = new Promise(r => b.p.on('close', () => r(true))); b.p.stdin.end();
ok('server exits when the app disconnects', await Promise.race([exited, new Promise(r => setTimeout(r, 3000, false))]));
ok('no windows left', cli('list').trim() === '[]', cli('list')); cli('quit');
console.log(bad ? bad + ' FAILED' : 'all passed'); process.exit(bad);
