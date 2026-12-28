// SYNTHETIC input for the collector, in the format of the real tools. Every number is made up.
//   node synthetic.mjs CASE DIR
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [name, dir] = process.argv.slice(2);
const HASH = `0x${'ab'.repeat(32)}`, SHA = 'cd'.repeat(32);
const rows = { bind_pqc_key: [560, 4, 2], rotate_pqc_key: [520, 3, 4], unbind_pqc_key: [98, 3, 5], set_binding_closed: [18.8, 1, 1],
  request_unbind: [35, 4, 1], cancel_unbind: [29.4, 1, 2], finish_unbind: [94, 3, 5], set_recovery_allowed: [39.2, 2, 3],
  check_legacy: [6.7, 1, 0], check_hybrid: [478, 1, 0] };
const put = (p, text) => { mkdirSync(join(dir, p, '..'), { recursive: true }); writeFileSync(join(dir, p), text); };
const meta = (section, extra) => put(`${section}/meta.txt`, `section=${section}\nsmoke=${name === 'smoke' ? 1 : 0}\ncpu_model=${name === 'smoke' ? 'AMD EPYC 7763' : 'Intel(R) Xeon(R) CPU E3-1240 v3 @ 3.40GHz'}\nruns=5\nmode=SYNTHETIC\nstarted=2000-01-01T00:00:00Z\n${extra}${name === 'interrupted' && section === 'weights' ? 'exit=130\n' : 'complete=1\nexit=0\n'}finished=2000-01-01T00:10:00Z\n`);

meta('weights', `bench_sha256=${SHA}\n`);
for (let run = 1; run <= 5; run++) {
  if (name === 'missing-run' && run === 4) continue;
  let text = '2000-01-01 00:00:00 [  0 % ] Starting benchmark: SYNTHETIC\n';
  for (const [row, [us, r, w]] of Object.entries(rows)) {
    if (name === 'missing-row' && row === 'cancel_unbind') continue;
    let t = us * (1 + (run - 3) * 0.004);
    if (name === 'low-weight' && row === 'check_hybrid' && run === 2) t = 540.3;
    const reads = name === 'low-storage' && row === 'request_unbind' ? r + 1 : r;
    const block = (title) => `${title}\n========\n-- Extrinsic Time --\n\nModel:\nTime ~=    ${Number(t.toPrecision(4))}\n              µs\n\nReads = ${reads}\nWrites = ${w}\nRecorded proof Size = 41\n\n`;
    text += `Pallet: "pallet_pqc_keys", Extrinsic: "${row}", Lowest values: [], Highest values: [], Steps: 50, Repeat: 20\n${block('Median Slopes Analysis')}${block('Min Squares Analysis')}`;
  }
  text += 'Pallet: "pallet_pqc_keys", Extrinsic: "blake2_baseline", Lowest values: [], Highest values: [], Steps: 50, Repeat: 20\nTime ~=    9999\n              µs\n';
  put(`weights/run-${run}.txt`, text);
}
for (const [kind, limit, perTx] of [['remark', 949, 1_579_600_000n], ['transfer', 861, 1_741_700_000n]]) {
  if (name === 'no-transfers' && kind === 'transfer') continue;
  const section = `fill-${kind}s`;
  meta(section, `node_sha256=${SHA}\nproducer_sha256=${SHA}\ncode_hash=${HASH}\nkind=${kind}\n`);
  const count = name === 'wrong-count' && kind === 'remark' ? 900 : limit;
  const block = (number, txs, full, endReason) => ({ number, hash: HASH, txs, extrinsics: txs + 1, failed: 0, bytes: txs * 3455, normalRefTimePs: String(perTx * BigInt(txs)),
    full, buildMs: 1000, endReason, finalized: !(name === 'not-finalized' && number === 42), finalitySeconds: 1.5 });
  const file = (mode, blocks) => put(`${section}/fill-${mode}.json`, JSON.stringify({ kind, mode, spec: 129, tx: 2, codeHash: HASH, modelLimit: limit, submitted: 1000, included: 1000, blocks }));
  file('natural', [block(30, 700, false, 'HitDeadline'), block(31, 650, false, 'HitDeadline')]);
  file('full', [block(40, 200, false, 'NoMoreTransactions'), ...[41, 42, 43].map((n) => block(n, count, true, 'HitBlockWeightLimit'))]);
  for (let run = 1; run <= 5; run++) {
    put(`${section}/replay-${run}.txt`, [41, 42, 43].map((n) => {
      const took = name === 'over-weight-block' && n === 42 && run === 3 ? 1_600_000_000 : 900_000_000 + run * 1_000_000, weight = 1_500_500_000;
      const c = (x) => x.toLocaleString('en-US');
      return `2000-01-01 00:00:00 Block ${n} with ${String(count + 1).padStart(5)} tx used ${((took / weight) * 100).toFixed(2).padStart(6)}% of its weight (${c(took).padStart(14)} of ${c(weight).padStart(14)} ns)${took > weight ? ' - OVER WEIGHT!' : ''}`;
    }).join('\n') + '\n');
  }
}
