// Release check for the PQC runtime (spec 11.3 section 13 item 10, finding L05): reads the delays from the
// metadata of a running node and refuses devnet values.
//   node scripts/check-release-constants.mjs ws://127.0.0.1:9944
import { ApiPromise, WsProvider } from '@polkadot/api';

const DAYS = 14_400; // 6-second blocks
const expected = {
  'pqcKeys.unbindDelay': 30 * DAYS,
  'pqcKeys.unbindCooldown': 7 * DAYS,
  'mfcGovernance.setCodeDelay': 2 * DAYS,
};
const api = await ApiPromise.create({ provider: new WsProvider(process.argv[2] || 'ws://127.0.0.1:9944'), noInitWarn: true });
const version = api.runtimeVersion;
console.log(`${version.specName} spec ${version.specVersion} tx ${version.transactionVersion}`);
let failed = false;
for (const [path, want] of Object.entries(expected)) {
  const [pallet, name] = path.split('.');
  const value = api.consts[pallet]?.[name];
  const got = value === undefined ? undefined : Number(value.toString());
  const ok = got === want;
  failed ||= !ok;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${path} = ${got} (expected ${want})`);
}
await api.disconnect();
if (failed) { console.error('RELEASE_CONSTANTS_FAILED'); process.exit(1); }
console.log('RELEASE_CONSTANTS_OK');
