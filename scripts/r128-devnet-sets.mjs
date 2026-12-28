// Runtime 128 GRANDPA set changes with node 0.2.1 (H-01: blocks go through the GRANDPA import),
// the scenarios of the 2026-12-22 external report: 4 -> 5 validators, 5 -> 4 without Alice, then two of
// the four stop, finality stalls, and governance recovers with the emergency call of runtime 128.
//
//   node r128-devnet-sets.mjs NODE WORKDIR RELAYER
//
// NODE is node 0.2.1 on the runtime 128 tree with the devnet-only feature `devnet-fast-governance`
// (10-block rotation delay, 3-minute stall threshold; NoteStalledDelay stays 20 blocks).
// `--chain local`: GRANDPA set Alice, Bob, Charlie, Dave; governance 2 of 3 Alice, Bob, Charlie.
// Node A (Alice) mines; B, C, D, E (Eve) only vote. RELAYER is the reward relayer of
// branch relayer-stall-proof.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, rmSync, openSync, readFileSync, existsSync } from 'node:fs';
import { ApiPromise, WsProvider } from '@polkadot/api';
import { Keyring } from '@polkadot/keyring';
import { u8aToHex } from '@polkadot/util';
import { cryptoWaitReady } from '@polkadot/util-crypto';

const [bin, work, relayerBin] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });

const NAMES = ['alice', 'bob', 'charlie', 'dave', 'eve'];
const NODES = Object.fromEntries(NAMES.map((n, i) => [n, { rpc: 9981 + i, p2p: 30581 + i }]));
for (const [name, n] of Object.entries(NODES)) {
  n.nodeKey = `${work}/${name}.key`;
  spawnSync(bin, ['key', 'generate-node-key', '--file', n.nodeKey]);
  const out = spawnSync(bin, ['key', 'inspect-node-key', '--file', n.nodeKey]);
  n.peerId = (out.stdout.toString() + out.stderr.toString()).match(/12D3Koo\w+/)[0];
}
const addr = (name) => `/ip4/127.0.0.1/tcp/${NODES[name].p2p}/p2p/${NODES[name].peerId}`;
const procs = {};
function startNode(name) {
  const args = ['--chain', 'local', `--${name}`, '--base-path', `${work}/${name}`, '--node-key-file', NODES[name].nodeKey,
    '--port', String(NODES[name].p2p), '--rpc-port', String(NODES[name].rpc), '--rpc-methods', 'unsafe', '--no-prometheus',
    '--no-mdns', '--state-pruning', 'archive', '--bootnodes', ...NAMES.filter((n) => n !== name).map(addr)];
  if (name !== 'alice') args.push('--disable-pow-mining');
  const log = openSync(`${work}/${name}.log`, 'a');
  procs[name] = spawn(bin, args, { env: { ...process.env, MFCOIN_GRANDPA_JUSTIFICATION_PERIOD: '1' }, stdio: ['ignore', log, log] });
}
NAMES.forEach(startNode);

const results = [];
const check = (label, pass, detail) => { results.push(pass); console.log(`${pass ? 'PASS' : 'FAIL'} ${label}${detail !== undefined ? `: ${detail}` : ''}`); };
const info = (label, detail) => console.log(`INFO ${label}: ${detail}`);

