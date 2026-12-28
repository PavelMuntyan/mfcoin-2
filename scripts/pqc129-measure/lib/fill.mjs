// Fills blocks of a private dev chain with hybrid transactions from one account and records what each block holds.
//   node fill.mjs remark|transfer natural|full WS SIGNER CODE_HASH LIMIT WANT NODE_LOG OUT.json
// pqc-devnet-lib.mjs is the unchanged file of commit b8988a6.
import { readFileSync, writeFileSync } from 'node:fs';
import { u8aToHex } from '@polkadot/util';
import { blake2AsU8a } from '@polkadot/util-crypto';
import { connect } from './pqc-devnet-lib.mjs';

const [kind, mode, url, signer, codeHash, limitArg, wantArg, nodeLog, outFile] = process.argv.slice(2);
if (!['remark', 'transfer'].includes(kind) || !['natural', 'full'].includes(mode) || !outFile) throw new Error('usage');
if (!/^ws:\/\/127\.0\.0\.1:\d+$/.test(url)) throw new Error('only a node on 127.0.0.1');
const LIMIT = Number(limitArg), WANT = Number(wantArg);
const SEED = '22'.repeat(32);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const fail = (why) => { console.log(`FILL_FAILED ${why}`); process.exit(1); };

const d = await connect(url, signer);
// This must be the private dev chain with the candidate, never a live network.
if ((await d.rpc('system_chain')) !== 'Development') fail('not a dev chain');
if (d.spec !== 129 || d.txv !== 2) fail(`spec ${d.spec} / tx ${d.txv}, expected 129 / 2`);
const onChain = await d.rpc('state_getStorageHash', ['0x3a636f6465']); // blake2_256 of :code
if (onChain !== codeHash) fail(`runtime ${onChain}, expected ${codeHash}`);

const alice = d.keyring.addFromUri('//Alice');
const seen = { best: new Map(), final: new Map() };
let polling = true;
const height = async (hash) => Number((await d.rpc('chain_getHeader', hash ? [hash] : [])).number);
const poll = (async () => {
  let b = 0, f = 0;
  while (polling) {
    const best = await height(), final = await height(await d.rpc('chain_getFinalizedHead'));
    const now = Date.now();
    for (; b < best; seen.best.set(++b, now));
    for (; f < final; seen.final.set(++f, now));
    await sleep(500);
  }
})();
const waitFinal = async (n, seconds) => {
  for (let i = 0; i < seconds; i++) { if (seen.final.has(n)) return; await sleep(1000); }
  fail(`block ${n} not finalized within ${seconds} s`);
};

const bind = d.extrinsic(alice, d.bindCall(alice, SEED), await d.nonceOf(alice), null);
const sent = await d.send(bind);
if (!sent.ok) fail(`bind refused: ${sent.error}`);
// Read the state, not the blocks: a new dev chain makes many blocks per second, more than waitIncluded looks through.
for (let i = 0; (await d.api.query.pqcKeys.pqcKeys(alice.address)).isNone; i++) { if (i > 180) fail('no key bound in 180 s'); await sleep(1000); }
await waitFinal(await height(), 300);

// Two blocks more than wanted: the first and the last one are usually partial.
const N = (WANT + 2) * LIMIT;
const deposit = d.api.consts.balances.existentialDeposit;
const call = (i) => kind === 'remark'
  ? d.remark(`fill-${i}`.padEnd(32, '.'))
  : d.api.tx.balances.transferKeepAlive(blake2AsU8a(`mfc-fill-${i}`, 256), deposit).method.toU8a();
const nonce0 = await d.nonceOf(alice);
const xts = [];
for (let i = 0; i < N; i++) {
  xts.push(d.hybrid(alice, SEED, call(i), nonce0 + i));
  if (i % 100 === 99) await sleep(0); // signing blocks the event loop; let the poll run
}
console.log(`${N} hybrid ${kind}s of ${xts[0].length} bytes signed`);
const start = await height();
let rejected = 0, firstError = '';
const s0 = Date.now();
// The first nonce goes last: until then nothing can be included, so blocks made meanwhile do not eat the queue.
for (const xt of [...xts.slice(1), xts[0]]) { const r = await d.send(xt); if (!r.ok) { rejected++; firstError ||= r.error; } }
const submitMs = Date.now() - s0;
if (rejected) fail(`${rejected} transactions refused by the pool: ${firstError}`);
// The nonce in the state, not the pool's view.
const stateNonce = async () => (await d.api.query.system.account(alice.address)).nonce.toNumber();
for (let i = 0; (await stateNonce()) < nonce0 + N; i++) { if (i > 900) fail('not all transactions were included in 900 s'); await sleep(1000); }
const end = await height();
await waitFinal(end, 300);
polling = false;
await poll;

const maxNormal = d.api.consts.system.blockWeights.perClass.normal.maxTotal.unwrap().refTime.toBigInt();
const logText = readFileSync(nodeLog, 'utf8');
const sentHex = xts.map((x) => u8aToHex(x));
const blocks = [];
for (let n = start + 1; n <= end; n++) {
  const hash = await d.rpc('chain_getBlockHash', [n]);
  const { extrinsics } = (await d.rpc('chain_getBlock', [hash])).block;
  const mine = new Set(extrinsics);
  const txs = sentHex.reduce((a, x) => a + mine.has(x), 0);
  if (!txs) continue;
  const state = await d.api.at(hash);
  const normal = (await state.query.system.blockWeight()).normal.refTime.toBigInt();
  const failed = (await state.query.system.events()).filter(({ event }) => event.section === 'system' && event.method === 'ExtrinsicFailed').length;
  // The last proposal for this height with this number of extrinsics is the one that was mined.
  const line = [...logText.matchAll(/Prepared block for proposing at (\d+) \((\d+) ms\).*?end: (\w+); extrinsics_count: (\d+)/g)]
    .filter((m) => Number(m[1]) === n && Number(m[4]) === extrinsics.length).at(-1);
  blocks.push({
    number: n, hash, txs, extrinsics: extrinsics.length, failed,
    bytes: extrinsics.reduce((a, x) => a + (x.length - 2) / 2, 0),
    normalRefTimePs: normal.toString(),
    full: normal + normal / BigInt(txs) > maxNormal, // one more would not fit
    buildMs: line ? Number(line[2]) : null, endReason: line ? line[3] : null,
    finalized: seen.final.has(n), finalitySeconds: seen.final.has(n) ? (seen.final.get(n) - seen.best.get(n)) / 1000 : null,
  });
}
const included = blocks.reduce((a, b) => a + b.txs, 0);
const full = blocks.filter((b) => b.full).length;
writeFileSync(outFile, `${JSON.stringify({ kind, mode, spec: d.spec, tx: d.txv, codeHash: onChain, modelLimit: LIMIT,
  submitted: N, included, submitMs, extrinsicBytes: xts[0].length, maxNormalPs: maxNormal.toString(), blocks }, null, 2)}\n`);
if (included !== N) fail(`${included} of ${N} included`);
if (mode === 'full' && full < WANT) fail(`${full} full blocks, ${WANT} wanted`);
console.log(`FILL_OK ${kind} ${mode}: ${N} in ${blocks.length} blocks, ${full} full, most ${Math.max(...blocks.map((b) => b.txs))} per block`);
process.exit(0);
