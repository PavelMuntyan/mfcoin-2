// Port of the 126 rehearsal (pqc-devnet-halt.mjs on pqc-on-125-v12) to the runtime 128 line: 128 -> 129 -> 130.
// Condition of the second reviewer before the Testnet 2 vote (section 5 of PQC-DELTA-129): recover a halted chain after
// runtime 129 without governance, with a codeSubstitutes entry in the chain spec, then leave the substitute
// through a regular governance upgrade to 130. Two nodes on the dev chain: A mines and votes, B only follows.
//
//   node r129-devnet-halt.mjs NODE RUNTIME_129 RUNTIME_130 SUBSTITUTE_129 WORKDIR PLAIN_128 [RELAYER]
//
// Substrate applies a substitute only while the on-chain spec_version equals the substitute's own
// spec_version (sc-service WasmSubstitutes is keyed by spec_version). SUBSTITUTE_129 is therefore runtime
// 128's code built with spec_version 129, not the 128 artifact itself; the script also checks that the
// plain 128 code would not have been used.
//
// 1. Runtime 128, governance upgrade to 129 (devnet-fast-governance: 10-block delay).
// 2. "Halt": the nodes stop at different heights (B first, A two or more blocks later). Their databases are copied
//    before any change.
// 3. Restart with codeSubstitutes {K: SUBSTITUTE_129}, K = the HIGHEST best block over all nodes at the halt.
//    K is read from the databases of the STOPPED nodes (each copy is opened offline, without mining or peers), never
//    over RPC before the stop: a node can still import a block while it shuts down. In CI run 52333906224 node A did
//    so (#119 after an RPC answer of #118): #119 was a 129 block above K = 118, node B executed it with the
//    substitute, refused it, and could not follow A.
//    sc-service executes a block with the code chosen for its PARENT's state (Client::execute_block at the parent
//    hash) and the substitute matches when that state's number is >= K, so blocks up to K stay on 129 and block
//    K + 1, the first block after the halt, is built and imported with the substitute: the recovery does not need
//    129 to produce one more block (review of 2026-12-16; the earlier K = best + 1 left block best + 1 to 129).
//    The script reads the runtime version at K - 1 and at K to show which code is chosen. Blocks and finality
//    continue, the executed runtime is the substitute (no PqcKeys pallet in its metadata) while the
//    on-chain :code is still 129, and a legacy transfer goes through.
// 4. Governance schedules set_code(130) on the substitute; after it the substitute no longer matches.
// 5. Restart without the substitute: the chain continues on 130. Removing it is only safe on nodes that
//    already passed the substituted range.
// 6. A new node C syncs from genesis with the substitute spec and reaches the same block hashes; that is why
//    the substitute stays in the published spec for good. Node D does the same without the substitute; its
//    result is recorded for information (blocks of the substituted range were executed by 128's code).
// After 130 on this path no PqcKeys storage is left.
// With RELAYER (the build that will run on the network) reward releases must be finalized on 128, 129, the
// substitute and 130. A client connected before the halt, and a transaction it signed, are followed over the switch.
import { spawn, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, openSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { ApiPromise, WsProvider } from '@polkadot/api';
import { Keyring } from '@polkadot/keyring';
import { u8aToHex } from '@polkadot/util';
import { blake2AsHex, cryptoWaitReady, xxhashAsHex } from '@polkadot/util-crypto';

const [bin, wasm129Path, wasm130Path, substitutePath, work, plain128Path, relayerBin] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });

const NODES = { A: { rpc: 9981, p2p: 30581 }, B: { rpc: 9982, p2p: 30582 }, C: { rpc: 9983, p2p: 30583 }, D: { rpc: 9984, p2p: 30584 }, E: { rpc: 9985, p2p: 30585 } };
for (const [name, n] of Object.entries(NODES)) {
  n.nodeKey = `${work}/${name}.key`;
  spawnSync(bin, ['key', 'generate-node-key', '--file', n.nodeKey]);
  const out = spawnSync(bin, ['key', 'inspect-node-key', '--file', n.nodeKey]);
  n.peerId = (out.stdout.toString() + out.stderr.toString()).match(/12D3Koo\w+/)[0];
}
const common = (name) => ['--base-path', `${work}/${name}`, '--node-key-file', NODES[name].nodeKey, '--port', String(NODES[name].p2p),
  '--rpc-port', String(NODES[name].rpc), '--rpc-methods', 'unsafe', '--no-prometheus', '--no-mdns', '--state-pruning', 'archive'];