await cryptoWaitReady();
await sleep(15000);
const api = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.alice.rpc}`), noInitWarn: true });
const apiB = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.bob.rpc}`), noInitWarn: true });
const sr = new Keyring({ type: 'sr25519' });
const ed = new Keyring({ type: 'ed25519' });
const [alice, bob, charlie, dave] = ['Alice', 'Bob', 'Charlie', 'Dave'].map((n) => sr.addFromUri(`//${n}`));
const gran = Object.fromEntries(['Alice', 'Bob', 'Charlie', 'Dave', 'Eve'].map((n) => [n, u8aToHex(ed.addFromUri(`//${n}`).publicKey)]));
const best = async (a = api) => (await a.rpc.chain.getHeader()).number.toNumber();
// The node has no grandpa_roundState RPC. A release with set id N after the change proves the
// nodes finalize in set N: GRANDPA precommit signatures include the set id, and the runtime
// verifies them against set N (H-01).
const finalized = async (a = apiB) => (await a.rpc.chain.getHeader(await a.rpc.chain.getFinalizedHead())).number.toNumber();
const setId = async () => (await api.query.grandpa.currentSetId()).toNumber();
const authorities = async () => (await api.query.grandpa.authorities()).map(([k]) => k.toHex());
async function waitFor(fn, seconds, what) {
  for (let i = 0; i < seconds; i++) { if (await fn()) return true; await sleep(1000); }
  console.log(`     (timed out waiting for ${what})`);
  return false;
}
const moduleError = (a, data) => {
  try { if (data.isModule) { const m = a.registry.findMetaError(data.asModule); return `${m.section}.${m.name}`; } } catch { /* fall through */ }
  return data.toString();
};
function submit(a, tx, pair) {
  return new Promise((resolve) => {
    let unsub;
    tx.signAndSend(pair, (r) => {
      if (r.status.isInBlock) {
        const failed = r.events.find(({ event }) => a.events.system.ExtrinsicFailed.is(event));
        a.rpc.chain.getHeader(r.status.asInBlock).then((h) => {
          unsub?.();
          resolve({ ok: !failed, height: h.number.toNumber(), index: r.txIndex, events: r.events, error: failed ? moduleError(a, failed.event.data[0]) : undefined });
        }).catch(() => resolve({ ok: !failed, events: r.events }));
      } else if (r.isError) { unsub?.(); resolve({ ok: false, error: r.status.type }); }
    }).then((u) => { unsub = u; }).catch((e) => resolve({ ok: false, error: String(e.message ?? e) }));
  });
}
const governance = [alice, bob, charlie];
async function governanceCall(call, label) {
  const others = (p) => governance.filter((x) => x !== p)
    .sort((x, y) => Buffer.compare(Buffer.from(x.publicKey), Buffer.from(y.publicKey))).map((x) => x.address);
  const maxWeight = { refTime: 200_000_000_000, proofSize: 6_000_000 };
  const first = await submit(api, api.tx.multisig.asMulti(2, others(alice), null, call, maxWeight), alice);
  if (!first.ok) throw new Error(`${label} first approval: ${first.error}`);
  const second = await submit(api, api.tx.multisig.asMulti(2, others(bob), { height: first.height, index: first.index }, call, maxWeight), bob);
  const executed = second.events?.find(({ event }) => api.events.multisig.MultisigExecuted.is(event));
  if (!second.ok || !executed || executed.event.data[4].isErr) throw new Error(`${label} second approval: ${second.error ?? (executed?.event.data[4].isErr ? moduleError(api, executed.event.data[4].asErr) : 'not executed')}`);
}
/** Schedules through governance and executes once due; returns the proposal id. */
async function propose(call, delay, label) {
  const before = new Set((await api.query.mfcGovernance.proposals.entries()).map(([k]) => k.args[0].toHex()));
  await governanceCall(call, label);
  const after = (await api.query.mfcGovernance.proposals.entries()).map(([k, v]) => [k.args[0].toHex(), v.unwrap()]);
  const [id, proposal] = after.find(([k]) => !before.has(k));
  const executeAt = proposal[`as${proposal.type}`].executeAt.toNumber();
  await waitFor(async () => (await best()) >= executeAt, 600, `${label} execute_at #${executeAt}`);
  const r = await submit(api, api.tx.mfcGovernance.execute(id), dave);
  check(`${label}: executed`, r.ok, r.ok ? `block #${r.height}` : r.error);
  return r.height;
}

