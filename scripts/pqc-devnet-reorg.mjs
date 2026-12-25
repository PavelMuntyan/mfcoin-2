// Stage 11.3: finality stall, reorg and expiry with hybrid transactions on a local four-node
// network (`--chain local`: GRANDPA voters Alice, Bob, Charlie, Dave; finality needs three).
// A and B mine, C and D only vote. All nodes use reserved-only peering so the test can
// partition the network through the unsafe RPC.
//
//   node pqc-devnet-reorg.mjs NODE_BINARY MLDSA_SIGN WORKDIR
//
// 1. Finality stall: stop C and D, include a hybrid transaction, check that it stays
//    unfinalized, restart C and D, check that it becomes final.
// 2. Reorg: with C and D stopped, partition A from B. Eve binds a key and sends a hybrid
//    transaction on A's fork while B mines a heavier fork. Rejoin, let A reorg to B's chain, and
//    report what happened to the binding and the hybrid transaction.
// 3. Expiry: a mortal hybrid transaction is included inside its era and rejected after it; a
//    hybrid signature over another birth block hash is rejected.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, rmSync, openSync } from 'node:fs';
import { connect } from './pqc-devnet-lib.mjs';
import { u8aToHex } from '@polkadot/util';

const [bin, signer, work] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });

const NODES = {
  A: { key: 'alice', rpc: 9961, p2p: 30561, mine: 1 },
  B: { key: 'bob', rpc: 9962, p2p: 30562, mine: 3 },
  C: { key: 'charlie', rpc: 9963, p2p: 30563, mine: 0 },
  D: { key: 'dave', rpc: 9964, p2p: 30564, mine: 0 },
};
for (const [name, n] of Object.entries(NODES)) {
  n.nodeKey = `${work}/${name}.key`;
  spawnSync(bin, ['key', 'generate-node-key', '--file', n.nodeKey]);
  const out = spawnSync(bin, ['key', 'inspect-node-key', '--file', n.nodeKey]);
  n.peerId = (out.stdout.toString() + out.stderr.toString()).match(/12D3Koo\w+/)[0];
  n.addr = `/ip4/127.0.0.1/tcp/${n.p2p}/p2p/${n.peerId}`;
}

function start(name) {
  const n = NODES[name];
  const others = Object.entries(NODES).filter(([o]) => o !== name).map(([, o]) => o.addr);
  const args = ['--chain', 'local', `--${n.key}`, '--base-path', `${work}/${name}`, '--node-key-file', n.nodeKey,
    '--port', String(n.p2p), '--rpc-port', String(n.rpc), '--rpc-methods', 'unsafe', '--no-prometheus', '--no-mdns',
    '--reserved-only', ...others.flatMap((a) => ['--reserved-nodes', a]), '--state-pruning', 'archive'];
  if (n.mine === 0) args.push('--disable-pow-mining');
  else args.push('--pow-mining-threads', String(n.mine));
  const log = openSync(`${work}/${name}.log`, 'a');
  n.proc = spawn(bin, args, { stdio: ['ignore', log, log] });
}
async function stop(name) {
  NODES[name].proc.kill('SIGINT');
  await new Promise((r) => NODES[name].proc.once('exit', r));
}

const results = [];
const check = (label, pass, detail) => { results.push(pass); console.log(`${pass ? 'PASS' : 'FAIL'} ${label}${detail ? `: ${detail}` : ''}`); };

for (const name of Object.keys(NODES)) start(name);
await sleep(15000);
const a = await connect(`ws://127.0.0.1:${NODES.A.rpc}`, signer);
const b = await connect(`ws://127.0.0.1:${NODES.B.rpc}`, signer);
const alice = a.keyring.addFromUri('//Alice');
const eve = a.keyring.addFromUri('//Eve');
const SEED_ALICE = '33'.repeat(32);
const SEED_EVE = '44'.repeat(32);
const num = async (d, hash) => Number((await d.rpc('chain_getHeader', hash ? [hash] : [])).number);
const finalized = async (d) => num(d, await d.rpc('chain_getFinalizedHead', []));
async function waitFor(fn, seconds, what) {
  for (let i = 0; i < seconds; i++) { if (await fn()) return true; await sleep(1000); }
  console.log(`     (timed out waiting for ${what})`);
  return false;
}