let procs = {};
function startNodes(chain) {
  const env = { ...process.env, MFCOIN_GRANDPA_JUSTIFICATION_PERIOD: '1' };
  const log = (name) => openSync(`${work}/${name}.log`, 'a');
  const a = chain === 'dev' ? ['--dev'] : ['--chain', chain, '--alice', '--validator', '--force-authoring', '--rpc-cors', 'all'];
  procs.A = spawn(bin, [...common('A'), ...a], { env, stdio: ['ignore', log('A'), log('A')] });
  procs.B = spawn(bin, [...common('B'), '--chain', chain, '--disable-pow-mining', '--reserved-only',
    '--reserved-nodes', `/ip4/127.0.0.1/tcp/${NODES.A.p2p}/p2p/${NODES.A.peerId}`], { env, stdio: ['ignore', log('B'), log('B')] });
}
// A follower that syncs from A only (no mining, no authoring) on its own fresh database.
function startFollower(name, chain) {
  const env = { ...process.env, MFCOIN_GRANDPA_JUSTIFICATION_PERIOD: '1' };
  const log = openSync(`${work}/${name}.log`, 'a');
  procs[name] = spawn(bin, [...common(name), '--chain', chain, '--disable-pow-mining', '--reserved-only',
    '--reserved-nodes', `/ip4/127.0.0.1/tcp/${NODES.A.p2p}/p2p/${NODES.A.peerId}`], { env, stdio: ['ignore', log, log] });
}
async function connectTo(name) {
  for (let i = 0; i < 60; i++) {
    try { return await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES[name].rpc}`, 1000), noInitWarn: true, throwOnConnect: true }); } catch { await sleep(2000); }
  }
  throw new Error(`node ${name} did not start`);
}
// A miner on its own copy of A's database (used for the throwaway negative check 3a).
function startCopyMiner(name, chain) {
  const env = { ...process.env, MFCOIN_GRANDPA_JUSTIFICATION_PERIOD: '1' };
  const log = openSync(`${work}/${name}.log`, 'a');
  procs[name] = spawn(bin, [...common(name), '--chain', chain, '--alice', '--validator', '--force-authoring'], { env, stdio: ['ignore', log, log] });
}
// The relayer signs as AliceStash, so its nonces do not collide with Alice's governance calls. It follows runtime
// upgrades by itself, but the substitute keeps spec 129 with another transaction_version, so it is restarted there.
let relayer = null;
const relayerLog = `${work}/relayer.log`;
function startRelayer() {
  if (!relayerBin) return;
  const log = openSync(relayerLog, 'a');
  relayer = spawn(relayerBin, [], { env: { ...process.env, DEVNET_WS_URL: `ws://127.0.0.1:${NODES.A.rpc}`, MFC_RELAYER_QUEUE: `${work}/relayer.queue.json`, MFC_RELAYER_SEED: '//Alice//stash' }, stdio: ['ignore', log, log] });
}
async function stopRelayer() {
  if (!relayer) return;
  const gone = new Promise((r) => (relayer.exitCode !== null || relayer.signalCode !== null ? r() : relayer.once('exit', r)));
  relayer.kill('SIGKILL');
  await gone;
  relayer = null;
}
async function checkRelayer(label, block) {
  if (!relayerBin) return;
  const released = () => existsSync(relayerLog) && [...readFileSync(relayerLog, 'utf8').matchAll(/validator_relay_finalized=true target=(\d+)/g)].some((m) => Number(m[1]) > block);
  const ok = await waitFor(async () => released(), 900, `a relayer release after #${block}`);
  check(`${label}: the relayer finalizes reward releases for blocks after #${block}`, ok);
}
// Best and finalized block in a stopped node's database, read from a throwaway copy that has no peers and no miner.
async function stoppedHeights(name) {
  cpSync(`${work}/${name}.preserved`, `${work}/E`, { recursive: true });
  const log = openSync(`${work}/E.log`, 'a');
  procs.E = spawn(bin, [...common('E'), '--chain', 'dev', '--disable-pow-mining', '--reserved-only', '--in-peers', '0', '--out-peers', '0'], { stdio: ['ignore', log, log] });
  const apiE = await connectTo('E');
  const header = await apiE.rpc.chain.getHeader();
  const finalizedHash = await apiE.rpc.chain.getFinalizedHead();
  const heights = { best: header.number.toNumber(), hash: header.hash.toHex(), finalized: (await apiE.rpc.chain.getHeader(finalizedHash)).number.toNumber(), finalizedHash: finalizedHash.toHex() };
  await apiE.disconnect().catch(() => {});
  await stopNodes();
  rmSync(`${work}/E`, { recursive: true, force: true });
  return heights;
}
async function stopNodes() {
  const exits = Object.values(procs).map((p) => new Promise((r) => (p.exitCode !== null ? r() : p.once('exit', r))));
  for (const p of Object.values(procs)) p.kill('SIGINT');
  await Promise.race([Promise.all(exits), sleep(60000)]);
  for (const p of Object.values(procs)) if (p.exitCode === null) p.kill('SIGKILL');
  procs = {};
}

const results = [];
const check = (label, pass, detail) => { results.push(pass); console.log(`${pass ? 'PASS' : 'FAIL'} ${label}${detail !== undefined ? `: ${detail}` : ''}`); };
const info = (label, detail) => console.log(`INFO ${label}: ${detail}`);

await cryptoWaitReady();
const keyring = new Keyring({ type: 'sr25519' });
const [alice, bob, charlie, dave, ferdie] = ['Alice', 'Bob', 'Charlie', 'Dave', 'Ferdie'].map((n) => keyring.addFromUri(`//${n}`));
let api, apiB;
async function connectAll() {
  for (let i = 0; i < 60; i++) {
    try {
      api = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.A.rpc}`, 1000), noInitWarn: true, throwOnConnect: true });
      apiB = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.B.rpc}`, 1000), noInitWarn: true, throwOnConnect: true });
      return;
    } catch { await sleep(2000); }
  }
  throw new Error('nodes did not start');
}
async function disconnectAll() { await api?.disconnect().catch(() => {}); await apiB?.disconnect().catch(() => {}); }
const spec = async (a = api) => (await a.rpc.state.getRuntimeVersion()).specVersion.toNumber();
const best = async (a = api) => (await a.rpc.chain.getHeader()).number.toNumber();
const finalized = async (a = api) => (await a.rpc.chain.getHeader(await a.rpc.chain.getFinalizedHead())).number.toNumber();
const storedHex = async (pallet, item) => (await api.rpc.state.getStorage(xxhashAsHex(pallet, 128) + xxhashAsHex(item, 128).slice(2)))?.toString() || 'none';
async function storageState(label) {
  const mark = await storedHex('MfcRewards', 'LatestProvenFinalized');
  const s = { block: await best(), freeland: await storedHex('FreelandRecords', ':__STORAGE_VERSION__:'), rewards: await storedHex('MfcRewards', ':__STORAGE_VERSION__:'),
    mark: mark === 'none' ? null : Buffer.from(mark.slice(2), 'hex').readUInt32LE(0) };
  info(`storage ${label}`, JSON.stringify(s));
  return s;
}
function checkStorage(label, before, after) {
  check(`${label}: storage versions 1 and the proven-finality mark did not go back`,
    after.freeland === '0x0100' && after.rewards === '0x0100' && (!relayerBin || (after.mark !== null && after.mark >= (before.mark ?? 0))),
    `Freeland ${after.freeland}, rewards ${after.rewards}, mark #${before.mark} -> #${after.mark}`);
}
const onChainCodeHash = async () => blake2AsHex((await api.rpc.state.getStorage(':code')).toU8a(true));
const hasPqcPallet = async (a = api) => (await a.rpc.state.getMetadata()).asLatest.pallets.some((p) => p.name.toString() === 'PqcKeys');
async function waitFor(fn, seconds, what) {
  for (let i = 0; i < seconds; i++) { try { if (await fn()) return true; } catch {} await sleep(1000); }
  console.log(`     (timed out waiting for ${what})`);
  return false;
}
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
  return { first: first.height, second: second.height };
}
async function upgrade(wasmPath, label) {
  const code = readFileSync(wasmPath);
  // Early dev blocks come fast (low starting difficulty), so leave room for the two multisig approvals.
  const computedAt = await best();
  const executeAt = computedAt + 10 + 40;
  const call = api.tx.mfcGovernance.setCode(u8aToHex(code), executeAt);
  const proposalId = blake2AsHex(call.method.toU8a().slice(1));
  const approvals = await governanceCall(call, `schedule ${label}`);
  check(`${label}: the approvals left room for the SetCode delay`, executeAt - approvals.second >= 10,
    `computed at #${computedAt}, approvals at #${approvals.first} and #${approvals.second}, execute at #${executeAt}, spare ${executeAt - approvals.second - 10} blocks`);
  check(`${label}: governance scheduled set_code`, (await api.query.mfcGovernance.proposals(proposalId)).isSome, `execute at #${executeAt}, ${code.length} bytes`);
  await waitFor(async () => (await best()) >= executeAt, 1800, 'executeAt');
  const r = await submit(api, api.tx.mfcGovernance.execute(proposalId), dave);
  check(`${label}: Dave executes the proposal`, r.ok, r.ok ? `block #${r.height}` : r.error);
  return r.height;
}
async function chainMoves(label, from) {
  const moved = await waitFor(async () => (await best()) >= from + 10 && (await finalized()) >= from + 5 && (await best(apiB)) >= from + 5, 1200, `${label}: blocks and finality`);
  check(`${label}: blocks are produced and finalized again`, moved, `best #${await best()}, finalized #${await finalized()}, B best #${await best(apiB)}`);
  return moved;
}

