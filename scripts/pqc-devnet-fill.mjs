// Stage 11.3: block fill, bandwidth and archive growth with hybrid transactions on a local dev
// node started with archive pruning and a known base path.
//
//   node pqc-devnet-fill.mjs ws://127.0.0.1:9955 path/to/mldsa_sign BASE_PATH NODE_LOG [N]
//
// Phase 1 sends N legacy remarks from Bob, phase 2 N hybrid remarks from Alice (bound key).
// For each phase it reports blocks used, transactions per block, block bytes, the proposer's
// block preparation time from the node log, and the growth of the node's database directory.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { connect } from './pqc-devnet-lib.mjs';

const [url, signer, basePath, nodeLog, nArg] = process.argv.slice(2);
const N = Number(nArg ?? 1500);
const SEED = '22'.repeat(32);
const d = await connect(url, signer);
const alice = d.keyring.addFromUri('//Alice');
const bob = d.keyring.addFromUri('//Bob');
const du = () => Number(execFileSync('du', ['-sk', basePath]).toString().split('\t')[0]);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function settle(sender, nonce) {
  // Wait until the sender's nonce shows every transaction applied (author_pendingExtrinsics is not
  // reliable with the fork-aware pool: it reports one view), then until two more blocks are
  // finalized, so the database has flushed.
  if (sender) {
    for (let i = 0; i < 300 && (await d.nonceOf(sender)) < nonce; i++) await sleep(1000);
  }
  const target = Number((await d.rpc('chain_getHeader', [])).number) + 2;
  for (;;) {
    const fin = await d.rpc('chain_getFinalizedHead', []);
    if (Number((await d.rpc('chain_getHeader', [fin])).number) >= target) break;
    await sleep(2000);
  }
}

async function phase(label, sender, build) {
  await settle();
  const nonce0 = await d.nonceOf(sender);
  const startBlock = Number((await d.rpc('chain_getHeader', [])).number);
  const startDb = du();
  const xts = [];
  const t0 = Date.now();
  for (let i = 0; i < N; i++) xts.push(await build(i));
  const signMs = Date.now() - t0;
  let rejected = 0;
  let firstError = '';
  const s0 = Date.now();
  for (const xt of xts) {
    const r = await d.send(xt);
    if (!r.ok) { rejected++; firstError ||= r.error; }
  }
  const submitMs = Date.now() - s0;
  await settle(sender, nonce0 + N);
  const endBlock = Number((await d.rpc('chain_getHeader', [])).number);
  const endDb = du();
  const blocks = [];
  for (let n = startBlock + 1; n <= endBlock; n++) {
    const b = await d.rpc('chain_getBlock', [await d.rpc('chain_getBlockHash', [n])]);
    const txs = b.block.extrinsics.length - 1; // minus the timestamp inherent
    if (txs > 0) blocks.push({ n, txs, bytes: b.block.extrinsics.reduce((a, x) => a + (x.length - 2) / 2, 0) });
  }
  const log = readFileSync(nodeLog, 'utf8');
  const prep = blocks.map((b) => {
    const m = log.match(new RegExp(`Prepared block for proposing at ${b.n} \\((\\d+) ms\\)`));
    return m ? Number(m[1]) : null;
  });
  const included = blocks.reduce((a, b) => a + b.txs, 0);
  const bytes = blocks.reduce((a, b) => a + b.bytes, 0);
  console.log(`\n== ${label}: ${N} transactions, ${xts[0].length} bytes each`);
  console.log(`   built in ${signMs} ms, submitted in ${submitMs} ms, rejected by the pool ${rejected}${firstError ? ` (${firstError.slice(0, 80)})` : ''}`);
  console.log(`   included ${included} in ${blocks.length} blocks: ${blocks.map((b, i) => `#${b.n} ${b.txs} tx ${(b.bytes / 1024).toFixed(0)} KiB ${prep[i] ?? '?'} ms`).join('; ')}`);
  console.log(`   block bytes ${bytes} (${(bytes / included).toFixed(0)} per tx); database +${endDb - startDb} KiB (${(((endDb - startDb) * 1024) / included).toFixed(0)} bytes per tx)`);
  return { included, bytes, blocks, db: (endDb - startDb) * 1024, prep };
}

if ((await d.api.query.pqcKeys.pqcKeys(alice.address)).isNone) {
  const xt = d.extrinsic(alice, d.bindCall(alice, SEED), await d.nonceOf(alice), null);
  const r = await d.send(xt);
  if (!r.ok || !(await d.waitIncluded(xt))) throw new Error(`bind failed: ${r.error}`);
  console.log('Alice bound an ML-DSA-65 key');
}

const legacyNonce = await d.nonceOf(bob);
const legacy = await phase('legacy remarks (Bob)', bob, (i) => d.extrinsic(bob, d.remark(`fill-${i}`.padEnd(32, '.')), legacyNonce + i, null));
const hybridNonce = await d.nonceOf(alice);
const hybrid = await phase('hybrid remarks (Alice)', alice, (i) => d.hybrid(alice, SEED, d.remark(`fill-${i}`.padEnd(32, '.')), hybridNonce + i));

const charlie = d.keyring.addFromUri('//Charlie');
const bigNonce = await d.nonceOf(charlie);
// Control: legacy transactions padded to the hybrid size, to separate PQC from plain byte volume.
const big = await phase('legacy remarks padded to the hybrid size (Charlie)', charlie, (i) => d.extrinsic(charlie, d.remark(`fill-${i}`.padEnd(3340, '.')), bigNonce + i, null));
const max = (r) => Math.max(...r.blocks.map((b) => b.txs));
console.log(`\nSUMMARY legacy ${legacy.included}/${N} max ${max(legacy)} tx/block; hybrid ${hybrid.included}/${N} max ${max(hybrid)} tx/block`);
console.log(`SUMMARY bytes per tx: legacy ${(legacy.bytes / legacy.included).toFixed(0)}, hybrid ${(hybrid.bytes / hybrid.included).toFixed(0)}; database per tx: legacy ${(legacy.db / legacy.included).toFixed(0)}, hybrid ${(hybrid.db / hybrid.included).toFixed(0)}`);
console.log(`SUMMARY padded legacy ${big.included}/${N} max ${max(big)} tx/block, ${(big.bytes / big.included).toFixed(0)} bytes per tx`);
console.log(legacy.included === N && hybrid.included === N && big.included === N ? 'FILL_OK' : 'FILL_INCOMPLETE');
await d.api.disconnect();
process.exit(0);
