// Stage 11.3: runtime upgrade and rollback rehearsal for the PQC pallet, on the runtime 122 line
// that Main Net is moving to. Two nodes on `--dev`: A mines and votes, B only follows.
//
//   node pqc-devnet-upgrade.mjs NODE_122 RUNTIME_123_PQC RUNTIME_124_ROLLBACK MLDSA_SIGN WORKDIR [RELAYER OLD_RELAYER]
//
// With RELAYER, the reward relayer runs through the whole scenario and must finalize releases on
// every runtime. With OLD_RELAYER (a relayer without CheckPqcSignature support), that one is run
// briefly on runtime 123 and must fail.
//
// All three artifacts are built with the devnet-only feature `devnet-fast-governance` (SetCode
// delay of 10 blocks instead of two days). Everything else is the code that would ship.
//
// 1. Runtime 122: a legacy transfer; a transaction is signed now and submitted after the upgrade.
// 2. Governance (2 of 3: Alice, Bob, Charlie) schedules set_code(123); Dave executes it.
// 3. Runtime 123: both nodes switch; the pre-signed transaction is rejected; a client that does not
//    know CheckPqcSignature cannot submit; a client that registers it can; Eve binds a key and
//    sends a hybrid transaction; a legacy transaction from Eve is rejected.
// 4. Governance schedules set_code(124), which is runtime 122's code; Dave executes it.
// 3b. Recovery for a lost PQC key: request_unbind, cancel, finish after the delay.
// 5. Runtime 124 carries a cleanup migration: Eve's deposit comes back and the PqcKeys storage
//    is cleared. Eve's PQC protection is gone, as expected for a rollback.
import { spawn, spawnSync } from 'node:child_process';
import { mkdirSync, rmSync, openSync, readFileSync, existsSync } from 'node:fs';
import { ApiPromise, WsProvider } from '@polkadot/api';
import { Keyring } from '@polkadot/keyring';
import { u8aToHex } from '@polkadot/util';
import { blake2AsHex, cryptoWaitReady, xxhashAsHex } from '@polkadot/util-crypto';
import { connect } from './pqc-devnet-lib.mjs';

const [bin, wasm123Path, wasm124Path, signer, work, relayerBin, oldRelayerBin] = process.argv.slice(2);
// Spec versions of the three runtimes. The labels in the output keep the original names: "122" is
// the base, "123" the PQC runtime, "124" the rollback. On the runtime 125 line: 125, 126, 127.
const [BASE_SPEC, PQC_SPEC, ROLLBACK_SPEC] = (process.env.PQC_SPECS ?? '122,123,124').split(',').map(Number);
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

// A client that knows CheckPqcSignature. On a runtime without the extension the registration has no
// effect, so the same client works before and after the upgrade.
const PQC_CLIENT = {
  types: { PqcSignatureEnc: { _enum: { MlDsa65: 'Bytes' } } },
  signedExtensions: { CheckPqcSignature: { extrinsic: { pqcSignature: 'Option<PqcSignatureEnc>' }, payload: {} } },
};
await cryptoWaitReady();
await sleep(12000);
const api = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.A.rpc}`), noInitWarn: true, ...PQC_CLIENT });
const apiB = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.B.rpc}`), noInitWarn: true, ...PQC_CLIENT });
const keyring = new Keyring({ type: 'sr25519' });
const [alice, bob, charlie, dave, eve, ferdie] = ['Alice', 'Bob', 'Charlie', 'Dave', 'Eve', 'Ferdie'].map((n) => keyring.addFromUri(`//${n}`));
const spec = async (a) => (await a.rpc.state.getRuntimeVersion()).specVersion.toNumber();
const best = async (a = api) => (await a.rpc.chain.getHeader()).number.toNumber();
const finalized = async (a = api) => (await a.rpc.chain.getHeader(await a.rpc.chain.getFinalizedHead())).number.toNumber();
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
          resolve({ ok: !failed, height: h.number.toNumber(), index: r.txIndex, events: r.events, error: failed?.event.data[0].toString() });
        });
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
  await waitFor(async () => (await best()) >= executeAt, 1800, 'executeAt');
  const r = await submit(api, api.tx.mfcGovernance.execute(proposalId), dave);
  check(`${label}: Dave executes the proposal (permissionless)`, r.ok, r.ok ? `block #${r.height}` : r.error);
  return r.height;
}