// Versions of the artifacts, read by the node itself (sc-executor) through a throwaway chain spec check below.
const code129 = readFileSync(wasm129Path);
const code130 = readFileSync(wasm130Path);
const substitute = readFileSync(substitutePath);

// 1. Runtime 128 -> 129.
startNodes('dev');
await connectAll();
await waitFor(async () => (await finalized()) >= 20, 1800, 'initial finality');
const genesis = (await api.rpc.chain.getBlockHash(0)).toHex();
const code128Hash = await onChainCodeHash();
check('chain starts on runtime 128', (await spec()) === 128, `spec ${await spec()}, genesis ${genesis.slice(0, 10)}…`);
startRelayer();
await checkRelayer('128', 0);
const storage128 = await storageState('on 128');
const at129 = await upgrade(wasm129Path, '128 -> 129');
await waitFor(async () => (await spec()) === 129 && (await spec(apiB)) === 129, 600, 'both nodes on 129');
await waitFor(async () => (await finalized()) > at129 + 2, 900, 'finality on 129');
check('both nodes run 129 and finalize', (await spec()) === 129 && (await spec(apiB)) === 129 && (await finalized()) > at129 + 2, `finalized #${await finalized()}`);
check('on-chain :code is the 129 candidate', (await onChainCodeHash()) === blake2AsHex(code129), (await onChainCodeHash()).slice(0, 18));
check('129 has the PqcKeys pallet; binding closed', (await hasPqcPallet()) && (await api.query.pqcKeys.bindingClosed()).isTrue);

