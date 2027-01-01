// Developer helper: plays the browser's part. usage: RT_DRY=1 node send.mjs <rusttube.exe> <video id> [seconds] [title]
// With RT_LAB=1 it goes to the silent lab copy. Without either the song goes to the owner's own copy, out loud.
import { spawn } from 'node:child_process';
const [exe, video, at = 0, title = ''] = process.argv.slice(2);
const text = Buffer.from(JSON.stringify({ video, title, by: '', at: Number(at), secs: 0 })), len = Buffer.alloc(4);
len.writeUInt32LE(text.length);
const p = spawn(exe, ['chrome-extension://test/', '--parent-window=0', ...(process.env.RT_DRY || process.env.RT_LAB ? ['--far'] : [])], { stdio: ['pipe', 'pipe', 'inherit'] }), t = Date.now();
let out = Buffer.alloc(0);
p.stdout.on('data', d => { out = Buffer.concat([out, d]); });
p.on('exit', c => console.log(`answer after ${Date.now() - t} ms, exit ${c}:`, out.length > 4 ? out.subarray(4, 4 + out.readUInt32LE(0)).toString() : '(nothing)'));
p.stdin.end(Buffer.concat([len, text]));