await waitFor(async () => (await finalized(a)) >= 3, 120, 'initial finality');
console.log(`network up: best #${await num(a)}, finalized #${await finalized(a)}`);

// Alice binds and waits for finality.
{
  const xt = a.extrinsic(alice, a.bindCall(alice, SEED_ALICE), await a.nonceOf(alice), null);
  await a.send(xt);
  const inc = await a.waitIncluded(xt, 120);
  await waitFor(async () => inc && (await finalized(a)) >= inc.number, 120, 'bind finality');
  check('Alice binds a key and it is finalized', !!inc && (await a.api.query.pqcKeys.pqcKeys(alice.address)).isSome);
}

// 1. Finality stall.
await stop('C'); await stop('D');
const f0 = await finalized(a);
{
  const xt = a.hybrid(alice, SEED_ALICE, a.remark('during stall'), await a.nonceOf(alice));
  const r = await a.send(xt);
  const inc = await a.waitIncluded(xt, 120);
  await sleep(30000);
  const f1 = await finalized(a);
  check('hybrid tx is included during a finality stall', r.ok && !!inc, inc ? `block #${inc.number}` : r.error);
  check('finality is stalled with 2 of 4 voters', f1 === f0, `finalized #${f0} -> #${f1}, best #${await num(a)}`);
  start('C'); start('D');
  const ok = await waitFor(async () => inc && (await finalized(a)) >= inc.number, 180, 'finality to resume');
  check('after C and D return, the block with the hybrid tx is finalized', ok, `finalized #${await finalized(a)}`);
}

