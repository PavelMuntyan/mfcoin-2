// Runtime 127 upgrade and rollback rehearsal on the runtime 125 line (Main Net and Testnet 2 run 125).
// Two nodes on `--dev`: A mines and votes, B only follows. The node is built from the runtime 125 tree,
// i.e. without the H-01 GRANDPA import fix, as most Main Net nodes are today: no GRANDPA set change
// is executed here (that needs node 0.2.1, see r127-devnet-sets.mjs).
//
//   node r127-devnet-upgrade.mjs NODE_125 RUNTIME_127 RUNTIME_128_ROLLBACK WORKDIR [RELAYER]
//
// All artifacts use the devnet-only feature `devnet-fast-governance` (10-block SetCode delay).
// 1. Runtime 125: a transfer; reward releases; no emergency recovery call.
// 2. Governance (2 of 3: Alice, Bob, Charlie) schedules set_code(127); Dave executes it.
// 3. Runtime 127: both nodes switch; finality and reward releases continue; the proven-finality mark
//    is seeded and follows the releases; Freeland storage is v1; emergency recovery is refused while
//    finality runs; rotations with duplicate keys are refused; the set id is still 0.
// 4. Governance schedules set_code(128) = runtime 125's code; Dave executes it.
// 5. Runtime 128: transfers and reward releases continue.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, rmSync, openSync, readFileSync, existsSync } from 'node:fs';
import { ApiPromise, WsProvider } from '@polkadot/api';
import { Keyring } from '@polkadot/keyring';
import { u8aToHex } from '@polkadot/util';
import { blake2AsHex, cryptoWaitReady, xxhashAsHex } from '@polkadot/util-crypto';

const [bin, wasmNewPath, wasmRollbackPath, work, relayerBin] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });

const NODES = { A: { rpc: 9971, p2p: 30571 }, B: { rpc: 9972, p2p: 30572 } };
for (const [name, n] of Object.entries(NODES)) {
  n.nodeKey = `${work}/${name}.key`;
  spawnSync(bin, ['key', 'generate-node-key', '--file', n.nodeKey]);
  const out = spawnSync(bin, ['key', 'inspect-node-key', '--file', n.nodeKey]);
  n.peerId = (out.stdout.toString() + out.stderr.toString()).match(/12D3Koo\w+/)[0];
}
const common = (name) => ['--base-path', `${work}/${name}`, '--node-key-file', NODES[name].nodeKey, '--port', String(NODES[name].p2p),
  '--rpc-port', String(NODES[name].rpc), '--rpc-methods', 'unsafe', '--no-prometheus', '--no-mdns', '--state-pruning', 'archive'];
const procs = [];
// Justification for every finalized block, as on Main Net: the relayer needs them as evidence.
const startNode = (name, args) => procs.push(spawn(bin, [...common(name), ...args], { env: { ...process.env, MFCOIN_GRANDPA_JUSTIFICATION_PERIOD: '1' }, stdio: ['ignore', openSync(`${work}/${name}.log`, 'a'), openSync(`${work}/${name}.log`, 'a')] }));
startNode('A', ['--dev']);
startNode('B', ['--chain', 'dev', '--disable-pow-mining', '--reserved-only', '--reserved-nodes', `/ip4/127.0.0.1/tcp/${NODES.A.p2p}/p2p/${NODES.A.peerId}`]);

const results = [];
const check = (label, pass, detail) => { results.push(pass); console.log(`${pass ? 'PASS' : 'FAIL'} ${label}${detail !== undefined ? `: ${detail}` : ''}`); };
const info = (label, detail) => console.log(`INFO ${label}: ${detail}`);

await cryptoWaitReady();
await sleep(12000);
const api = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.A.rpc}`), noInitWarn: true });
const apiB = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.B.rpc}`), noInitWarn: true });
const keyring = new Keyring({ type: 'sr25519' });
const [alice, bob, charlie, dave, eve, ferdie] = ['Alice', 'Bob', 'Charlie', 'Dave', 'Eve', 'Ferdie'].map((n) => keyring.addFromUri(`//${n}`));
const spec = async (a) => (await a.rpc.state.getRuntimeVersion()).specVersion.toNumber();
const best = async (a = api) => (await a.rpc.chain.getHeader()).number.toNumber();
const finalized = async (a = api) => (await a.rpc.chain.getHeader(await a.rpc.chain.getFinalizedHead())).number.toNumber();
const free = async (who) => (await api.query.system.account(who.address ?? who)).data.free.toBigInt();
async function waitFor(fn, seconds, what) {
  for (let i = 0; i < seconds; i++) { if (await fn()) return true; await sleep(1000); }
  console.log(`     (timed out waiting for ${what})`);
  return false;
}

