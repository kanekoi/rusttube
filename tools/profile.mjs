// Developer helper: sums up shots/tool.json (a CPU profile of the page) by script and by function.
import { readFileSync } from 'node:fs';
const p = JSON.parse(readFileSync('shots/tool.json', 'utf8')).profile, node = new Map(p.nodes.map(n => [n.id, n])), up = new Map();
for (const n of p.nodes) for (const c of n.children || []) up.set(c, n.id);
const self = new Map(); p.samples.forEach((s, i) => self.set(s, (self.get(s) || 0) + (p.timeDeltas[i] || 0) / 1000));
const name = n => { const f = n.callFrame, u = f.url.split('?')[0].split('/').slice(-2).join('/').slice(-34); return [f.functionName || '(anonymous)', u ? `${u}:${f.lineNumber + 1}:${f.columnNumber}` : '']; };
const by = (label, key, n = 16) => { const m = new Map(); for (const [id, ms] of self) { const k = key(node.get(id)); if (k) m.set(k, (m.get(k) || 0) + ms); } console.log(`\n${label}`); [...m].sort((a, b) => b[1] - a[1]).slice(0, n).forEach(([k, v]) => console.log(v.toFixed(0).padStart(6), 'ms ', k)); };
const total = [...self].reduce((a, [, v]) => a + v, 0); console.log('window', Math.round((p.endTime - p.startTime) / 1000), 'ms, sampled', Math.round(total));
by('by script', n => name(n)[1].split(':')[0] || name(n)[0]);
by('by function (own time)', n => name(n).join(' '), 22);
// which of the top-level tasks the time belongs to
const root = id => { let c = id, last = id; while (up.has(c)) { last = c; c = up.get(c); } return node.get(last); };
const tops = new Map(); for (const [id, ms] of self) { const n = root(id), k = name(n).join(' '); if (!/^\((idle|program|garbage)/.test(k)) tops.set(k, (tops.get(k) || 0) + ms); }
console.log('\nby entry point'); [...tops].sort((a, b) => b[1] - a[1]).slice(0, 14).forEach(([k, v]) => console.log(v.toFixed(0).padStart(6), 'ms ', k));
// when: one line per 100 ms, main thread only
const bins = []; let at = 0; p.samples.forEach((s, i) => { at += (p.timeDeltas[i] || 0) / 1000; const n = node.get(s).callFrame.functionName, b = bins[Math.floor(at / 100)] ||= { program: 0, script: 0, gc: 0 }; const d = (p.timeDeltas[i] || 0) / 1000; if (n === '(program)') b.program += d; else if (n === '(garbage collector)') b.gc += d; else if (n !== '(idle)') b.script += d; });
console.log('\nper 100 ms: native / script / garbage'); console.log(Array.from(bins, (b, i) => b && (b.program + b.script + b.gc > 5) ? `${(i / 10).toFixed(1)}s ${b.program.toFixed(0)}/${b.script.toFixed(0)}/${b.gc.toFixed(0)}` : '').filter(Boolean).join('   '));