const relayerLog = `${work}/relayer.log`;
const relayer = spawn(relayerBin, [], { env: { ...process.env, DEVNET_WS_URL: `ws://127.0.0.1:${NODES.alice.rpc}`, MFC_RELAYER_QUEUE: `${work}/relayer.queue.json`, MFC_RELAYER_SEED: '//Alice//stash' },
  stdio: ['ignore', openSync(relayerLog, 'a'), openSync(relayerLog, 'a')] });
/** The newest release record (target, set id) after `block`. */
async function releaseAfter(block, set) {
  return waitFor(async () => {
    const entries = await api.query.mfcRewards.validatorReleases.entries();
    return entries.some(([k, v]) => k.args[0].toNumber() > block && v.unwrap().setId.toNumber() === set);
  }, 300, `a reward release with set ${set} after #${block}`);
}

await waitFor(async () => (await finalized()) >= 5, 180, 'initial finality');
info('start', `spec ${(await api.rpc.state.getRuntimeVersion()).specVersion}, best #${await best()}, finalized #${await finalized()}, set ${await setId()}`);
check('runtime 128 with four validators', (await authorities()).length === 4);
check('set 0: a reward release', await releaseAfter(0, 0));

// Bob registers a payout account for set 0 only; it must carry over to the next sets he stays in.
const bobPayout = sr.addFromUri('//BobPayout').address;
const genesis = api.genesisHash.toHex();
const payload = api.createType('(Bytes, H256, u64, [u8;32], AccountId, u64)',
  ['mfc:validator-payout:v0', genesis, 0, gran.Bob, bobPayout, 0]).toU8a();
const bobGrandpa = ed.addFromUri('//Bob');
const reg = await submit(api, api.tx.mfcRewards.registerValidatorPayout(0, gran.Bob, bobPayout, 0, u8aToHex(bobGrandpa.sign(payload))), charlie);
check('set 0: Bob registered a payout account', reg.ok, reg.ok ? `block #${reg.height}` : reg.error);
const bobBalance = async () => (await api.query.system.account(bobPayout)).data.free.toBigInt();

// 1. Four to five: Eve joins.
const five = ['Alice', 'Bob', 'Charlie', 'Dave', 'Eve'].map((n) => [gran[n], 1]);
let at = await propose(api.tx.mfcGovernance.rotateGrandpa(five, 5, null, (await best()) + 30), 10, '4 -> 5');
check('4 -> 5: runtime set id 1 at once (H-02)', (await setId()) === 1, await setId());
await waitFor(async () => (await authorities()).length === 5, 120, 'five authorities');
await waitFor(async () => (await finalized()) > at + 8, 180, 'finality on set 1');
check('4 -> 5: finality continues', (await finalized()) > at + 8, `#${await finalized()}`);
check('4 -> 5: the nodes finalize in set 1 (H-01): reward release signed by set 1', await releaseAfter(at + 10, 1));
const carried = await api.query.mfcRewards.validatorPayouts(1, gran.Bob);
check('4 -> 5: Bob\'s payout account carried to set 1', carried.isSome && carried.unwrap().toString() === bobPayout, carried.toString());
const paidBefore = await bobBalance();
check('4 -> 5: Bob paid on set 1 without registering again', await waitFor(async () => (await bobBalance()) > paidBefore, 300, 'a set-1 payment to Bob'));

// 2. Five to four: Alice leaves (her node keeps mining).
const withoutAlice = ['Bob', 'Charlie', 'Dave', 'Eve'].map((n) => [gran[n], 1]);
at = await propose(api.tx.mfcGovernance.rotateGrandpa(withoutAlice, 5, null, (await best()) + 30), 10, '5 -> 4');
check('5 -> 4: runtime set id 2', (await setId()) === 2, await setId());
await waitFor(async () => (await finalized()) > at + 8, 180, 'finality on set 2');
check('5 -> 4: finality continues without Alice', (await finalized()) > at + 8, `#${await finalized()}`);
check('5 -> 4: the nodes finalize in set 2: reward release signed by set 2', await releaseAfter(at + 10, 2));

