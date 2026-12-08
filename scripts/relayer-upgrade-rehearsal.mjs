// The reward relayer across a runtime upgrade, on a local `--dev` node.
//
//   node relayer-upgrade-rehearsal.mjs NODE NEW_RUNTIME_WASM RELAYER [OLD_RELAYER] WORKDIR
//
// NODE and NEW_RUNTIME_WASM must be built with the devnet-only feature `devnet-fast-governance`
// (SetCode delay of 10 blocks). Governance (2 of 3: Alice, Bob, Charlie) schedules set_code; Dave
// executes it. Each relayer signs with its own dev account. RELAYER must keep finalizing releases
// after the upgrade without a restart; OLD_RELAYER, if given, is reported for comparison.
import { spawn } from 'node:child_process';
import { mkdirSync, rmSync, openSync, readFileSync, existsSync } from 'node:fs';
import { ApiPromise, WsProvider } from '@polkadot/api';
import { Keyring } from '@polkadot/keyring';
import { u8aToHex } from '@polkadot/util';
import { blake2AsHex, cryptoWaitReady } from '@polkadot/util-crypto';

const args = process.argv.slice(2);
const [bin, wasmPath, relayer] = args;
const work = args[args.length - 1];
const oldRelayer = args.length === 5 ? args[3] : null;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });

const RPC = 9981;
const procs = [];
const out = (name) => openSync(`${work}/${name}`, 'a');
procs.push(spawn(bin, ['--dev', '--base-path', `${work}/node`, '--rpc-port', String(RPC), '--port', '30581', '--no-prometheus', '--no-mdns'],
  { env: { ...process.env, MFCOIN_GRANDPA_JUSTIFICATION_PERIOD: '1' }, stdio: ['ignore', out('node.log'), out('node.log')] }));
const startRelayer = (path, name, seed) => procs.push(spawn(path, [], {
  env: { ...process.env, DEVNET_WS_URL: `ws://127.0.0.1:${RPC}`, MFC_RELAYER_QUEUE: `${work}/${name}.queue.json`, MFC_RELAYER_SEED: seed },
  stdio: ['ignore', out(`${name}.log`), out(`${name}.log`)],
}));

const results = [];
const check = (label, pass, detail) => { results.push(pass); console.log(`${pass ? 'PASS' : 'FAIL'} ${label}${detail !== undefined ? `: ${detail}` : ''}`); };
async function waitFor(fn, seconds) {
  for (let i = 0; i < seconds; i++) { if (await fn()) return true; await sleep(1000); }
  return false;
}
const released = (name) => existsSync(`${work}/${name}.log`)
  ? [...readFileSync(`${work}/${name}.log`, 'utf8').matchAll(/validator_relay_finalized=true target=(\d+)/g)].map((m) => Number(m[1])) : [];

await cryptoWaitReady();
await sleep(10000);
const api = await ApiPromise.create({ provider: new WsProvider(`ws://127.0.0.1:${RPC}`), noInitWarn: true });
const keyring = new Keyring({ type: 'sr25519' });
const [alice, bob, charlie, dave] = ['Alice', 'Bob', 'Charlie', 'Dave'].map((n) => keyring.addFromUri(`//${n}`));
const best = async () => (await api.rpc.chain.getHeader()).number.toNumber();
const spec = async () => (await api.rpc.state.getRuntimeVersion()).specVersion.toNumber();
function submit(tx, pair) {
  return new Promise((resolve) => {
    tx.signAndSend(pair, (r) => {
      if (r.status.isInBlock) {
        const failed = r.events.find(({ event }) => api.events.system.ExtrinsicFailed.is(event));
        api.rpc.chain.getHeader(r.status.asInBlock).then((h) => resolve({ ok: !failed, height: h.number.toNumber(), index: r.txIndex, events: r.events }));
      } else if (r.isError) resolve({ ok: false });
    }).catch((e) => resolve({ ok: false, error: String(e.message ?? e) }));
  });
}

startRelayer(relayer, 'relayer', '//Alice//stash');
if (oldRelayer) startRelayer(oldRelayer, 'old-relayer', '//Bob//stash');
const from = await spec();
check(`the relayer releases rewards on runtime ${from}`, await waitFor(async () => released('relayer').length > 0, 180));

const code = readFileSync(wasmPath);
const executeAt = (await best()) + 15;
const call = api.tx.mfcGovernance.setCode(u8aToHex(code), executeAt);
const proposalId = blake2AsHex(call.method.toU8a().slice(1));
const others = (p) => [alice, bob, charlie].filter((x) => x !== p)
  .sort((x, y) => Buffer.compare(Buffer.from(x.publicKey), Buffer.from(y.publicKey))).map((x) => x.address);
const maxWeight = { refTime: 200_000_000_000, proofSize: 6_000_000 };
const first = await submit(api.tx.multisig.asMulti(2, others(alice), null, call, maxWeight), alice);
await submit(api.tx.multisig.asMulti(2, others(bob), { height: first.height, index: first.index }, call, maxWeight), bob);
await waitFor(async () => (await best()) >= executeAt, 300);
const exec = await submit(api.tx.mfcGovernance.execute(proposalId), dave);
await waitFor(async () => (await spec()) !== from, 60);
const to = await spec();
check(`governance upgrades ${from} -> ${to}`, exec.ok && to !== from, `block #${exec.height}`);

const ok = await waitFor(async () => released('relayer').some((t) => t > exec.height + 1), 240);
check(`the relayer keeps releasing after the upgrade, without a restart`, ok, `last target ${Math.max(0, ...released('relayer'))}`);
const fatal = readFileSync(`${work}/relayer.log`, 'utf8').match(/validator_relay_fatal_error[^\n]{0,120}/);
check('the relayer has no fatal error', !fatal, fatal?.[0]);
if (oldRelayer) {
  const after = released('old-relayer').filter((t) => t > exec.height + 1).length;
  const oldFatal = readFileSync(`${work}/old-relayer.log`, 'utf8').match(/validator_relay_fatal_error[^\n]{0,100}/);
  console.log(`INFO old relayer: ${after} releases after the upgrade${oldFatal ? `; ${oldFatal[0]}` : ''}`);
}

const pass = results.every(Boolean);
console.log(pass ? 'RELAYER_UPGRADE_OK' : 'RELAYER_UPGRADE_FAILED');
await api.disconnect();
for (const p of procs) p.kill('SIGINT');
await sleep(2000);
process.exit(pass ? 0 : 1);