await checkRelayer('129', at129);
const storage129 = await storageState('on 129');
checkStorage('129', storage128, storage129);
// A wallet-like client that connects on 129 and stays open over the halt, and a transaction it signs before it.
const PQC_CLIENT = {
  types: { PqcSignatureEnc: { _enum: { MlDsa65: 'Bytes' } } },
  signedExtensions: { CheckPqcSignature: { extrinsic: { pqcSignature: 'Option<PqcSignatureEnc>' }, payload: {} } },
};
const early = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${NODES.A.rpc}`, 1000), noInitWarn: true, ...PQC_CLIENT });
check('a client connected before the halt has transaction_version 2 in its cache', early.runtimeVersion.transactionVersion.toNumber() === 2 && early.runtimeVersion.specVersion.toNumber() === 129);
const earlyNonce = (await api.rpc.system.accountNextIndex(dave.address)).toNumber();
const earlyTx = (await early.tx.system.remark('signed on 129 before the halt').signAsync(dave, { nonce: earlyNonce, era: 0 })).toHex();

const pqcKeysLeft = async (a = api) => (await a.rpc.state.getKeysPaged(xxhashAsHex('PqcKeys', 128), 10)).length;
{
  // Without this the "nothing left after the rollback" checks could pass on a chain that never had the storage.
  const before = await pqcKeysLeft();
  check('PqcKeys storage exists on 129, so the cleanup below has something to remove', before > 0, `${before} keys`);
}

// 2. Halt at different heights and preserve state: B stops first, A only after two more blocks.
const bBest = await best(apiB);
await apiB.disconnect().catch(() => {});
procs.B.kill('SIGINT');
await new Promise((r) => (procs.B.exitCode !== null ? r() : procs.B.once('exit', r)));
delete procs.B;
await waitFor(async () => (await best()) >= bBest + 2, 600, 'A two blocks ahead of B');
await stopRelayer();
const rpcBest = { A: await best(), B: bBest };
await disconnectAll();
await stopNodes();
cpSync(`${work}/A`, `${work}/A.preserved`, { recursive: true });
cpSync(`${work}/B`, `${work}/B.preserved`, { recursive: true });
check('step 2: databases copied before any change', existsSync(`${work}/A.preserved/chains`) && existsSync(`${work}/B.preserved/chains`));
const stopped = { A: await stoppedHeights('A'), B: await stoppedHeights('B') };
for (const name of ['A', 'B']) {
  const h = stopped[name];
  info(`halt ${name}`, `best #${h.best} ${h.hash} in the stopped database (RPC before the stop: #${rpcBest[name]}), finalized #${h.finalized} ${h.finalizedHash.slice(0, 10)}…`);
}
check('step 2: the stopped databases are not behind the last RPC answers', stopped.A.best >= rpcBest.A && stopped.B.best >= rpcBest.B);
check('step 2: the nodes stopped at different heights, A higher', stopped.A.best > stopped.B.best, `A #${stopped.A.best}, B #${stopped.B.best}`);
const { best: haltBest, hash: haltBestHash } = stopped.A;