// 3. While finality is healthy and the proven mark is recent, an emergency change is refused.
// FinalityStallBlocks is 3 minutes of 6-second blocks (30), but devnet PoW blocks come about
// once a second, so this check runs before the stall, not during it.
const pair = ['Bob', 'Eve'].map((n) => [gran[n], 1]);
await waitFor(async () => {
  const mark = (await api.query.mfcRewards.latestProvenFinalized()).unwrapOr(null);
  return mark !== null && (await best()) < mark.toNumber() + 20;
}, 300, 'a recent proven-finality mark');
let refused = '';
try { await governanceCall(api.tx.mfcGovernance.emergencyRotateGrandpa(pair, 10, await finalized(), (await best()) + 40), 'early emergency'); } catch (e) { refused = e.message; }
check('emergency recovery is refused while finality runs', /FinalityNotStalled/.test(refused), refused);

// 4. Charlie and Dave stop: 2 of 4 cannot finalize.
procs.charlie.kill('SIGKILL'); procs.dave.kill('SIGKILL');
const stalledAt = await finalized();
await sleep(30000);
check('two of four gone: finality stops', (await finalized()) <= stalledAt + 2, `finalized #${await finalized()}, best #${await best()}`);
refused = '';
try { await governanceCall(api.tx.mfcGovernance.emergencyRotateGrandpa([[gran.Bob, 1]], 10, await finalized(), (await best()) + 40), 'one validator'); } catch (e) { refused = e.message; }
check('emergency recovery keeps at least half of the set', /TooFewAuthorities|FinalityNotStalled/.test(refused), refused);
// FinalityStallBlocks = 3 minutes of blocks after the newest block proven final on chain.
await waitFor(async () => {
  const mark = (await api.query.mfcRewards.latestProvenFinalized()).unwrapOr(null);
  return mark !== null && (await best()) >= mark.toNumber() + 31;
}, 900, 'the stall threshold');
const lastFinal = await finalized();
at = await propose(api.tx.mfcGovernance.emergencyRotateGrandpa(pair, 10, lastFinal, (await best()) + 40), 20, 'emergency recovery');
check('emergency: runtime set id 3', (await setId()) === 3, await setId());
await waitFor(async () => (await finalized()) > at + 15, 300, 'finality after recovery');
check('emergency: finality resumes with Bob and Eve', (await finalized()) > at + 15, `finalized #${await finalized()}, best #${await best()}`);
check('emergency: the nodes finalize in set 3: reward release signed by set 3', await releaseAfter(at + 25, 3));
const mark = (await api.query.mfcRewards.latestProvenFinalized()).unwrap().toNumber();
check('emergency: the proven-finality mark moves again', mark > at, `#${mark}`);
// 5. A rotation brings back Charlie and Dave, whose nodes are still off. The old set (Bob and Eve) works, so it
// finalizes the block of the rotation itself; the nodes then use the new set and finality stops there. The
// recovery is allowed only after a release has proven that block final: the relayer has to send it during the
// stall (branch relayer-stall-proof; before that it kept back the last 10 finalized blocks).
refused = '';
try { await governanceCall(api.tx.mfcGovernance.emergencyRotateGrandpa(pair, 1, await finalized(), (await best()) + 40), 'short delay'); } catch (e) { refused = e.message; }
check('emergency recovery refuses a wait of one block', /ForcedDelayTooShort/.test(refused), refused);
const withDead = ['Bob', 'Charlie', 'Dave', 'Eve'].map((n) => [gran[n], 1]);
const proven = async () => { const m = (await api.query.mfcRewards.latestProvenFinalized()).unwrapOr(null); return m === null ? -1 : m.toNumber(); };
const stalled = async () => (await best()) >= (await proven()) + 31;
at = await propose(api.tx.mfcGovernance.rotateGrandpa(withDead, 5, null, (await best()) + 30), 10, '2 -> 4 with two dead nodes');
check('2 -> 4: runtime set id 4', (await setId()) === 4, await setId());
await waitFor(async () => (await authorities()).length === 4, 120, 'four authorities');
await waitFor(async () => (await finalized()) >= at + 5 && (await best()) >= at + 40, 300, 'the stall after the rotation');
const rotationBlock = await finalized();
check('2 -> 4: finality stops at the block of the rotation', rotationBlock === at + 5, `finalized #${rotationBlock}, rotation at #${at + 5}`);
check('2 -> 4: the relayer proves that block during the stall', await waitFor(async () => (await proven()) >= rotationBlock, 180, 'the stall proof'), `proven #${await proven()}`);
await waitFor(stalled, 300, 'the second stall threshold');
at = await propose(api.tx.mfcGovernance.emergencyRotateGrandpa(pair, 10, rotationBlock, (await best()) + 40), 20, 'recovery from an applied rotation');
check('recovery from an applied rotation: runtime set id 5', (await setId()) === 5, await setId());
await waitFor(async () => (await finalized()) > at + 15, 300, 'finality after the second recovery');
check('recovery from an applied rotation: finality resumes', (await finalized()) > at + 15, `finalized #${await finalized()}`);
check('recovery from an applied rotation: the nodes finalize in set 5', await releaseAfter(at + 15, 5));

