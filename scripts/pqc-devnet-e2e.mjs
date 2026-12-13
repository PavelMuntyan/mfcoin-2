// Stage 11.3 prototype, end-to-end on a local `--dev` node.
//
// Builds v4 signed extrinsics by hand, so that the exact bytes covered by the ML-DSA and the
// Sr25519 signatures are visible and checked against the runtime:
//   1. Alice (legacy) sends a remark with CheckPqcSignature = None            -> included
//   2. Alice binds an ML-DSA-65 key (proof of possession)                      -> KeyBound
//   3. Alice sends a legacy transaction again                                  -> rejected by the pool
//   4. Alice sends a hybrid transaction with a valid ML-DSA signature          -> included
//   5. Alice sends a hybrid transaction whose ML-DSA signature has one bit flipped -> rejected
//   6. Alice sends a hybrid transaction signed over a different nonce          -> rejected
//   7. Bob (legacy) sends a transaction carrying a PQC signature               -> rejected
//
//   node pqc-devnet-e2e.mjs ws://127.0.0.1:9944 path/to/mldsa_sign
import { ApiPromise, WsProvider } from '@polkadot/api';
import { Keyring } from '@polkadot/keyring';
import { blake2AsU8a, cryptoWaitReady } from '@polkadot/util-crypto';
import { u8aConcat, u8aToHex, hexToU8a, compactToU8a, compactFromU8a, u8aToBn, bnToU8a } from '@polkadot/util';
import { execFileSync } from 'node:child_process';

const [url = 'ws://127.0.0.1:9944', signer = './mldsa_sign'] = process.argv.slice(2);
const PQC_SEED = '11'.repeat(32);

function mldsa(ctx, msg) {
  const [pk, sig] = execFileSync(signer, [PQC_SEED, ctx, u8aToHex(msg)]).toString().trim().split(' ');
  return { pk: hexToU8a('0x' + pk), sig: hexToU8a('0x' + sig) };
}
const u32 = (n) => bnToU8a(n, { bitLength: 32, isLe: true });

await cryptoWaitReady();
const api = await ApiPromise.create({ provider: new WsProvider(url), noInitWarn: true });
const keyring = new Keyring({ type: 'sr25519' });
const alice = keyring.addFromUri('//Alice');
const bob = keyring.addFromUri('//Bob');
const genesis = api.genesisHash.toU8a();
const version = api.runtimeVersion;
const spec = version.specVersion.toNumber();
const txv = version.transactionVersion.toNumber();
const exts = api.registry.metadata.extrinsic.signedExtensions ?? api.registry.metadata.extrinsic.transactionExtensions;
console.log('spec', spec, 'tx version', txv, 'extensions', exts.map((e) => e.identifier.toString()).join(','));
if (exts[1].identifier.toString() !== 'CheckPqcSignature') throw new Error('CheckPqcSignature must be the second extension');

// Explicit and implicit data of the extensions *after* CheckPqcSignature, in order:
// NonZeroSender, SpecVersion, TxVersion, Genesis, Era, Nonce, Weight, Payment, MetadataHash, WeightReclaim.
const laterExplicit = (nonce) => u8aConcat(new Uint8Array([0x00]) /* immortal era */, compactToU8a(nonce), compactToU8a(0) /* tip */, new Uint8Array([0x00]) /* metadata hash mode: disabled */);
const laterImplicit = () => u8aConcat(u32(spec), u32(txv), genesis, genesis /* immortal era block hash */, new Uint8Array([0x00]) /* metadata hash: None */);

function pqcMessage(account, call, nonce) {
  // blake2_256(SCALE(account, ImplicationParts { base: (0u8, call), explicit, implicit }))
  return blake2AsU8a(u8aConcat(account, new Uint8Array([0]), call, laterExplicit(nonce), laterImplicit()), 256);
}

function extrinsic(pair, call, nonce, pqcSig /* Uint8Array | null */) {
  // Some(PqcSignature::MlDsa65(BoundedVec)) = 0x01, variant 0x00, compact length, bytes.
  const pqcExplicit = pqcSig ? u8aConcat(new Uint8Array([1, 0]), compactToU8a(pqcSig.length), pqcSig) : new Uint8Array([0]);
  const explicit = u8aConcat(pqcExplicit, laterExplicit(nonce));
  let payload = u8aConcat(call, explicit, laterImplicit());
  if (payload.length > 256) payload = blake2AsU8a(payload, 256);
  const sig = pair.sign(payload);
  const body = u8aConcat(new Uint8Array([0x84]), new Uint8Array([0x00]), pair.publicKey, new Uint8Array([0x01]), sig, explicit, call);
  return u8aConcat(compactToU8a(body.length), body);
}

