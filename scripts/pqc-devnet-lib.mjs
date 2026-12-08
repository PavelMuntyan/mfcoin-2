// Shared helpers for the stage 11.3 devnet scripts. Extrinsics are built by hand (v4 signed) so
// that the bytes covered by the ML-DSA and Sr25519 signatures are explicit, and every RPC call is
// raw JSON-RPC: polkadot.js does not know CheckPqcSignature and would re-encode the extrinsic
// without it.
import { ApiPromise, WsProvider } from '@polkadot/api';
import { Keyring } from '@polkadot/keyring';
import { blake2AsU8a, cryptoWaitReady } from '@polkadot/util-crypto';
import { u8aConcat, u8aToHex, hexToU8a, compactToU8a, bnToU8a } from '@polkadot/util';
import { execFileSync } from 'node:child_process';

export const u32 = (n) => bnToU8a(n, { bitLength: 32, isLe: true });
export const CTX_TX = 'mfcoin/tx/v1';
export const CTX_BIND = 'mfcoin/pqc-bind/v1';

export async function connect(url, signerPath) {
  await cryptoWaitReady();
  const api = await ApiPromise.create({ provider: new WsProvider(url), noInitWarn: true });
  const keyring = new Keyring({ type: 'sr25519' });
  const genesis = api.genesisHash.toU8a();
  const spec = api.runtimeVersion.specVersion.toNumber();
  const txv = api.runtimeVersion.transactionVersion.toNumber();
  const rpc = (method, params = []) => api._rpcCore.provider.send(method, params);

  /** ML-DSA-65 key from a 32-byte seed (hex) and a signature over msg with context ctx. */
  const mldsa = (seedHex, ctx, msg) => {
    const [pk, sig] = execFileSync(signerPath, [seedHex, ctx, u8aToHex(msg)]).toString().trim().split(' ');
    return { pk: hexToU8a('0x' + pk), sig: hexToU8a('0x' + sig) };
  };

  /** Immortal by default; `mortal` = { period, birthNumber, birthHash } for a mortal era. */
  const eraParts = (mortal) => {
    if (!mortal) return { era: new Uint8Array([0]), eraHash: genesis };
    const era = api.createType('ExtrinsicEra', { current: mortal.birthNumber, period: mortal.period }).toU8a();
    return { era, eraHash: hexToU8a(mortal.birthHash) };
  };
  // Explicit and implicit data of the extensions after CheckPqcSignature, in order: NonZeroSender,
  // SpecVersion, TxVersion, Genesis, Mortality, Nonce, Weight, Payment, MetadataHash, WeightReclaim.
  const laterExplicit = (nonce, e) => u8aConcat(e.era, compactToU8a(nonce), compactToU8a(0), new Uint8Array([0]));
  const laterImplicit = (e) => u8aConcat(u32(spec), u32(txv), genesis, e.eraHash, new Uint8Array([0]));

  /** blake2_256(SCALE(account, ImplicationParts { base: (0u8, call), explicit, implicit })) */
  const pqcMessage = (account, call, nonce, mortal) => {
    const e = eraParts(mortal);
    return blake2AsU8a(u8aConcat(account, new Uint8Array([0]), call, laterExplicit(nonce, e), laterImplicit(e)), 256);
  };

  const extrinsic = (pair, call, nonce, pqcSig, mortal) => {
    const e = eraParts(mortal);
    const pqc = pqcSig ? u8aConcat(new Uint8Array([1, 0]), compactToU8a(pqcSig.length), pqcSig) : new Uint8Array([0]);
    const explicit = u8aConcat(pqc, laterExplicit(nonce, e));
    let payload = u8aConcat(call, explicit, laterImplicit(e));
    if (payload.length > 256) payload = blake2AsU8a(payload, 256);
    const body = u8aConcat(new Uint8Array([0x84, 0x00]), pair.publicKey, new Uint8Array([0x01]), pair.sign(payload), explicit, call);
    return u8aConcat(compactToU8a(body.length), body);
  };

  /** A hybrid extrinsic for an account whose bound key comes from seedHex. */
  const hybrid = (pair, seedHex, call, nonce, mortal) =>
    extrinsic(pair, call, nonce, mldsa(seedHex, CTX_TX, pqcMessage(pair.publicKey, call, nonce, mortal)).sig, mortal);

  const bindCall = (pair, seedHex) => {
    const { pk } = mldsa(seedHex, CTX_TX, new Uint8Array([0]));
    const publicEnc = u8aConcat(new Uint8Array([0]), compactToU8a(pk.length), pk);
    const proof = mldsa(seedHex, CTX_BIND, u8aConcat(genesis, pair.publicKey, publicEnc)).sig;
    return api.tx.pqcKeys.bindPqcKey({ MlDsa65: u8aToHex(pk) }, { MlDsa65: u8aToHex(proof) }).method.toU8a();
  };

  const nonceOf = async (pair) => Number(await rpc('system_accountNextIndex', [pair.address]));
  const remark = (text) => api.tx.system.remark(text).method.toU8a();

  /** Submit; resolves to { ok, error } once the pool answers. */
  const send = async (xt) => {
    try {
      return { ok: true, hash: await rpc('author_submitExtrinsic', [u8aToHex(xt)]) };
    } catch (e) {
      return { ok: false, error: String(e.message ?? e) };
    }
  };

  /** Wait until hex appears in a block of the best chain; returns { number, hash, index } or null. */
  const waitIncluded = async (xt, seconds = 60) => {
    const hex = u8aToHex(xt);
    let seen = 0;
    for (let i = 0; i < seconds; i++) {
      await new Promise((r) => setTimeout(r, 1000));
      const best = Number((await rpc('chain_getHeader', [])).number);
      for (let n = Math.max(seen + 1, best - 5); n <= best; n++) {
        const hash = await rpc('chain_getBlockHash', [n]);
        const block = await rpc('chain_getBlock', [hash]);
        const index = block.block.extrinsics.indexOf(hex);
        if (index >= 0) return { number: n, hash, index };
      }
      seen = best;
    }
    return null;
  };

  return { api, keyring, rpc, genesis, spec, txv, mldsa, pqcMessage, extrinsic, hybrid, bindCall, nonceOf, remark, send, waitIncluded };
}
