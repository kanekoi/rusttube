// Developer helper: runs bridge.js' own thinning over the answers in shots/thin/*.full.json and writes *.thin.json next to them. Then
// `cargo test thin_answers -- --ignored` checks that the app makes the same of both. The answers are the owner's own: delete them afterwards.
import { readFileSync, writeFileSync, readdirSync } from 'node:fs';
const s = readFileSync('src/bridge.js', 'utf8').replaceAll('\r\n', '\n'), cut = (a, b) => { const i = s.indexOf(a), j = s.indexOf(b, i); if (i < 0 || j < 0) throw Error(a); return s.slice(i, j); };
const thin = new Function(cut('  const part = (v, keys)', '  // Nine tenths') + cut('  const JUNK', '  // The equalizer') + 'return thin;')();
const objects = v => v && typeof v === 'object' ? (Array.isArray(v) ? 0 : 1) + Object.values(v).reduce((n, x) => n + objects(x), 0) : 0;
for (const f of readdirSync('shots/thin').filter(f => f.endsWith('.full.json'))) {
  const text = readFileSync('shots/thin/' + f, 'utf8'), before = JSON.parse(text), had = objects(before), t = performance.now();
  const v = thin(before), ms = performance.now() - t, out = JSON.stringify(v);
  writeFileSync('shots/thin/' + f.replace('.full.', '.thin.'), out);
  console.log(`${f.slice(0, -10).padEnd(9)} ${(text.length / 1024).toFixed(0).padStart(5)} KB -> ${(out.length / 1024).toFixed(0).padStart(4)} KB   objects ${had} -> ${objects(JSON.parse(out))}   ${ms.toFixed(1)} ms`);
}