// Raw RPC throughout: polkadot.js does not know CheckPqcSignature and would re-encode the
// extrinsic without it ("treating as no-effect"), producing bytes the runtime cannot decode.
// That is itself a rollout finding: every client must learn the extension (spec, section 9).
const rpc = (method, params) => api._rpcCore.provider.send(method, params);

async function submit(label, xt, expectOk) {
  const hex = u8aToHex(xt);
  try {
    await rpc('author_submitExtrinsic', [hex]);
  } catch (e) {
    const pass = !expectOk;
    console.log(`${pass ? 'PASS' : 'FAIL'} ${label}: rejected (${String(e.message ?? e).slice(0, 90)}), ${xt.length} bytes`);
    return pass;
  }
  for (let i = 0; i < 60; i++) {
    await new Promise((r) => setTimeout(r, 1000));
    const hash = await rpc('chain_getBlockHash', []);
    const block = await rpc('chain_getBlock', [hash]);
    const idx = block.block.extrinsics.indexOf(hex);
    if (idx < 0) continue;
    const events = await (await api.at(hash)).query.system.events();
    const mine = events.filter((e) => e.phase.isApplyExtrinsic && e.phase.asApplyExtrinsic.eqn(idx));
    const failed = mine.some((e) => e.event.method === 'ExtrinsicFailed');
    const pass = expectOk && !failed;
    console.log(`${pass ? 'PASS' : 'FAIL'} ${label}: included in #${parseInt(block.block.header.number, 16)}, ${xt.length} bytes, events ${mine.map((e) => `${e.event.section}.${e.event.method}`).join(' ')}`);
    return pass;
  }
  console.log(`FAIL ${label}: accepted by the pool but not included in 60 s`);
  return false;
}

const nonceOf = async (pair) => Number(await rpc('system_accountNextIndex', [pair.address]));
const remark = (text) => api.tx.system.remark(text).method.toU8a();
let all = true;

all &= await submit('legacy tx from a legacy account', extrinsic(alice, remark('legacy'), await nonceOf(alice), null), true);

// Bind: proof over SCALE(genesis_hash, account, public) in context mfcoin/pqc-bind/v1.
const { pk } = mldsa('mfcoin/tx/v1', new Uint8Array([0]));
const publicEnc = u8aConcat(new Uint8Array([0]), compactToU8a(pk.length), pk); // PqcPublicKey::MlDsa65(BoundedVec)
const proof = mldsa('mfcoin/pqc-bind/v1', u8aConcat(genesis, alice.publicKey, publicEnc)).sig;
const bindCall = api.tx.pqcKeys.bindPqcKey({ MlDsa65: u8aToHex(pk) }, { MlDsa65: u8aToHex(proof) }).method.toU8a();
all &= await submit('bind_pqc_key', extrinsic(alice, bindCall, await nonceOf(alice), null), true);
const record = await api.query.pqcKeys.pqcKeys(alice.address);
console.log(record.isSome ? `     bound, deposit ${record.unwrap().deposit.toString()} planck` : '     NOT bound');
all &= record.isSome;

all &= await submit('legacy tx from a hybrid account', extrinsic(alice, remark('should fail'), await nonceOf(alice), null), false);

let n = await nonceOf(alice);
let call = remark('hybrid');
all &= await submit('hybrid tx, valid ML-DSA signature', extrinsic(alice, call, n, mldsa('mfcoin/tx/v1', pqcMessage(alice.publicKey, call, n)).sig), true);

n = await nonceOf(alice);
call = remark('flipped');
const bad = mldsa('mfcoin/tx/v1', pqcMessage(alice.publicKey, call, n)).sig.slice();
bad[1000] ^= 0x04;
all &= await submit('hybrid tx, one bit flipped', extrinsic(alice, call, n, bad), false);
all &= await submit('hybrid tx, ML-DSA signed for another nonce', extrinsic(alice, call, n, mldsa('mfcoin/tx/v1', pqcMessage(alice.publicKey, call, n + 1)).sig), false);