await waitFor(async () => (await finalized()) >= 3, 900, 'initial finality');
// The reward relayer, signing as AliceStash so its nonces do not collide with Alice's governance calls.
const relayerLog = `${work}/relayer.log`;
const startRelayer = (path, log, extra = {}) => {
  const p = spawn(path, [], { env: { ...process.env, DEVNET_WS_URL: `ws://127.0.0.1:${NODES.A.rpc}`, MFC_RELAYER_QUEUE: `${work}/${log}.queue.json`, MFC_RELAYER_SEED: '//Alice//stash', ...extra },
    stdio: ['ignore', openSync(`${work}/${log}`, 'a'), openSync(`${work}/${log}`, 'a')] });
  procs.push(p);
  return p;
};
if (relayerBin) startRelayer(relayerBin, 'relayer.log');
const releasedAfter = (block) => existsSync(relayerLog) && [...readFileSync(relayerLog, 'utf8').matchAll(/validator_relay_finalized=true target=(\d+)/g)].some((m) => Number(m[1]) > block);
async function checkRelayer(label, block) {
  if (!relayerBin) return;
  const ok = await waitFor(async () => releasedAfter(block), 900, `a relayer release after #${block}`);
  const log = existsSync(relayerLog) ? readFileSync(relayerLog, 'utf8') : '';
  const unknown = /UnknownTransactionExtension|signed extension with the name CheckPqcSignature/.test(log);
  check(`${label}: the relayer finalizes reward releases for blocks after #${block}`, ok && !unknown, unknown ? 'UnknownTransactionExtension' : undefined);
}
/** moduleError name of a failed dispatch, for the runtime 128 checks. */
const errName = (a, data) => {
  try { if (data?.isModule) { const m = a.registry.findMetaError(data.asModule); return `${m.section}.${m.name}`; } } catch { /* fall through */ }
  return String(data);
};
async function governanceRefusal(call, label) {
  const others = (p) => governance.filter((x) => x !== p)
    .sort((x, y) => Buffer.compare(Buffer.from(x.publicKey), Buffer.from(y.publicKey))).map((x) => x.address);
  const maxWeight = { refTime: 200_000_000_000, proofSize: 6_000_000 };
  const first = await submit(api, api.tx.multisig.asMulti(2, others(alice), null, call, maxWeight), alice);
  if (!first.ok) return `first approval: ${first.error}`;
  const second = await submit(api, api.tx.multisig.asMulti(2, others(bob), { height: first.height, index: first.index }, call, maxWeight), bob);
  const executed = second.events?.find(({ event }) => api.events.multisig.MultisigExecuted.is(event));
  if (!executed) return `not executed: ${second.error}`;
  return executed.event.data[4].isErr ? errName(api, executed.event.data[4].asErr) : 'ok';
}
/**
 * Runtime 128 features (R128_CHECKS=1): Freeland v1, proven-finality mark, emergency and duplicate refusals.
 * 128 checks the forced delay (MinForcedDelay = 10) before the stall, so the refusal while finality runs needs a
 * delay of 10, and a delay of 9 must be refused for being too short.
 */