/** Sign with polkadot.js, wait for the block; { ok, height, index, events, error }. */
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
const moduleError = (a, data) => {
  try { if (data.isModule) { const m = a.registry.findMetaError(data.asModule); return `${m.section}.${m.name}`; } } catch { /* fall through */ }
  return data.toString();
};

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

async function upgrade(wasmPath, label) {
  const code = readFileSync(wasmPath);
  const executeAt = (await best()) + 10 + 5;
  const call = api.tx.mfcGovernance.setCode(u8aToHex(code), executeAt);
  const proposalId = blake2AsHex(call.method.toU8a().slice(1));
  await governanceCall(call, `schedule ${label}`);
  const stored = await api.query.mfcGovernance.proposals(proposalId);
  check(`${label}: governance scheduled set_code`, stored.isSome, `proposal ${proposalId.slice(0, 10)}…, execute at #${executeAt}, ${code.length} bytes`);
  const early = await submit(api, api.tx.mfcGovernance.execute(proposalId), dave);
  check(`${label}: execute before the delay fails`, !early.ok, early.error);
  await waitFor(async () => (await best()) >= executeAt, 300, 'executeAt');
  const r = await submit(api, api.tx.mfcGovernance.execute(proposalId), dave);
  check(`${label}: Dave executes the proposal (permissionless)`, r.ok, r.ok ? `block #${r.height}` : r.error);
  return r.height;
}

await waitFor(async () => (await finalized()) >= 3, 120, 'initial finality');
// The reward relayer, signing as AliceStash so its nonces do not collide with Alice's governance calls.
const relayerLog = `${work}/relayer.log`;
if (relayerBin) {
  procs.push(spawn(relayerBin, [], { env: { ...process.env, DEVNET_WS_URL: `ws://127.0.0.1:${NODES.A.rpc}`, MFC_RELAYER_QUEUE: `${work}/relayer.queue.json`, MFC_RELAYER_SEED: '//Alice//stash' },
    stdio: ['ignore', openSync(relayerLog, 'a'), openSync(relayerLog, 'a')] }));
}
const releasedAfter = (block) => existsSync(relayerLog) && [...readFileSync(relayerLog, 'utf8').matchAll(/validator_relay_finalized=true target=(\d+)/g)].some((m) => Number(m[1]) > block);
async function checkRelayer(label, block) {
  if (!relayerBin) return;
  const ok = await waitFor(async () => releasedAfter(block), 180, `a relayer release after #${block}`);
  check(`${label}: the relayer finalizes reward releases for blocks after #${block}`, ok);
}
/** The newest release record after `block`, compared with its obligation. */
async function lastRelease(after) {
  const entries = await api.query.mfcRewards.validatorReleases.entries();
  const rows = entries.map(([k, v]) => [k.args[0].toNumber(), v.unwrap()]).filter(([n]) => n > after).sort((a, b) => b[0] - a[0]);
  return rows[0] ?? null;
}
console.log(`network up: spec ${await spec(api)}, best #${await best()}, finalized #${await finalized()}`);

// 1. Runtime 125.
check('chain starts on runtime 125', (await spec(api)) === 125);
{
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check('125: transfer', r.ok, r.error ?? `#${r.height}`);
  check('125: no emergency recovery call yet', api.tx.mfcGovernance.emergencyRotateGrandpa === undefined);
  await checkRelayer('125', 0);
}