// A PQC signature from an account without a key waits in the pool for a binding and is never
// included on its own (inside a block it would be invalid).
n = await nonceOf(bob);
call = remark('bob');
{
  const xt = extrinsic(bob, call, n, mldsa('mfcoin/tx/v1', pqcMessage(bob.publicKey, call, n)).sig);
  const r = await rpc('author_submitExtrinsic', [u8aToHex(xt)]).then(() => true, () => false);
  await new Promise((res) => setTimeout(res, 12000));
  const included = (await nonceOf(bob)) > n;
  // Spec 1.1 (H01): rejected at submission, not kept in the pool.
  const pass = !r && !included;
  console.log(`${pass ? 'PASS' : 'FAIL'} legacy account sends a PQC signature: accepted by the pool ${r}, included ${included}`);
  all &= pass;
}

// Charlie sends a hybrid transaction before his binding: rejected (spec 1.1, H01). After the
// binding is in a block, the same kind of transaction is accepted and included.
{
  const charlie = keyring.addFromUri('//Charlie');
  const n0 = await nonceOf(charlie);
  const { pk: cpk } = mldsa('mfcoin/tx/v1', new Uint8Array([0]));
  const cpub = u8aConcat(new Uint8Array([0]), compactToU8a(cpk.length), cpk);
  const cproof = mldsa('mfcoin/pqc-bind/v1', u8aConcat(genesis, charlie.publicKey, cpub)).sig;
  const cbind = api.tx.pqcKeys.bindPqcKey({ MlDsa65: u8aToHex(cpk) }, { MlDsa65: u8aToHex(cproof) }).method.toU8a();
  const ccall = remark('charlie right after binding');
  const first = extrinsic(charlie, cbind, n0, null);
  const second = extrinsic(charlie, ccall, n0 + 1, mldsa('mfcoin/tx/v1', pqcMessage(charlie.publicKey, ccall, n0 + 1)).sig);
  const early = await rpc('author_submitExtrinsic', [u8aToHex(second)]).then(() => true, () => false);
  await rpc('author_submitExtrinsic', [u8aToHex(first)]);
  let bound = false;
  for (let i = 0; i < 60 && !bound; i++) { await new Promise((res) => setTimeout(res, 1000)); bound = (await nonceOf(charlie)) >= n0 + 1; }
  // A different call, so different bytes: the pool bans the hash of a rejected transaction for a while.
  const ccall2 = remark('charlie after binding');
  const again = extrinsic(charlie, ccall2, n0 + 1, mldsa('mfcoin/tx/v1', pqcMessage(charlie.publicKey, ccall2, n0 + 1)).sig);
  const late = bound && (await rpc('author_submitExtrinsic', [u8aToHex(again)]).then(() => true, () => false));
  let done = false;
  for (let i = 0; i < 60 && late && !done; i++) { await new Promise((res) => setTimeout(res, 1000)); done = (await nonceOf(charlie)) >= n0 + 2; }
  const pass = !early && bound && done;
  console.log(`${pass ? 'PASS' : 'FAIL'} hybrid tx before the binding rejected ${!early}; after the binding included ${done}`);
  all &= pass;
}

// Fee comparison from the runtime.
// Raw state_call, so polkadot.js never has to decode the new extension itself.
// RuntimeDispatchInfo = { weight: { compact ref_time, compact proof_size }, class: u8, partial_fee: u128 }
const info = async (xt) => {
  const out = hexToU8a(await rpc('state_call', ['TransactionPaymentApi_query_info', u8aToHex(u8aConcat(xt, u32(xt.length)))]));
  const [a, refTime] = compactFromU8a(out);
  const [b] = compactFromU8a(out.subarray(a));
  const fee = u8aToBn(out.subarray(a + b + 1, a + b + 17), { isLe: true });
  return `${fee.toString()} planck (ref_time ${refTime.toString()} ps)`;
};
n = await nonceOf(alice);
call = api.tx.balances.transferKeepAlive(bob.address, 1_000_000_000_000n).method.toU8a();
const hybridXt = extrinsic(alice, call, n, mldsa('mfcoin/tx/v1', pqcMessage(alice.publicKey, call, n)).sig);
const legacyXt = extrinsic(bob, call, await nonceOf(bob), null);
console.log(`fee: legacy transfer ${legacyXt.length} bytes ${await info(legacyXt)}; hybrid transfer ${hybridXt.length} bytes ${await info(hybridXt)}`);

console.log(all ? 'E2E_OK' : 'E2E_FAILED');
await api.disconnect();
process.exit(all ? 0 : 1);
