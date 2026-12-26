import http from 'node:http'; import { spawn, spawnSync } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os';
const [exe, dir] = process.argv.slice(2), sleep = ms => new Promise(r => setTimeout(r, ms)); let bad = 0;
const env = { ...process.env, CONJURE_PIPE: 'conjure-test', USERPROFILE: fs.mkdtempSync(os.tmpdir() + '/conjure-') };
const ok = (name, pass, got) => { if (!pass) bad++; console.log(pass ? 'ok  ' : 'FAIL', name, pass ? '' : '\n' + String(typeof got === 'string' ? got : JSON.stringify(got)).slice(0, 900)); };
const PAGE = `<!doctype html><title>Order form</title><link rel=stylesheet href=/s.css><h1>Order <em>form</em></h1><p style="display:none">SECRET-HIDDEN</p>
<label for=n>Your name</label><input id=n value=old><label>Size <select id=s><option>Small<option>Large size</select></label>
<label><input type=checkbox id=c> Gift wrap</label><textarea id=t placeholder="Notes"></textarea><div contenteditable=true id=ce aria-label=Rich>hello</div>
<input type=password placeholder=Password value=hunter2><button id=go onclick="out.textContent='Saved '+n.value+'/'+s.value+'/'+c.checked+'/'+t.value+'/'+ce.innerText;console.warn('saved it')">Save</button>
<p id=out></p><div style="position:relative"><button style="width:90px;height:30px">Under</button><div class=modal style="position:absolute;inset:0">Cookie wall</div></div>
<x-card></x-card><a href=/two target=_blank>Next page</a><form action=/find><input name=q placeholder=Search></form><button disabled>Nope</button><button onclick="fetch('/late').then(r=>r.text()).then(x=>this.textContent=x)">Ask</button>
<div style="height:3000px"></div><button onclick="this.textContent='Clicked far'">Far down</button>
<button style="position:fixed;top:14px;left:50%;transform:translateX(-50%);width:120px;height:34px" onclick="this.textContent='Top hit'">Top middle</button>
<script>console.log('early message',{a:1});customElements.define('x-card',class extends HTMLElement{connectedCallback(){this.attachShadow({mode:'open'}).innerHTML='<button onclick="this.textContent=\\'Shadow hit\\'">In shadow</button>'}});
fetch('/api/items',{method:'POST',headers:{Authorization:'Bearer abc123','content-type':'application/json'},body:'{"want":2}'});setTimeout(()=>{undefinedThing()},50);
n.addEventListener('input',()=>console.log('input event trusted='+event.isTrusted))</script><script src=/app.js></script>`;
const site = (q, r) => { const p = q.url.split('?')[0]; const send = (t, b) => { r.setHeader('content-type', t); r.setHeader('set-cookie', 'sid=topsecret'); r.end(b); };
  if (p === '/api/items') return send('application/json', '{"items":["alpha","beta"]}'); if (p === '/s.css') return send('text/css', 'body{color:#123456}#go{background:rgb(1,2,3)}');
  if (p === '/app.js') return send('text/javascript', 'function loadPrices(){/* find me */}'); if (p === '/two') return send('text/html', '<title>Two</title><h2>Second page</h2>');
  if (p === '/find') return send('text/html', '<title>Results</title>Results for ' + decodeURIComponent(q.url.split('q=')[1] ?? '')); if (p === '/slow') return setTimeout(() => send('text/html', '<title>Slow</title>Finally here'), 1500);
  if (p === '/late') return setTimeout(() => send('text/plain', 'Answer came'), 80);
  if (p === '/login') return send('text/html', '<title>Login</title><form><input name=user aria-label=User><input type=text name=user_password aria-label=Shown value=hunter2><input autocomplete="billing cc-number" aria-label=Number value=4111></form><script>fetch("/api/session?code=c0de",{method:"POST",body:JSON.stringify({user:"paul",password:"hunter2"})})</script>');
  if (p === '/api/session') return send('application/json', '{"access_token":"t0ken","name":"paul"}');
  if (p === '/hang') return send('text/html', '<title>Hang</title><script>setTimeout(()=>{for(;;);},300)</script>x'); send('text/html', PAGE); };
