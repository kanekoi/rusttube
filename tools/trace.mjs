// Developer helper: the long steps and every garbage collection in a trace of the lab page (shots/lab/trace.part).
import { readFileSync } from 'node:fs';
const ev = readFileSync('shots/lab/trace.part', 'utf8').split('\n').filter(Boolean).flatMap(l => JSON.parse(l).value);
const t0 = Math.min(...ev.filter(e => e.ts > 0).map(e => e.ts)), at = e => ((e.ts - t0) / 1e6).toFixed(2), sum = new Map();
for (const e of ev) if (e.dur && !/RunTask|ThreadController|ThreadPool|MessagePump|SimpleWatcher/.test(e.name)) { const s = sum.get(e.name) || [0, 0]; s[0] += e.dur / 1000; s[1]++; sum.set(e.name, s); }
console.log('events', ev.length, '\nmost time (ms, times):'); for (const [k, v] of [...sum].sort((a, b) => b[1][0] - a[1][0]).slice(0, 26)) console.log(`  ${v[0].toFixed(0).padStart(6)} ${String(v[1]).padStart(6)}  ${k}`);
console.log('collections:'); for (const e of ev) if (/^(MajorGC|V8\.GCFinalizeMC|V8\.GCIncrementalMarkingStart|V8\.GC_MARK_COMPACTOR|V8\.GCCompactor|BlinkGC\.AtomicPhase|V8\.GC_HEAP_EXTERNAL)/.test(e.name) && (e.dur > 800 || /Start/.test(e.name))) console.log(`  ${at(e)} s  ${e.name}  ${((e.dur || 0) / 1000).toFixed(1)} ms  ${JSON.stringify(e.args).slice(0, 230)}`);