async function check128(label, after) {
  if (process.env.R128_CHECKS !== '1') return;
  const versionKey = xxhashAsHex('FreelandRecords', 128) + xxhashAsHex(':__STORAGE_VERSION__:', 128).slice(2);
  const version = (await api.rpc.state.getStorage(versionKey)).toString();
  check(`${label}: Freeland storage version 1`, version === '0x0100', version);
  const rewardsKey = xxhashAsHex('MfcRewards', 128) + xxhashAsHex(':__STORAGE_VERSION__:', 128).slice(2);
  info(`${label}: MfcRewards storage version`, (await api.rpc.state.getStorage(rewardsKey)).toString());
  const mark = await api.query.mfcRewards.latestProvenFinalized();
  check(`${label}: the proven-finality mark is set`, mark.isSome, mark.toString());
  if (relayerBin && after !== undefined) {
    await waitFor(async () => releasedAfter(after + 3) && (await api.query.mfcRewards.latestProvenFinalized()).unwrapOr(0).toNumber() > after, 900, 'the mark to pass the upgrade');
    const m = (await api.query.mfcRewards.latestProvenFinalized()).unwrap().toNumber();
    check(`${label}: the mark follows the releases`, m > after, `#${m}`);
  }
  check(`${label}: GRANDPA set id is still 0`, (await api.query.grandpa.currentSetId()).toNumber() === 0);
  const authority = (await api.query.grandpa.authorities())[0];
  const fin = await finalized();
  const short = await governanceRefusal(api.tx.mfcGovernance.emergencyRotateGrandpa([[authority[0], 1]], 9, fin, (await best()) + 25), 'short delay');
  check(`${label}: emergency recovery with a forced delay of 9 blocks is refused`, /ForcedDelayTooShort/.test(short), short);
  const e = await governanceRefusal(api.tx.mfcGovernance.emergencyRotateGrandpa([[authority[0], 1]], 10, fin, (await best()) + 25), 'emergency');
  check(`${label}: emergency recovery is refused while finality runs`, /FinalityNotStalled/.test(e), e);
  const dup = await governanceRefusal(api.tx.mfcGovernance.rotateGrandpa([[authority[0], 1], [authority[0], 1]], 5, null, (await best()) + 20), 'duplicate');
  check(`${label}: a rotation with a duplicate key is refused`, /DuplicateAuthority/.test(dup), dup);
  check(`${label}: no governance proposal was stored`, (await api.query.mfcGovernance.proposals.entries()).length === 0);
}
console.log(`network up: spec ${await spec(api)}, best #${await best()}, finalized #${await finalized()}`);

// 1. Runtime 122.
check('chain starts on runtime 122', (await spec(api)) === BASE_SPEC, `spec ${await spec(api)}`);
{
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check('122: legacy transfer', r.ok, r.error ?? `#${r.height}`);
  await checkRelayer('122', 0);
  await check128('122');
  const f = await submit(api, api.tx.balances.transferKeepAlive(eve.address, 10n * 10n ** 12n), dave);
  if (!f.ok) throw new Error(`funding Eve: ${f.error}`);
}
const presigned = await api.tx.system.remark('signed on 122').signAsync(ferdie, { nonce: (await api.rpc.system.accountNextIndex(ferdie.address)).toNumber() });

// 2. Upgrade to 123.
const upgradedAt = await upgrade(wasm123Path, '122 -> 123');
await waitFor(async () => (await spec(api)) === PQC_SPEC && (await spec(apiB)) === PQC_SPEC, 600, 'both nodes on 123');
check('both nodes run 123 after the upgrade', (await spec(api)) === PQC_SPEC && (await spec(apiB)) === PQC_SPEC);
await waitFor(async () => (await finalized()) > upgradedAt + 2, 900, 'finality after the upgrade');
check('finality continues after the upgrade', (await finalized()) > upgradedAt + 2, `finalized #${await finalized()}, B best #${await best(apiB)}`);
await checkRelayer('123', upgradedAt);
await check128('123', upgradedAt);
if (oldRelayerBin) {
  const old = startRelayer(oldRelayerBin, 'old-relayer.log');
  await waitFor(async () => /signed extension with the name CheckPqcSignature|UnknownTransactionExtension/.test(readFileSync(`${work}/old-relayer.log`, 'utf8')), 60, 'the old relayer to fail');
  const log = readFileSync(`${work}/old-relayer.log`, 'utf8');
  const m = log.match(/(signed extension with the name CheckPqcSignature|UnknownTransactionExtension)[^\n]{0,40}/);
  check('123: a relayer without CheckPqcSignature support cannot submit', !!m, m?.[0] ?? log.split('\n').filter(Boolean).pop()?.slice(0, 100));
  old.kill('SIGINT');
}
let pqcTxVersion;
{
  const prefix = xxhashAsHex('PqcKeys', 128) + xxhashAsHex(':__STORAGE_VERSION__:', 128).slice(2);
  info('PqcKeys on-chain storage version after the upgrade', (await api.rpc.state.getStorage(prefix))?.toHex() ?? 'none');
  pqcTxVersion = (await api.rpc.state.getRuntimeVersion()).transactionVersion.toNumber();
  info('transaction version', pqcTxVersion);
}

