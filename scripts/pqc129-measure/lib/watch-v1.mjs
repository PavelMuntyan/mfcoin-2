// Reads best and finalized height of the live validator over its localhost RPC (two read-only calls every 10 s) and
// writes a STOP file when the validator looks unhealthy. It never writes to the node.
//   node watch-v1.mjs http://127.0.0.1:9980 OUT.jsonl STOPFILE
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';

const [url, out, stopFile] = process.argv.slice(2);
export const LIMITS = { failures: 3, lagBlocks: 20, noFinalitySeconds: 180, minMemoryMb: 1500 };
const rpc = async (method, params = []) => {
  const r = await fetch(url, {
    method: 'POST', headers: { 'content-type': 'application/json' }, signal: AbortSignal.timeout(5000),
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
  });
  const j = await r.json();
  if (j.error || j.result == null) throw new Error(j.error?.message ?? 'empty answer');
  return j.result;
};
const stop = (why) => { writeFileSync(stopFile, `${new Date().toISOString()} ${why}\n`); process.exit(1); };
let failures = 0, lastFinal = -1, lastBest = -1, finalAt = Date.now(), bestAt = Date.now();
for (;;) {
  try {
    const best = Number((await rpc('chain_getHeader')).number);
    const final = Number((await rpc('chain_getHeader', [await rpc('chain_getFinalizedHead')])).number);
    failures = 0;
    if (final > lastFinal) { lastFinal = final; finalAt = Date.now(); }
    if (best > lastBest) { lastBest = best; bestAt = Date.now(); }
    const mem = Math.floor(Number(readFileSync('/proc/meminfo', 'utf8').match(/MemAvailable:\s+(\d+)/)[1]) / 1024);
    const load = Number(readFileSync('/proc/loadavg', 'utf8').split(' ')[0]);
    appendFileSync(out, `${JSON.stringify({ t: new Date().toISOString(), best, final, mem, load })}\n`);
    if (best - final > LIMITS.lagBlocks) stop(`finality is ${best - final} blocks behind on the live validator`);
    if (Date.now() - finalAt > LIMITS.noFinalitySeconds * 1000) stop(`no new finalized block for ${LIMITS.noFinalitySeconds} s`);
    if (Date.now() - bestAt > LIMITS.noFinalitySeconds * 1000) stop(`no new block for ${LIMITS.noFinalitySeconds} s`);
    if (mem < LIMITS.minMemoryMb) stop(`only ${mem} MB of memory available`);
  } catch (e) {
    if (++failures >= LIMITS.failures) stop(`the live validator did not answer ${failures} times: ${e.message}`);
  }
  await new Promise((r) => setTimeout(r, 10_000));
}