// 2. Upgrade to 127.
const upgradedAt = await upgrade(wasmNewPath, '125 -> 127');
await waitFor(async () => (await spec(api)) === 127 && (await spec(apiB)) === 127, 60, 'both nodes on 127');
check('both nodes run 127 after the upgrade', (await spec(api)) === 127 && (await spec(apiB)) === 127);
await waitFor(async () => (await finalized()) > upgradedAt + 2, 120, 'finality after the upgrade');
check('finality continues after the upgrade', (await finalized()) > upgradedAt + 2, `finalized #${await finalized()}, B best #${await best(apiB)}`);
await checkRelayer('127', upgradedAt);

// 3. Runtime 127.
await waitFor(async () => api.tx.mfcGovernance.emergencyRotateGrandpa !== undefined, 30, 'the new call in the metadata');
{
  const seeded = await api.query.mfcRewards.latestProvenFinalized();
  check('127: the proven-finality mark is seeded from earlier releases', seeded.isSome, seeded.toString());
  if (relayerBin) {
    await waitFor(async () => releasedAfter(upgradedAt + 5), 180, 'a release of a block built on 127');
    const mark = (await api.query.mfcRewards.latestProvenFinalized()).unwrap().toNumber();
    check('127: the mark follows the releases', mark > upgradedAt, `#${mark}`);
  }
  const versionKey = xxhashAsHex('FreelandRecords', 128) + xxhashAsHex(':__STORAGE_VERSION__:', 128).slice(2);
  const version = (await api.rpc.state.getStorage(versionKey)).toString();
  check('127: Freeland storage version 1 (M-03 migration ran)', version === '0x0100', version);
  check('127: GRANDPA set id is still 0', (await api.query.grandpa.currentSetId()).toNumber() === 0);
  const authority = (await api.query.grandpa.authorities())[0];
  const set = [[authority[0], 1]];
  const fin = await finalized();
  const early = await submit(api, api.tx.mfcGovernance.emergencyRotateGrandpa(set, 0, fin, (await best()) + 25), dave);
  check('127: emergency recovery from a non-governance account fails', !early.ok, early.error);
  let refused = '';
  try {
    await governanceCall(api.tx.mfcGovernance.emergencyRotateGrandpa(set, 0, fin, (await best()) + 25), 'emergency while finality runs');
  } catch (e) { refused = String(e.message); }
  check('127: emergency recovery is refused while finality runs', /FinalityNotStalled/.test(refused), refused);
  refused = '';
  try {
    await governanceCall(api.tx.mfcGovernance.rotateGrandpa([[authority[0], 1], [authority[0], 1]], 5, null, (await best()) + 20), 'duplicate rotation');
  } catch (e) { refused = String(e.message); }
  check('127: a rotation with a duplicate key is refused (L-04)', /DuplicateAuthority/.test(refused), refused);
  check('127: no governance proposal was stored', (await api.query.mfcGovernance.proposals.entries()).length === 0);
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check('127: transfer', r.ok, r.error ?? `#${r.height}`);
}

// 4. Rollback to 128 = runtime 125's code.
const rolledAt = await upgrade(wasmRollbackPath, '127 -> 128 rollback');
await waitFor(async () => (await spec(api)) === 128 && (await spec(apiB)) === 128, 60, 'both nodes on 128');
check('both nodes run 128 after the rollback', (await spec(api)) === 128 && (await spec(apiB)) === 128);
await waitFor(async () => (await finalized()) > rolledAt + 2, 120, 'finality after the rollback');
check('finality continues after the rollback', (await finalized()) > rolledAt + 2, `finalized #${await finalized()}`);
await checkRelayer('128', rolledAt);
{
  await waitFor(async () => api.tx.mfcGovernance.emergencyRotateGrandpa === undefined, 30, 'the new call to leave the metadata');
  check('128: the emergency call is gone again', api.tx.mfcGovernance.emergencyRotateGrandpa === undefined);
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check('128: transfer', r.ok, r.error ?? `#${r.height}`);
}
if (relayerBin) {
  const log = readFileSync(relayerLog, 'utf8');
  check('the relayer never stopped with a fatal error', !/fatal|panicked/i.test(log));
}

const ok = results.every(Boolean);
console.log(ok ? 'UPGRADE_OK' : 'UPGRADE_FAILED');
await api.disconnect(); await apiB.disconnect();
for (const p of procs) p.kill('SIGINT');
await sleep(3000);
process.exit(ok ? 0 : 1);
