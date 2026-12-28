// Runtime 128 upgrade and rollback rehearsal from runtime 125 (Main Net) or, with START_SPEC=127, from 127 (Testnet 2).
// Two nodes on `--dev`: A mines and votes, B only follows. The node is built from the start runtime's tree,
// i.e. without the H-01 GRANDPA import fix, as most Main Net nodes are today: no GRANDPA set change
// is executed here (that needs node 0.2.1, see r128-devnet-sets.mjs).
//
//   node r128-devnet-upgrade.mjs NODE_BASE RUNTIME_128 RUNTIME_129_ROLLBACK WORKDIR [RELAYER]
//
// All artifacts use the devnet-only feature `devnet-fast-governance` (10-block SetCode delay).
// 1. Start runtime: a transfer; reward releases; on 125 no emergency recovery call.
// 2. Governance (2 of 3: Alice, Bob, Charlie) schedules set_code(128); Dave executes it.
// 3. Runtime 128: both nodes switch; finality and reward releases continue; the proven-finality mark
//    is seeded and follows the releases; Freeland storage is v1; emergency recovery is refused while
//    finality runs; rotations with duplicate keys are refused; the set id is still 0.
// 4. Governance schedules set_code(129) = the start runtime's code; Dave executes it.
// 5. Runtime 129: transfers and reward releases continue.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, rmSync, openSync, readFileSync, existsSync } from 'node:fs';
import { ApiPromise, WsProvider } from '@polkadot/api';
import { Keyring } from '@polkadot/keyring';
import { u8aToHex } from '@polkadot/util';
import { blake2AsHex, cryptoWaitReady, xxhashAsHex } from '@polkadot/util-crypto';

const [bin, wasmNewPath, wasmRollbackPath, work, relayerBin] = process.argv.slice(2);
const START = Number(process.env.START_SPEC || 125);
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

// 1. The start runtime.
check(`chain starts on runtime ${START}`, (await spec(api)) === START);
{
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check(`${START}: transfer`, r.ok, r.error ?? `#${r.height}`);
  check(`${START}: emergency recovery call ${START === 125 ? 'missing' : 'present'}`, (api.tx.mfcGovernance.emergencyRotateGrandpa === undefined) === (START === 125));
  await checkRelayer(String(START), 0);
}

// 2. Upgrade to 128.
const upgradedAt = await upgrade(wasmNewPath, `${START} -> 128`);
await waitFor(async () => (await spec(api)) === 128 && (await spec(apiB)) === 128, 60, 'both nodes on 128');
check('both nodes run 128 after the upgrade', (await spec(api)) === 128 && (await spec(apiB)) === 128);
await waitFor(async () => (await finalized()) > upgradedAt + 2, 120, 'finality after the upgrade');
check('finality continues after the upgrade', (await finalized()) > upgradedAt + 2, `finalized #${await finalized()}, B best #${await best(apiB)}`);
await checkRelayer('128', upgradedAt);

// 3. Runtime 128.
await waitFor(async () => api.tx.mfcGovernance.emergencyRotateGrandpa !== undefined, 30, 'the new call in the metadata');
{
  const seeded = await api.query.mfcRewards.latestProvenFinalized();
  check('128: the proven-finality mark is seeded from earlier releases', seeded.isSome, seeded.toString());
  if (relayerBin) {
    await waitFor(async () => releasedAfter(upgradedAt + 5), 180, 'a release of a block built on 128');
    const mark = (await api.query.mfcRewards.latestProvenFinalized()).unwrap().toNumber();
    check('128: the mark follows the releases', mark > upgradedAt, `#${mark}`);
  }
  const versionKey = xxhashAsHex('FreelandRecords', 128) + xxhashAsHex(':__STORAGE_VERSION__:', 128).slice(2);
  const version = (await api.rpc.state.getStorage(versionKey)).toString();
  check('128: Freeland storage version 1 (M-03 migration ran)', version === '0x0100', version);
  check('128: GRANDPA set id is still 0', (await api.query.grandpa.currentSetId()).toNumber() === 0);
  const authority = (await api.query.grandpa.authorities())[0];
  const set = [[authority[0], 1]];
  const fin = await finalized();
  const early = await submit(api, api.tx.mfcGovernance.emergencyRotateGrandpa(set, 10, fin, (await best()) + 25), dave);
  check('128: emergency recovery from a non-governance account fails', !early.ok, early.error);
  let refused = '';
  try {
    await governanceCall(api.tx.mfcGovernance.emergencyRotateGrandpa(set, 10, fin, (await best()) + 25), 'emergency while finality runs');
  } catch (e) { refused = String(e.message); }
  check('128: emergency recovery is refused while finality runs', /FinalityNotStalled/.test(refused), refused);
  refused = '';
  try {
    await governanceCall(api.tx.mfcGovernance.rotateGrandpa([[authority[0], 1], [authority[0], 1]], 5, null, (await best()) + 20), 'duplicate rotation');
  } catch (e) { refused = String(e.message); }
  check('128: a rotation with a duplicate key is refused (L-04)', /DuplicateAuthority/.test(refused), refused);
  check('128: no governance proposal was stored', (await api.query.mfcGovernance.proposals.entries()).length === 0);
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check('128: transfer', r.ok, r.error ?? `#${r.height}`);
}

// 4. Rollback to 129 = the start runtime's code.
const rolledAt = await upgrade(wasmRollbackPath, '128 -> 129 rollback');
await waitFor(async () => (await spec(api)) === 129 && (await spec(apiB)) === 129, 60, 'both nodes on 129');
check('both nodes run 129 after the rollback', (await spec(api)) === 129 && (await spec(apiB)) === 129);
await waitFor(async () => (await finalized()) > rolledAt + 2, 120, 'finality after the rollback');
check('finality continues after the rollback', (await finalized()) > rolledAt + 2, `finalized #${await finalized()}`);
await checkRelayer('129', rolledAt);
{
  if (START === 125) {
    await waitFor(async () => api.tx.mfcGovernance.emergencyRotateGrandpa === undefined, 30, 'the new call to leave the metadata');
    check('129: the emergency call is gone again', api.tx.mfcGovernance.emergencyRotateGrandpa === undefined);
  }
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check('129: transfer', r.ok, r.error ?? `#${r.height}`);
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