// 3. Runtime 123.
{
  let error = null;
  try { await api.rpc.author.submitExtrinsic(presigned); } catch (e) { error = String(e.message ?? e); }
  check('123: a transaction signed on 122 is rejected', error !== null, error?.slice(0, 80));
}
{
  const naive = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.A.rpc}`), noInitWarn: true });
  const r = await submit(naive, naive.tx.system.remark('client without the extension'), dave);
  check('123: a client that does not register CheckPqcSignature cannot submit', !r.ok, r.error?.slice(0, 80));
  await naive.disconnect();
}
{
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check('123: a client that registers it sends a legacy transfer', r.ok, r.error ?? `#${r.height}`);
}
const SEED_EVE = '55'.repeat(32);
const d = await connect(`ws://127.0.0.1:${NODES.A.rpc}`, signer);
{
  // A runtime upgrade that adds the pallet starts with binding closed (spec 11.3, section 9):
  // the format change comes first, and governance opens binding as a separate step.
  check('123: binding is closed right after the upgrade', (await api.query.pqcKeys.bindingClosed()).isTrue);
  const n = await d.nonceOf(eve);
  await d.send(d.extrinsic(eve, d.bindCall(eve, SEED_EVE), n, null));
  await waitFor(async () => (await d.nonceOf(eve)) > n, 600, 'the early bind to be processed');
  check('123: a bind before governance opens binding fails', (await api.query.pqcKeys.pqcKeys(eve.address)).isNone);
  await governanceCall(api.tx.pqcKeys.setBindingClosed(false), 'open bindings');
  check('123: governance opens binding', (await api.query.pqcKeys.bindingClosed()).isFalse);
}
{
  const n0 = await d.nonceOf(eve);
  const bind = d.extrinsic(eve, d.bindCall(eve, SEED_EVE), n0, null);
  await d.send(bind);
  // Spec 1.1 (H01): a hybrid transaction is valid only once the binding is in a block.
  const bindInc = await d.waitIncluded(bind, 600);
  check('123: Eve\'s bind is included', !!bindInc, bindInc ? `#${bindInc.number}` : 'not included');
  const hy = d.hybrid(eve, SEED_EVE, d.remark('hybrid on 123'), n0 + 1);
  const r = await d.send(hy);
  const inc = await d.waitIncluded(hy, 600);
  check('123: Eve binds a key and her hybrid tx is included', r.ok && !!inc, inc ? `#${inc.number}` : r.error);
  const legacy = await d.send(d.extrinsic(eve, d.remark('legacy from a hybrid account'), await d.nonceOf(eve), null));
  check('123: a legacy tx from Eve is rejected', !legacy.ok, legacy.error?.slice(0, 60));
}
{
  // Emergency switch: governance closes new bindings at once, without a runtime upgrade.
  await governanceCall(api.tx.pqcKeys.setBindingClosed(true), 'close bindings');
  check('123: governance closes new bindings directly, without a delay', (await api.query.pqcKeys.bindingClosed()).isTrue);
  const n = await d.nonceOf(ferdie);
  const r = await d.send(d.extrinsic(ferdie, d.bindCall(ferdie, '66'.repeat(32)), n, null));
  await waitFor(async () => (await d.nonceOf(ferdie)) > n, 600, 'the closed bind to be processed');
  const bound = (await api.query.pqcKeys.pqcKeys(ferdie.address)).isSome;
  check('123: a new binding fails while closed', !bound, r.ok ? `submitted, bound: ${bound}` : r.error?.slice(0, 60));
  await governanceCall(api.tx.pqcKeys.setBindingClosed(false), 'reopen bindings');
  check('123: governance reopens bindings', (await api.query.pqcKeys.bindingClosed()).isFalse);
}
{
  // Recovery for a lost PQC key: Ferdie binds, then "loses" the key. request_unbind and
  // finish_unbind need only Sr25519; the delay is 20 blocks in this devnet build (30 days on a
  // real network). The owner can stop a request with the PQC key.
  const SEED_F = '77'.repeat(32);
  const f = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n * 10n ** 12n), dave);
  if (!f.ok) throw new Error(`funding Ferdie: ${f.error}`);
  const call = (name) => d.api.tx.pqcKeys[name]().method.toU8a();
  const pending = async () => (await api.query.pqcKeys.pendingUnbind(ferdie.address)).unwrapOr(null)?.toNumber() ?? null;
  const bound = async () => (await api.query.pqcKeys.pqcKeys(ferdie.address)).isSome;
  const legacy = async (xt) => { const r = await d.send(xt); return r.ok ? !!(await d.waitIncluded(xt, 600)) : r.error; };
  let n = await d.nonceOf(ferdie);
  check('123 recovery: Ferdie binds a key', (await legacy(d.extrinsic(ferdie, d.bindCall(ferdie, SEED_F), n++, null))) === true && (await bound()));

  const account = async () => (await api.query.system.account(ferdie.address)).data;
  const free0 = (await account()).free.toBigInt();
  const r1 = await legacy(d.extrinsic(ferdie, call('requestUnbind'), n++, null));
  const at = await pending();
  check('123 recovery: request_unbind with Sr25519 alone is included', r1 === true && at !== null, `executable at #${at}`);
  // Spec 1.1 (C01): the valid recovery call is feeless, and nothing else classical is valid.
  const free1 = (await account()).free.toBigInt();
  check('123 recovery: the request cost the account nothing', free1 === free0, `free ${free0} -> ${free1}`);
  const again = await d.send(d.extrinsic(ferdie, call('requestUnbind'), n, null));
  check('123 recovery: a second request while one is pending is rejected', !again.ok, again.error?.slice(0, 60));
  const remark = await d.send(d.extrinsic(ferdie, d.remark('legacy while pending'), n, null));
  check('123 recovery: other Sr25519-only transactions are still rejected', !remark.ok, remark.error?.slice(0, 60));
  const wrapped = d.api.tx.multisig.asMultiThreshold1([dave.address], d.api.tx.pqcKeys.requestUnbind()).method.toU8a();
  const w = await d.send(d.extrinsic(ferdie, wrapped, n, null));
  check('123 recovery: a wrapped request (multisig) needs the PQC signature', !w.ok, w.error?.slice(0, 60));
  const early = await d.send(d.extrinsic(ferdie, call('finishUnbind'), n, null));
  check('123 recovery: finish_unbind before the delay is rejected and leaves the key bound',
    !early.ok && (await bound()) && (await pending()) === at, early.error?.slice(0, 60));

  const c = await d.send(d.hybrid(ferdie, SEED_F, call('cancelUnbind'), n++));
  await waitFor(async () => (await pending()) === null, 600, 'the cancel');
  const cancelledAt = await best();
  check('123 recovery: the owner cancels with the PQC key', c.ok && (await pending()) === null && (await bound()), c.error?.slice(0, 60));
  const cooldown = await d.send(d.extrinsic(ferdie, call('requestUnbind'), n, null));
  check('123 recovery: a new request right after the cancel is rejected (cooldown)', !cooldown.ok, cooldown.error?.slice(0, 60));
  // Devnet cooldown: 10 blocks after the cancel.
  await waitFor(async () => (await best()) >= cancelledAt + 11, 1800, 'the cooldown');

  const before = await account();
  const r2 = await legacy(d.extrinsic(ferdie, call('requestUnbind'), n++, null));
  const at2 = await pending();
  check('123 recovery: after the cooldown a new request is included', r2 === true && at2 !== null, `executable at #${at2}`);
  await waitFor(async () => (await best()) >= at2, 1800, 'the unbind delay');
  const fin = await legacy(d.extrinsic(ferdie, call('finishUnbind'), n++, null));
  const after = await account();
  const reserved = before.reserved.toBigInt();
  check('123 recovery: after the delay finish_unbind removes the key and releases the deposit',
    fin === true && !(await bound()) && (await pending()) === null && after.reserved.toBigInt() < reserved,
    `reserved ${reserved} -> ${after.reserved}`);
  check('123 recovery: request and finish were free: the balance grew by exactly the deposit',
    after.free.toBigInt() - before.free.toBigInt() === reserved - after.reserved.toBigInt(),
    `free ${before.free} -> ${after.free}`);
  const back = await legacy(d.extrinsic(ferdie, d.remark('legacy again'), n++, null));
  check('123 recovery: Ferdie is legacy again', back === true);
}
const eveBefore = (await api.query.system.account(eve.address)).data;
info('Eve on 123', `free ${eveBefore.free}, reserved ${eveBefore.reserved}`);
await d.api.disconnect();