// 3. Chain spec with the substitute, keyed by the highest best block over all nodes.
const build = spawnSync(bin, ['build-spec', '--chain', 'dev', '--raw', '--disable-default-bootnode'], { maxBuffer: 1 << 30 });
const chainSpec = JSON.parse(build.stdout.toString());
const plainSpecPath = `${work}/spec-plain.json`;
writeFileSync(plainSpecPath, JSON.stringify(chainSpec));
const substituteKey = Math.max(stopped.A.best, stopped.B.best);
chainSpec.codeSubstitutes = { [String(substituteKey)]: u8aToHex(substitute) };
const substituteSpecPath = `${work}/spec-substitute.json`;
writeFileSync(substituteSpecPath, JSON.stringify(chainSpec));
info('substitute', `key #${substituteKey} ${haltBestHash} (highest best in the stopped databases): blocks from #${substituteKey + 1} on run the substitute, ${substitute.length} bytes, blake2 ${blake2AsHex(substitute)}`);

const resumeFrom = haltBest;
// 3a. Negative check on a throwaway copy of A's database (the real chain gets no blocks from it): the unmodified
// 128 artifact as a substitute is ignored while 129 is on chain.
{
  const wrong = JSON.parse(JSON.stringify(chainSpec));
  wrong.codeSubstitutes = { [String(substituteKey)]: u8aToHex(readFileSync(plain128Path)) };
  const wrongPath = `${work}/spec-plain128-substitute.json`;
  writeFileSync(wrongPath, JSON.stringify(wrong));
  cpSync(`${work}/A.preserved`, `${work}/E`, { recursive: true });
  startCopyMiner('E', wrongPath);
  const apiE = await connectTo('E');
  await waitFor(async () => (await best(apiE)) > haltBest, 300, 'a block with the plain 128 substitute');
  check('step 3a: the plain 128 code as a substitute is ignored (spec 128 != on-chain 129)', (await best(apiE)) > haltBest && (await spec(apiE)) === 129 && (await hasPqcPallet(apiE)), `copy best #${await best(apiE)}`);
  await apiE.disconnect().catch(() => {});
  await stopNodes();
  rmSync(`${work}/E`, { recursive: true, force: true });
}