const s1 = http.createServer(site).listen(0, '127.0.0.1'), s2 = http.createServer(site).listen(0, '127.0.0.2'); await sleep(60);
const U = `http://127.0.0.1:${s1.address().port}`, V = `http://127.0.0.2:${s2.address().port}`;
function session() { const p = spawn(exe, ['mcp'], { env }); let buf = '', k = 0; const w = {}; p.stdout.on('data', d => { buf += d; let i; while ((i = buf.indexOf('\n')) >= 0) { const m = JSON.parse(buf.slice(0, i)); buf = buf.slice(i + 1); w[m.id]?.(m); } });
  return { p, call: (name, args = {}) => new Promise((r, j) => { w[++k] = m => r({ err: m.result.isError, text: m.result.content[0].text ?? '', img: m.result.content[0].data }); p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: k, method: 'tools/call', params: { name, arguments: args } }) + '\n'); setTimeout(() => j(new Error('timeout ' + name + JSON.stringify(args))), 30000); }) }; }
const a = session(), at = { monitor: 3, size: '800x700', at: 'top-left', mute: true }; let r;
const ref = (t, label) => +(t.match(new RegExp(`\\[(\\d+)\\] [^\\n\\[]*?"${label}`)) ?? [])[1];
await sleep(2500);
r = await a.call('show', { target: U, ...at }); ok('show', !r.err, r);
let t0 = Date.now(); r = await a.call('read'); let t = r.text; ok(`read (${Date.now() - t0} ms)`, /Order form\nhttp/.test(t) && t.includes('# Order form') && t.includes('textbox "Your name" = "old"') && t.includes('dropdown "Size'), t);
ok('hidden text and password stay out', !t.includes('SECRET-HIDDEN') && !t.includes('hunter2') && t.includes('= (hidden)'), t);
ok('reads inside web components', !!ref(t, 'In shadow'), t);
r = await a.call('type', { ref: ref(t, 'Your name'), text: 'Zoë "Q" 😀' }); ok('type replaces', r.text.includes('= "Zoë "Q" 😀"'), r);
r = await a.call('type', { ref: ref(t, 'Your name'), text: '!', append: true }); ok('type appends', r.text.includes('😀!"'), r);
r = await a.call('type', { ref: ref(t, 'Size'), text: 'large' }); ok('dropdown', r.text.includes('= "Large size" of 2'), r);
r = await a.call('type', { ref: ref(t, 'Size'), text: 'huge' }); ok('wrong option lists the choices', r.err && r.text.includes('Small, Large size'), r);
r = await a.call('click', { ref: ref(t, 'Gift wrap') }); ok('checkbox', /"Gift wrap" checked/.test(r.text), r);
await a.call('type', { ref: ref(t, 'Notes'), text: 'line' }); r = await a.call('type', { ref: ref(t, 'Rich'), text: 'rich!' });
r = await a.call('click', { ref: ref(t, 'Save') }); ok('click runs the page', r.text.includes('Saved Zoë "Q" 😀!/Large size/true/line/rich!'), r);
r = await a.call('click', { ref: ref(t, 'In shadow') }); ok('click in a web component', r.text.includes('Shadow hit'), r);
r = await a.call('click', { ref: ref(t, 'Ask') }); ok('waits for what a click fetches', r.text.includes('Answer came'), r);
r = await a.call('click', { ref: ref(t, 'Far down') }); ok('scrolls to what it clicks', r.text.includes('Clicked far'), r);
r = await a.call('click', { ref: ref(t, 'Top middle') }); ok('hover bar never catches a click', r.text.includes('Top hit'), r);
r = await a.call('click', { ref: ref(t, 'Under') }); ok('covered button is refused', r.err && r.text.includes('covered by <div> "Cookie wall"'), r);
r = await a.call('click', { ref: ref(t, 'Nope') }); ok('disabled button is refused', r.err && r.text.includes('disabled'), r);
r = await a.call('inspect', { what: 'console' }); ok('console, with messages from before', r.text.includes('early message') && r.text.includes('undefinedThing is not defined') && r.text.includes('warning: saved it') && r.text.includes('trusted=true'), r);
r = await a.call('inspect', { what: 'network', find: '/api/' }); ok('network', /POST 200 Fetch http.*\/api\/items/.test(r.text), r); const id = r.text.match(/id=(\S+)/)?.[1];
r = await a.call('inspect', { what: 'request', id }); ok('request body and response', r.text.includes('{"want":2}') && r.text.includes('{"items":["alpha","beta"]}'), r); ok('sign-in headers hidden', !/abc123|topsecret/.test(r.text) && r.text.includes('(hidden)'), r);
r = await a.call('inspect', { what: 'source' }); ok('source as sent, and files', r.text.includes('value=old') && r.text.includes('Script http') && r.text.includes('/app.js'), r);
r = await a.call('inspect', { what: 'source', url: 'app.js', find: 'loadprices' }); ok('one file, searched', r.text.includes('function loadPrices'), r);
r = await a.call('inspect', { what: 'element', ref: ref(t, 'Save') }); ok('element styles', r.text.includes('background-color: rgb(1, 2, 3)') && r.text.includes('button#go'), r);
r = await a.call('run_js', { code: 'const z = await Promise.resolve([1,2]); z.map(x=>x*2)' }); ok('run_js', r.text.replace(/\s/g, '').includes('[2,4]'), r);
r = await a.call('run_js', { code: 'nope.x' }); ok('run_js error', r.err && r.text.includes('nope is not defined'), r);
r = await a.call('read', { as: 'picture' }); ok('picture', r.img?.length > 5000, r); if (r.img) fs.writeFileSync(env.USERPROFILE + '/look.jpg', Buffer.from(r.img, 'base64'));
r = await a.call('type', { ref: ref(t, 'Search'), text: 'cats', enter: true }); ok('enter submits, returns the new page', r.text.includes('Results for cats'), r);
r = await a.call('click', { ref: 3 }); ok('old numbers are refused', r.err, r);
r = await a.call('show', { target: U }); r = await a.call('read'); r = await a.call('click', { ref: ref(r.text, 'Next page') }); ok('new-tab link opens here', r.text.includes('## Second page'), r);
await a.call('show', { target: U + '/slow' }); r = await a.call('read'); ok('read waits for a slow page', r.text.includes('Finally here'), r);
await a.call('show', { target: V }); r = await a.call('read'); r = await a.call('type', { ref: ref(r.text, 'Password'), text: 'x' }); ok('password refused on a real site', r.err && r.text.includes('themselves'), r);
await a.call('show', { target: V + '/login' }); r = await a.call('read'); ok('shown passwords and cards stay hidden', !/hunter2|4111/.test(r.text) && r.text.includes('(hidden)'), r);
r = await a.call('type', { ref: ref(r.text, 'Number'), text: '1' }); ok('card with a prefix is refused, marked as from the page', r.err && r.text.includes('themselves') && r.text.startsWith('[From the web page'), r);
r = await a.call('inspect', { what: 'network', find: 'session' }); ok('code in an address hidden', !r.text.includes('c0de'), r); r = await a.call('inspect', { what: 'request', id: r.text.match(/id=(\S+)/)?.[1] }); ok('login request hides secrets', !/hunter2|t0ken|c0de/.test(r.text) && r.text.includes('paul'), r);
r = await a.call('show', { target: '//127.0.0.1/share/x.png' }); ok('network share refused', r.err && r.text.includes('another computer'), r);
// A new window, because the bar only gets in the way before the mouse has ever been over the page.
await a.call('show', { target: U, ...at, window: 'fresh' }); r = await a.call('read', { window: 'fresh' }); r = await a.call('click', { window: 'fresh', ref: ref(r.text, 'Top middle') }); ok('hover bar never catches the first click', r.text.includes('Top hit'), r); await a.call('close', { window: 'fresh' });
await a.call('show', { target: U + '/hang', window: 'stuck', monitor: 4, size: '300x300', at: 'top-left' }); await sleep(1200); const ts = Date.now(); let took; const stuck = a.call('read', { window: 'stuck' }).then(x => (took = Date.now() - ts, x));
const b = session(); t0 = Date.now(); await b.call('show', { target: U + '/two', ...at }); r = await b.call('read'); ok(`a frozen page does not block others (${Date.now() - t0} ms)`, r.text.includes('Second page'), r);
r = await stuck; ok(`frozen page gives up (${took} ms)`, r.err && r.text.includes('may be frozen') && took < 10000, r); r = await a.call('close', { window: 'stuck' }); ok('frozen page can be closed', !r.err, r);
await a.call('close'); await b.call('close'); a.p.stdin.end(); b.p.stdin.end(); await sleep(1500);
ok('background app exits after the last session', spawnSync(exe, ['quit'], { env, encoding: 'utf8' }).stdout.includes('not running'));
console.log(bad ? bad + ' FAILED' : 'all passed'); process.exit(0);