// 2. Reorg that removes a binding. Removing a reserved peer does not close an open connection,
// so the partition is made by stopping nodes: B stops; A alone builds fork A with Eve's binding
// and hybrid transaction; A stops; B restarts alone and mines a longer fork B (three threads); A
// restarts and must reorg onto fork B. The test then checks that the binding from the retracted
// blocks comes back on the new chain by itself. Spec 1.1 (finding H01): the hybrid transaction does
// not, because a hybrid transaction without a bound key is invalid in the pool too; the wallet signs
// it again once the binding is back, and that one is included.
await stop('C'); await stop('D');
await stop('B');
const forkBase = await num(a);
console.log(`B stopped at about #${forkBase}`);
let bindXt, bindInc, eveHybrid, eveHybridInc;
{
  const n0 = await a.nonceOf(eve);
  bindXt = a.extrinsic(eve, a.bindCall(eve, SEED_EVE), n0, null);
  await a.send(bindXt);
  bindInc = await a.waitIncluded(bindXt, 120);
  eveHybrid = a.hybrid(eve, SEED_EVE, a.remark('eve on the losing fork'), n0 + 1);
  const r = await a.send(eveHybrid);
  eveHybridInc = await a.waitIncluded(eveHybrid, 120);
  check('Eve binds and sends a hybrid tx on fork A', !!bindInc && r.ok && !!eveHybridInc, `bind #${bindInc?.number}, hybrid #${eveHybridInc?.number}`);
}
const forkATip = await num(a);
await a.api.disconnect();
await stop('A');
start('B');
await sleep(15000);
const b2 = await connect(`ws://127.0.0.1:${NODES.B.rpc}`, signer);
await waitFor(async () => (await num(b2)) > forkATip + 15, 300, 'fork B to outgrow fork A');
console.log(`fork A tip #${forkATip}, fork B tip #${await num(b2)}`);
await b2.api.disconnect();
start('A');
await sleep(15000);
const a2 = await connect(`ws://127.0.0.1:${NODES.A.rpc}`, signer);
const reorged = await waitFor(async () => {
  const h = await a2.rpc('chain_getBlockHash', [bindInc.number]);
  return h !== bindInc.hash && (await num(a2)) > forkATip;
}, 180, 'A to reorg onto B');
check('A reorgs onto the longer fork B and drops the fork-A blocks', reorged, `A best #${await num(a2)}`);
{
  // The restarted node still has the fork-A blocks in its database. On the reorg, the pool takes
  // the extrinsics of the retracted blocks back: the bind is valid and re-included; the hybrid
  // transaction is invalid while Eve has no key on the new chain, so the pool drops it.
  const find = async (xt) => {
    const hex = u8aToHex(xt);
    for (let n = forkBase; n <= (await num(a2)); n++) {
      const block = await a2.rpc('chain_getBlock', [await a2.rpc('chain_getBlockHash', [n])]);
      if (block.block.extrinsics.includes(hex)) return n;
    }
    return null;
  };
  let bindAgain = null;
  await waitFor(async () => (bindAgain = await find(bindXt)), 120, 'the retracted bind to be re-included');
  check('the retracted bind is re-included on the new chain', !!bindAgain, `#${bindAgain}`);
  check('Eve is bound on the new chain', (await a2.api.query.pqcKeys.pqcKeys(eve.address)).isSome);
  const oldHybrid = await find(eveHybrid);
  console.log(`retracted hybrid tx on the new chain: ${oldHybrid ? `#${oldHybrid}` : 'no (dropped by the pool, expected in 1.1)'}`);
  if (!oldHybrid) {
    // What the wallet does: sign the transaction again (new bytes, so not banned) and resend.
    const again = a2.hybrid(eve, SEED_EVE, a2.remark('eve again after the reorg'), await a2.nonceOf(eve));
    const r = await a2.send(again);
    const inc = await a2.waitIncluded(again, 120);
    check('a re-signed hybrid tx is included after the rebind', r.ok && !!inc && inc.number >= bindAgain, inc ? `#${inc.number}` : r.error);
  } else {
    check('the retracted hybrid tx is re-included only after the bind', oldHybrid >= bindAgain, `#${oldHybrid}`);
  }
}
await a2.api.disconnect();
const a3 = await connect(`ws://127.0.0.1:${NODES.A.rpc}`, signer);
Object.assign(a, a3);
start('C'); start('D');
await waitFor(async () => (await finalized(a)) > forkATip, 240, 'finality after the reorg');
console.log(`finalized #${await finalized(a)} after the reorg`);

// 3. Expiry of mortal hybrid transactions.
{
  const best = await num(a);
  const birth = { period: 8, birthNumber: best, birthHash: await a.rpc('chain_getBlockHash', [best]) };
  const xt = a.hybrid(alice, SEED_ALICE, a.remark('mortal'), await a.nonceOf(alice), birth);
  const r = await a.send(xt);
  check('mortal hybrid tx inside its era is accepted', r.ok && !!(await a.waitIncluded(xt, 60)), r.error);

  const old = Math.max(1, (await num(a)) - 40);
  const stale = { period: 8, birthNumber: old, birthHash: await a.rpc('chain_getBlockHash', [old]) };
  const r2 = await a.send(a.hybrid(alice, SEED_ALICE, a.remark('expired'), await a.nonceOf(alice), stale));
  check('mortal hybrid tx after its era is rejected', !r2.ok, r2.error?.slice(0, 80));

  const now = await num(a);
  const good = { period: 8, birthNumber: now, birthHash: await a.rpc('chain_getBlockHash', [now]) };
  const other = { ...good, birthHash: await a.rpc('chain_getBlockHash', [now - 1]) };
  const call = a.remark('wrong birth hash');
  const n = await a.nonceOf(alice);
  const sig = a.mldsa(SEED_ALICE, 'mfcoin/tx/v1', a.pqcMessage(alice.publicKey, call, n, other)).sig;
  const r3 = await a.send(a.extrinsic(alice, call, n, sig, good));
  check('ML-DSA signature over another birth block hash is rejected', !r3.ok, r3.error?.slice(0, 80));
}

const ok = results.every(Boolean);
console.log(ok ? 'REORG_OK' : 'REORG_FAILED');
for (const name of Object.keys(NODES)) NODES[name].proc?.kill('SIGINT');
await sleep(3000);
process.exit(ok ? 0 : 1);