startNodes(substituteSpecPath);
await connectAll();
check('step 3: same genesis with the substitute spec', (await api.rpc.chain.getBlockHash(0)).toHex() === genesis);
if (!await chainMoves('step 3 (substitute)', resumeFrom)) {
  // Every later step needs both nodes; without this the waits below use up the job's time limit.
  console.log('HALT_RECOVERY_FAILED');
  await disconnectAll();
  await stopNodes();
  process.exit(1);
}
{
  // Which code each state selects: the parent of block K is K - 1 (129, tx 2); the parent of block K + 1 is K
  // (the substitute, tx 1). Block K + 1 is the first block produced after the halt.
  const before = await api.rpc.state.getRuntimeVersion(await api.rpc.chain.getBlockHash(substituteKey - 1));
  const at = await api.rpc.state.getRuntimeVersion(haltBestHash);
  const next = await api.rpc.chain.getHeader(await api.rpc.chain.getBlockHash(substituteKey + 1));
  check('step 3: state #K-1 selects 129 (tx 2) and state #K the substitute (tx 1), so block #K+1, the first after the halt, is built by the substitute',
    before.transactionVersion.toNumber() === 2 && at.specVersion.toNumber() === 129 && at.transactionVersion.toNumber() === 1 && next.parentHash.toHex() === haltBestHash,
    `#${substituteKey - 1}: spec ${before.specVersion} tx ${before.transactionVersion}; #${substituteKey}: spec ${at.specVersion} tx ${at.transactionVersion}`);
  check('step 3: B, stopped lower, imported A\'s remaining 129 blocks and follows', (await best(apiB)) > substituteKey && (await apiB.rpc.chain.getBlockHash(substituteKey)).toHex() === haltBestHash, `B best #${await best(apiB)}`);
}
check('step 3: executed runtime is the substitute (no PqcKeys pallet in its metadata)', !(await hasPqcPallet()) && !(await hasPqcPallet(apiB)));
check('step 3: reported spec stays 129, on-chain :code is still 129', (await spec()) === 129 && (await onChainCodeHash()) === blake2AsHex(code129));
// The substitute reports spec 129 but runtime 128's transaction_version, while the blocks below the key report
// 129's. A client that read the version before the key keeps signing with the wrong one ("bad signature")
// because spec_version did not change: every signing client (relayer, faucet, scripts, wallets) must reconnect
// after the substitute takes over.
{
  const account = async () => (await api.query.system.account(dave.address));
  const before = await account();
  const from = await best();
  let error = null;
  // The raw RPC call: api.rpc.author.submitExtrinsic would decode and re-encode the bytes with the current types.
  try { await api._rpcCore.provider.send('author_submitExtrinsic', [earlyTx]); } catch (e) { error = String(e.message ?? e); }
  check('step 3: a transaction signed on 129 before the halt is refused by the substitute', /^10(02|10):/.test(error ?? ''), error?.slice(0, 80) ?? 'accepted');
  await waitFor(async () => (await best()) >= from + 3, 900, 'three more blocks');
  let included = false;
  for (let n = from, to = await best(); n <= to; n++) included ||= (await api.rpc.chain.getBlock.raw(await api.rpc.chain.getBlockHash(n))).block.extrinsics.includes(earlyTx);
  const after = await account();
  check('step 3: it is not included, costs nothing and leaves the nonce', !included && after.nonce.eq(before.nonce) && after.data.free.eq(before.data.free), `nonce ${before.nonce} -> ${after.nonce}`);
  // The client itself: its socket reconnects alone. Whether it then reads the version again depends on the client
  // library, so this is recorded; the rule for operators stays "reconnect", which is checked below.
  await waitFor(async () => early.isConnected, 60, 'the early client to reconnect');
  await sleep(5000);
  const cached = early.runtimeVersion.transactionVersion.toNumber();
  const r1 = await submit(early, early.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  info('step 3: the client connected before the halt', `transaction_version in its cache ${cached}, transfer ${r1.ok ? `accepted #${r1.height}` : `refused: ${r1.error?.slice(0, 80)}`}`);
  check('step 3: its transfer goes through only with the current transaction_version', r1.ok === (cached === 1), `cache ${cached}, ${r1.ok ? 'accepted' : 'refused'}`);
  await early.disconnect();
  await disconnectAll();
  await connectAll();
  const freshTx = api.runtimeVersion.transactionVersion.toNumber();
  check('step 3: a client that connects again uses the substitute\'s transaction_version (1, as runtime 128)', freshTx === 1, `tx ${freshTx}`);
  const r = await submit(api, api.tx.balances.transferKeepAlive(ferdie.address, 10n ** 12n), dave);
  check('step 3: a legacy transfer goes through on the substitute', r.ok, r.error ?? `#${r.height}`);
  startRelayer();
  await checkRelayer('step 3: substitute', substituteKey);
  checkStorage('step 3', storage129, await storageState('on the substitute'));
}

// 4. Leave the substitute through governance: set_code(130).
const at130 = await upgrade(wasm130Path, 'substitute 129 -> 130');
await waitFor(async () => (await spec()) === 130 && (await spec(apiB)) === 130, 600, 'both nodes on 130');
await chainMoves('step 4 (130 with the substitute still in the spec)', at130);
check('step 4: both nodes on 130, on-chain :code is 130', (await spec()) === 130 && (await spec(apiB)) === 130 && (await onChainCodeHash()) === blake2AsHex(code130));
{
  const left = await api.rpc.state.getKeysPaged(xxhashAsHex('PqcKeys', 128), 10);
  check('step 4: no PqcKeys storage left after 130 on the substitute path', left.length === 0, `${left.length} keys`);
}

await checkRelayer('step 4: 130', at130);
checkStorage('step 4', storage129, await storageState('on 130'));
await stopRelayer();

// 5. Remove the substitute.
const before5 = await best();
await disconnectAll();
await stopNodes();
startNodes(plainSpecPath);
await connectAll();
await chainMoves('step 5 (substitute removed)', before5);
check('step 5: chain continues on 130 without the substitute', (await spec()) === 130 && (await spec(apiB)) === 130);

// 6. Fresh nodes sync from genesis after the recovery.
{
  const target = await finalized();
  const targetHash = (await api.rpc.chain.getBlockHash(target)).toHex();
  const insideHash = (await api.rpc.chain.getBlockHash(substituteKey + 5)).toHex();
  startFollower('C', substituteSpecPath);
  const apiC = await connectTo('C');
  const synced = await waitFor(async () => (await best(apiC)) >= target, 1800, 'node C sync');
  const sameTarget = synced && (await apiC.rpc.chain.getBlockHash(target)).toHex() === targetHash;
  const sameInside = synced && (await apiC.rpc.chain.getBlockHash(substituteKey + 5)).toHex() === insideHash;
  check('step 6: a new node with the substitute spec syncs from genesis past the recovery', synced && sameTarget && sameInside,
    `C best #${await best(apiC)}, target #${target} ${sameTarget ? 'same hash' : 'DIFFERENT'}, #${substituteKey + 5} in the substituted range ${sameInside ? 'same hash' : 'DIFFERENT'}`);
  check('step 6: the new node runs 130', (await spec(apiC)) === 130);
  check('step 6: no PqcKeys storage on the node synced from genesis', (await pqcKeysLeft(apiC)) === 0, `${await pqcKeysLeft(apiC)} keys`);
  await apiC.disconnect().catch(() => {});
  startFollower('D', plainSpecPath);
  const apiD = await connectTo('D');
  const dSynced = await waitFor(async () => (await best(apiD)) >= target, 600, 'node D sync (no substitute)');
  info('step 6: a new node WITHOUT the substitute', dSynced
    ? `also synced to #${await best(apiD)} (the substituted blocks gave the same state with the 129 code)`
    : `stopped at #${await best(apiD)} (substituted range starts at #${substituteKey + 1}): the substitute must stay in the published spec`);
  await apiD.disconnect().catch(() => {});
}
check('the base 128 code was the genesis code', code128Hash !== blake2AsHex(code129), code128Hash.slice(0, 18));

const ok = results.every(Boolean);
console.log(`${results.filter(Boolean).length}/${results.length} checks passed`);
console.log(ok ? 'HALT_RECOVERY_OK' : 'HALT_RECOVERY_FAILED');
await disconnectAll();
await stopRelayer();
await stopNodes();
process.exit(ok ? 0 : 1);