// 4. Rollback to 124 = runtime 122's code.
const rolledAt = await upgrade(wasm124Path, '123 -> 124 rollback');
await waitFor(async () => (await spec(api)) === ROLLBACK_SPEC && (await spec(apiB)) === ROLLBACK_SPEC, 600, 'both nodes on 124');
check('both nodes run 124 after the rollback', (await spec(api)) === ROLLBACK_SPEC && (await spec(apiB)) === ROLLBACK_SPEC);
{
  // Gap 17: the rollback changes the transaction format back, so its transaction version must be
  // higher than the PQC runtime's; ROLLBACK_TX pins the exact value of a release line.
  const tv = (await api.rpc.state.getRuntimeVersion()).transactionVersion.toNumber();
  const expected = process.env.ROLLBACK_TX ? Number(process.env.ROLLBACK_TX) : null;
  check('124: the transaction version is above the PQC runtime\'s', tv > pqcTxVersion && (expected === null || tv === expected),
    `${pqcTxVersion} -> ${tv}${expected === null ? '' : ` (expected ${expected})`}`);
}
await waitFor(async () => (await finalized()) > rolledAt + 2, 900, 'finality after the rollback');
check('finality continues after the rollback', (await finalized()) > rolledAt + 2, `finalized #${await finalized()}`);
await checkRelayer('124', rolledAt);
await check128('124', rolledAt);

