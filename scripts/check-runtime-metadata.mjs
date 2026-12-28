// The signs of runtime 128 that a runtime 129 line must keep (review of 2026-12-28, page 2), read from metadata
// V14 and V15 of a node whose genesis runtime is the file under test.
//   node check-runtime-metadata.mjs ws://127.0.0.1:9944 SPEC TX PQC(yes|no) BLAKE2
import { ApiPromise, WsProvider } from '@polkadot/api';
import { Metadata, TypeRegistry } from '@polkadot/types';
import { hexToU8a, stringToHex, u8aToHex } from '@polkadot/util';
import { blake2AsHex } from '@polkadot/util-crypto';

const [url, spec, tx, pqc, blake2] = process.argv.slice(2);
const api = await ApiPromise.create({ provider: new WsProvider(url), noInitWarn: true });
let failed = false;
const check = (label, got, want) => {
  const ok = String(got) === String(want);
  failed ||= !ok;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${label} = ${got}${ok ? '' : ` (expected ${want})`}`);
};
const version = await api.rpc.state.getRuntimeVersion();
check('spec / tx', `${version.specVersion} / ${version.transactionVersion}`, `${spec} / ${tx}`);
check('Blake2-256 of the code on chain', blake2AsHex((await api.rpc.state.getStorage(stringToHex(':code'))).toU8a(true)), blake2);

for (const v of [14, 15]) {
  const answer = await api.rpc.state.call('Metadata_metadata_at_version', u8aToHex(new Uint8Array([v, 0, 0, 0])));
  // Option<OpaqueMetadata>: 0x01, then the length-prefixed metadata.
  const bytes = hexToU8a(answer.toHex());
  if (bytes[0] !== 1) { check(`V${v} metadata`, 'missing', 'present'); continue; }
  const registry = new TypeRegistry();
  const metadata = new Metadata(registry, registry.createType('Bytes', bytes.subarray(1)).toHex());
  check(`V${v} metadata version`, metadata.version, v);
  const latest = metadata.asLatest;
  registry.setMetadata(metadata);
  const pallet = (name) => latest.pallets.find((p) => p.name.toString() === name);
  const variants = (type) => (type?.isSome ? registry.lookup.getSiType(type.unwrap().type).def.asVariant.variants : []);
  const variantIndex = (type, name) => variants(type).find((x) => x.name.toString() === name)?.index.toNumber() ?? 'missing';
  const governance = pallet('MfcGovernance');
  check(`V${v} MfcGovernance.LastStandardChange`, governance.storage.unwrap().items.some((i) => i.name.toString() === 'LastStandardChange'), true);
  const errors = new Set(variants(governance.errors).map((x) => x.name.toString()));
  for (const name of ['ForcedDelayTooShort', 'PreviousChangeNotFinal', 'FinalityStalled']) check(`V${v} MfcGovernance error ${name}`, errors.has(name), true);
  const freeland = pallet('FreelandRecords');
  check(`V${v} FreelandRecords pallet index`, freeland.index.toNumber(), 8);
  check(`V${v} FreelandRecords event RecordSubmitted`, variantIndex(freeland.events, 'RecordSubmitted'), 2);
  check(`V${v} FreelandRecords event IssuerChangeCancelled`, variantIndex(freeland.events, 'IssuerChangeCancelled'), 3);
  check(`V${v} PqcKeys pallet index`, pallet('PqcKeys')?.index.toNumber() ?? 'none', pqc === 'yes' ? 14 : 'none');
  check(`V${v} SkipFeelessPayment pallet index`, pallet('SkipFeelessPayment')?.index.toNumber() ?? 'none', pqc === 'yes' ? 15 : 'none');
  console.log(`     V${v} transaction extensions: ${latest.extrinsic.signedExtensions ? latest.extrinsic.signedExtensions.map((e) => e.identifier.toString()).join(', ') : latest.extrinsic.transactionExtensions.map((e) => e.identifier.toString()).join(', ')}`);
}
// A live network gets the pallet by an upgrade, so nothing is stored and the default in the metadata counts: closed.
// The --dev genesis of this node opens binding on purpose (binding_open), so its stored value says nothing about the release.
if (pqc === 'yes') check('PqcKeys.BindingClosed default (live network after the upgrade)', api.query.pqcKeys.bindingClosed.creator.meta.fallback.toHex(), '0x01');
await api.disconnect();
if (failed) { console.error('RUNTIME_METADATA_FAILED'); process.exit(1); }
console.log('RUNTIME_METADATA_OK');
