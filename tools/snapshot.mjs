// Developer helper: what a heap snapshot consists of (shots/heap.pieces, written by the command "HeapProfiler.takeHeapSnapshot {}"). usage: snapshot.mjs [how many lines]
import { readFileSync } from 'node:fs';
const s = JSON.parse(readFileSync('shots/heap.pieces', 'utf8').split('\n').filter(Boolean).map(l => JSON.parse(l).chunk).join(''));
const m = s.snapshot.meta, F = m.node_fields.length, [T, N, , S, E] = m.node_fields.map((_, i) => i), types = m.node_types[0], n = s.nodes, EF = m.edge_fields.length, et = m.edge_types[0];
const mb = b => (b / 1048576).toFixed(2), by = (key, keep = () => true) => { const o = new Map(); for (let i = 0; i < n.length; i += F) if (keep(i)) { const k = key(i), v = o.get(k) || [0, 0]; v[0] += n[i + S]; v[1]++; o.set(k, v); } return [...o].sort((a, b) => b[1][0] - a[1][0]); };
const show = (title, l, k) => console.log(title + '\n' + l.slice(0, k).map(([a, [b, c]]) => `  ${mb(b).padStart(7)} MB ${String(c).padStart(8)}  ${String(a).replace(/\s+/g, ' ').slice(0, 110)}`).join('\n'));
const K = +process.argv[2] || 22;
console.log('nodes', n.length / F, ' all', mb(by(() => 1)[0][1][0]), 'MB');
show('by kind', by(i => types[n[i + T]]), 20);
show('objects by class', by(i => s.strings[n[i + N]], i => ['object', 'native', 'closure', 'array'].includes(types[n[i + T]])), K);
show('longest strings', [...Array(n.length / F).keys()].map(i => i * F).filter(i => types[n[i + T]] === 'string').sort((a, b) => n[b + S] - n[a + S]).slice(0, K).map(i => [s.strings[n[i + N]].slice(0, 100), [n[i + S], 1]]), K);
// what each thing keeps alive: dominators would be exact; here the size of everything first reached through a property of the window, breadth first
const first = new Int32Array(n.length / F + 1); for (let i = 0, e = 0; i < n.length / F; i++) { first[i] = e; e += n[i * F + E]; first[i + 1] = e; }
const owner = new Int32Array(n.length / F).fill(-1), root = 0; let q = [root]; owner[root] = 0; const names = ['(root)'], sizes = [[0, 0]];
const kids = (i, f) => { for (let e = first[i]; e < first[i + 1]; e++) { const k = e * EF, t = et[s.edges[k]]; if (t !== 'weak') f(s.edges[k + 2] / F, t, s.edges[k + 1]); } };
const win = [...Array(n.length / F).keys()].filter(i => /^Window/.test(s.strings[n[i * F + N]]) && n[i * F + E] > 400);
for (const w of win) kids(w, (c, t, name) => { if (owner[c] < 0) { owner[c] = names.length; names.push('window.' + (t === 'element' ? name : s.strings[name])); sizes.push([0, 0]); q.push(c); } });
for (let h = 0; h < q.length; h++) { const i = q[h], o = owner[i]; sizes[o][0] += n[i * F + S]; sizes[o][1]++; kids(i, c => { if (owner[c] < 0) { owner[c] = o; q.push(c); } }); }
show('reached first through', names.map((x, i) => [x, sizes[i]]).sort((a, b) => b[1][0] - a[1][0]), K);