// 5. Runtime 124, with the cleanup migration.
{
  const plain = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.A.rpc}`), noInitWarn: true });
  const r = await submit(plain, plain.tx.system.remark('legacy from Eve after the rollback'), eve);
  check('124: a client without the extension works again', r.ok, r.error ?? `#${r.height}`);
  info('124: Eve can send Sr25519-only transactions again: her PQC protection is gone', r.ok ? 'yes' : 'no');
  // The rollback runtime carries pqc_cleanup::ClearPqcKeys: deposits released, storage cleared.
  const acc = (await plain.query.system.account(eve.address)).data;
  check('124: Eve\'s binding deposit is released', acc.reserved.isZero() && acc.free.toBigInt() > eveBefore.free.toBigInt(),
    `free ${eveBefore.free} -> ${acc.free}, reserved ${eveBefore.reserved} -> ${acc.reserved}`);
  const holdsKey = plain.query.balances.holds.key(eve.address);
  const rawHolds = (await plain.rpc.state.getStorage(holdsKey))?.toHex();
  check('124: Eve has no undecodable hold left', !rawHolds || rawHolds === '0x', rawHolds ?? 'none');
  const keys = await plain.rpc.state.getKeysPaged(xxhashAsHex('PqcKeys', 128), 100);
  check('124: no PqcKeys storage is left', keys.length === 0, `${keys.length} keys`);
  const consumers = (await plain.query.system.account(eve.address)).consumers.toNumber();
  info('124: Eve\'s consumer references', consumers);
  const t = await submit(plain, plain.tx.balances.transferKeepAlive(ferdie.address, eveBefore.free.toBigInt() / 2n), eve);
  info('124: Eve transfers half of her free balance', t.ok ? `ok #${t.height}` : t.error);
  await plain.disconnect();
}

const ok = results.every(Boolean);
console.log(ok ? 'UPGRADE_OK' : 'UPGRADE_FAILED');
await api.disconnect(); await apiB.disconnect();
for (const p of procs) p.kill('SIGINT');
await sleep(3000);
process.exit(ok ? 0 : 1);
