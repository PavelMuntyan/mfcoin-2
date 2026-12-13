// Runtime 125 (the release planned as "runtime 123") upgrade and rollback rehearsal on the runtime 122 line Main Net runs.
// Two nodes on `--dev`: A mines and votes, B only follows.
//
//   node r123-devnet-upgrade.mjs NODE_122 RUNTIME_125 RUNTIME_126_ROLLBACK WORKDIR [RELAYER]
//
// RELAYER is the reward relayer deployed on Main Net (it follows runtime upgrades without a
// restart); it runs through the whole scenario and must finalize releases on every runtime.
// All artifacts are built with the devnet-only feature `devnet-fast-governance` (SetCode delay of
// 10 blocks instead of two days). Everything else is the code that would ship.
//
// 1. Runtime 122: a transfer; Utility does not exist yet.
// 2. Governance (2 of 3: Alice, Bob, Charlie) schedules set_code(125); Dave executes it.
// 3. Runtime 125: both nodes switch, finality and reward releases continue; MinimumPeriod is 1 s;
//    a batch pays two accounts; a batch cannot reach governance or Root; the release record keeps
//    the whole-set accounting (single validator here, so it is paid in full).
// 4. Governance schedules set_code(126), which is runtime 122's code; Dave executes it.
// 5. Runtime 126: Utility is gone again, transfers and reward releases continue.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, rmSync, openSync, readFileSync, existsSync } from 'node:fs';
import { ApiPromise, WsProvider } from '@polkadot/api';
import { Keyring } from '@polkadot/keyring';
import { u8aToHex } from '@polkadot/util';
import { blake2AsHex, cryptoWaitReady } from '@polkadot/util-crypto';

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
  if (!second.ok || !executed || executed.event.data[4].isErr) throw new Error(`${label} second approval: ${second.error ?? executed?.event.data[4].toString()}`);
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
info('GRANDPA authorities', (await api.query.grandpa.authorities()).length);

// 1. Runtime 122.
check('chain starts on runtime 122', (await spec(api)) === 122);
{
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check('122: transfer', r.ok, r.error ?? `#${r.height}`);
  check('122: no Utility pallet', api.tx.utility === undefined);
  check('122: MinimumPeriod is 3 s', api.consts.timestamp.minimumPeriod.toNumber() === 3000, api.consts.timestamp.minimumPeriod.toString());
  await checkRelayer('122', 0);
}

// 2. Upgrade to 125.
const upgradedAt = await upgrade(wasmNewPath, '122 -> 125');
await waitFor(async () => (await spec(api)) === 125 && (await spec(apiB)) === 125, 60, 'both nodes on 125');
check('both nodes run 125 after the upgrade', (await spec(api)) === 125 && (await spec(apiB)) === 125);
await waitFor(async () => (await finalized()) > upgradedAt + 2, 120, 'finality after the upgrade');
check('finality continues after the upgrade', (await finalized()) > upgradedAt + 2, `finalized #${await finalized()}, B best #${await best(apiB)}`);
await checkRelayer('125', upgradedAt);

// 3. Runtime 125. polkadot.js reloads metadata on the upgrade.
await waitFor(async () => api.tx.utility !== undefined, 30, 'Utility in the metadata');
{
  check('125: MinimumPeriod is 1 s', api.consts.timestamp.minimumPeriod.toNumber() === 1000, api.consts.timestamp.minimumPeriod.toString());
  const [e0, f0] = [await free(eve), await free(ferdie)];
  const batch = api.tx.utility.batchAll([
    api.tx.balances.transferKeepAlive(eve.address, 2n * 10n ** 12n),
    api.tx.balances.transferKeepAlive(ferdie.address, 3n * 10n ** 12n),
  ]);
  const r = await submit(api, batch, dave);
  check('125: batch_all pays two accounts in one transaction', r.ok && (await free(eve)) - e0 === 2n * 10n ** 12n && (await free(ferdie)) - f0 === 3n * 10n ** 12n, r.error ?? `#${r.height}`);
}
{
  const schedule = api.tx.mfcGovernance.setGovernanceAccount(dave.address, (await best()) + 1000);
  const f0 = await free(ferdie);
  const r = await submit(api, api.tx.utility.batchAll([api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), schedule]), dave);
  const failed = r.events?.find(({ event }) => api.events.system.ExtrinsicFailed.is(event));
  check('125: a batch with a governance call from a non-governance account fails as a whole',
    !r.ok && (await free(ferdie)) === f0, failed ? moduleError(api, failed.event.data[0]) : r.error);
  const p = await api.query.mfcGovernance.proposals.entries();
  const asRoot = await submit(api, api.tx.utility.dispatchAs({ system: 'Root' }, schedule), dave);
  const rootFailed = asRoot.events?.find(({ event }) => api.events.system.ExtrinsicFailed.is(event));
  check('125: dispatch_as Root from a signed account fails', !asRoot.ok, rootFailed ? moduleError(api, rootFailed.event.data[0]) : asRoot.error);
  check('125: no governance proposal was created', (await api.query.mfcGovernance.proposals.entries()).length === p.length);
}
{
  // Block timestamps may now follow their parent after 1 s; record what the devnet produced.
  const n = await best();
  const stamps = [];
  for (let h = Math.max(upgradedAt + 1, n - 40); h <= n; h++) {
    const hash = await api.rpc.chain.getBlockHash(h);
    stamps.push((await api.query.timestamp.now.at(hash)).toNumber());
  }
  const gaps = stamps.slice(1).map((t, i) => t - stamps[i]);
  info('125: block time gaps after the upgrade (ms)', `min ${Math.min(...gaps)}, max ${Math.max(...gaps)}, under 3000: ${gaps.filter((g) => g < 3000).length} of ${gaps.length}`);
  check('125: no block follows its parent by less than 1 s', gaps.every((g) => g >= 1000));
}
if (relayerBin) {
  await waitFor(async () => releasedAfter(upgradedAt + 5), 180, 'a release of a block built on 125');
  const row = await lastRelease(upgradedAt);
  const authorities = (await api.query.grandpa.authorities()).length;
  if (row) {
    const [target, rel] = row;
    info(`125: release of #${target}`, `signers ${rel.signers}, paid ${rel.paid}, credited ${rel.credited}, treasury ${rel.treasuryRemainder}`);
    check('125: a full-set release leaves no validator share for the Treasury', rel.signers.toNumber() < authorities || rel.treasuryRemainder.toBigInt() < 10n, `${rel.signers}/${authorities} signers`);
  } else check('125: a release of a block built on 125 exists', false);
}

// 4. Rollback to 126 = runtime 122's code.
const rolledAt = await upgrade(wasmRollbackPath, '125 -> 126 rollback');
await waitFor(async () => (await spec(api)) === 126 && (await spec(apiB)) === 126, 60, 'both nodes on 126');
check('both nodes run 126 after the rollback', (await spec(api)) === 126 && (await spec(apiB)) === 126);
await waitFor(async () => (await finalized()) > rolledAt + 2, 120, 'finality after the rollback');
check('finality continues after the rollback', (await finalized()) > rolledAt + 2, `finalized #${await finalized()}`);
await checkRelayer('126', rolledAt);

// 5. Runtime 126.
await waitFor(async () => api.tx.utility === undefined, 30, 'Utility to leave the metadata');
{
  check('126: Utility is gone again', api.tx.utility === undefined);
  check('126: MinimumPeriod is 3 s again', api.consts.timestamp.minimumPeriod.toNumber() === 3000);
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check('126: transfer', r.ok, r.error ?? `#${r.height}`);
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