// 6. The same rotation, but Eve stops before its block can become final: no node applies it and all stay in
// set 5. The recovery must then keep the runtime's id 6, because the nodes go from 5 to 6 once. The new set is
// Bob and Charlie: starting Eve again would let the old set finish the rotation.
startNode('charlie');
const apiC = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.charlie.rpc}`), noInitWarn: true });
check('Charlie is back and has followed every set change', await waitFor(async () => (await finalized(apiC)) >= (await finalized()) - 3 && (await finalized(apiC)) > at + 15, 300, 'Charlie to sync'), `finalized #${await finalized(apiC)}`);
at = await propose(api.tx.mfcGovernance.rotateGrandpa(withDead, 25, null, (await best()) + 30), 10, '2 -> 4 without finality');
procs.eve.kill('SIGKILL');
check('2 -> 4 without finality: runtime set id 6', (await setId()) === 6, await setId());
await waitFor(async () => (await authorities()).length === 4 && (await best()) > at + 26, 300, 'four authorities');
const beforeRotation = await finalized();
check('2 -> 4: the block of the rotation is not final', beforeRotation < at + 25, `finalized #${beforeRotation}, rotation at #${at + 25}`);
await waitFor(stalled, 300, 'the third stall threshold');
const bobCharlie = ['Bob', 'Charlie'].map((n) => [gran[n], 1]);
at = await propose(api.tx.mfcGovernance.emergencyRotateGrandpa(bobCharlie, 10, await finalized(), (await best()) + 40), 20, 'recovery from an unapplied rotation');
check('recovery from an unapplied rotation: runtime set id stays 6', (await setId()) === 6, await setId());
await waitFor(async () => (await finalized()) > at + 15, 300, 'finality after the third recovery');
check('recovery from an unapplied rotation: finality resumes', (await finalized()) > at + 15, `finalized #${await finalized()}`);
check('recovery from an unapplied rotation: the nodes finalize in set 6', await releaseAfter(at + 15, 6));
await apiC.disconnect();
check('the relayer never stopped with a fatal error', !/fatal|panicked/i.test(readFileSync(relayerLog, 'utf8')));

const ok = results.every(Boolean);
console.log(ok ? 'SETS_OK' : 'SETS_FAILED');
await api.disconnect(); await apiB.disconnect();
relayer.kill('SIGINT');
for (const p of Object.values(procs)) p.kill('SIGINT');
await sleep(3000);
process.exit(ok ? 0 : 1);
