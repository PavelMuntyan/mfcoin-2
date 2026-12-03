import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { createWriteStream } from "node:fs";
import fs from "node:fs/promises";
import path from "node:path";

const root = path.resolve(".devnet/reward-relayer-v1");
const binary = path.resolve(process.env.MFC_TEST_NODE_BINARY || "target/release/solochain-template-node");
const relayer = path.resolve("target/release/examples/reward_relayer");
const example = path.resolve("target/release/examples/validator_rewards");
const registerPayout = path.resolve("target/release/examples/register_validator_payout");
const queuePath = path.join(root, "queue.json");
const children = [];

async function rpc(method, params = [], port = 9958) {
  const response = await fetch(`http://127.0.0.1:${port}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
    signal: AbortSignal.timeout(4000)
  });
  const body = await response.json();
  if (body.error) throw new Error(body.error.message);
  return body.result;
}

async function waitFor(description, check, timeout = 90_000) {
  const started = Date.now();
  let lastError;
  while (Date.now() - started < timeout) {
    try {
      const result = await check();
      if (result) return result;
    } catch (error) {
      lastError = error;
    }
    await new Promise(resolve => setTimeout(resolve, 400));
  }
  throw new Error(`Timed out: ${description}${lastError ? ` (${lastError.message})` : ""}`);
}

async function stopChild(child) {
  if (child.exitCode !== null) return;
  await new Promise(resolve => {
    child.once("exit", resolve);
    child.kill("SIGINT");
    setTimeout(() => child.kill("SIGKILL"), 20_000).unref();
  });
}

async function stopAll() {
  await Promise.all(children.map(stopChild));
}

function run(binary, env) {
  const result = spawnSync(binary, [], {
    env: { ...process.env, DEVNET_WS_URL: "ws://127.0.0.1:9958", ...env },
    encoding: "utf8",
    timeout: 600_000,
    maxBuffer: 16 * 1024 * 1024
  });
  if (result.status !== 0) throw new Error(`Relayer example failed: ${result.stdout}\n${result.stderr}`);
  return result.stdout;
}

try {
  await fs.rm(root, { recursive: true, force: true });
  await fs.mkdir(root, { recursive: true });
  const log = createWriteStream(path.join(root, "node.log"));
  const child = spawn(binary, ["--dev", "--base-path", root, "--rpc-port", "9958", "--no-mdns", "--no-prometheus"], {
    env: { ...process.env, MFCOIN_GRANDPA_JUSTIFICATION_PERIOD: "1" },
    stdio: ["ignore", "pipe", "pipe"]
  });
  child.stdout.pipe(log);
  child.stderr.pipe(log);
  children.push(child);

  await waitFor("mature finalized reward obligation", async () => {
    const hash = await rpc("chain_getFinalizedHead");
    const header = await rpc("chain_getHeader", [hash]);
    return Number(header.number) >= 21;
  });
  const relayerEnv = {
    MFC_RELAYER_ONCE: "1",
    MFC_RELAYER_START_TARGET: "11",
    MFC_RELAYER_QUEUE: queuePath
  };
  const first = run(relayer, {
    ...relayerEnv,
    DEVNET_WS_URL: "ws://127.0.0.1:1",
    MFC_RELAYER_FALLBACK_WS_URLS: "ws://127.0.0.1:9958"
  });
  assert.match(first, /validator_relay_finalized=true target=11/);
  let queue = JSON.parse(await fs.readFile(queuePath, "utf8"));
  assert.equal(queue.nextTarget ?? queue.next_target, 12);
  assert.equal(queue.pending.length, 0);

  const claim = run(example, {});
  assert.match(claim, /validator_credit_claimed=true/);
  assert.match(claim, /duplicate_release_rejected=true/);
  const registration = run(registerPayout, {});
  assert.match(registration, /validator_payout_registered=true/);
  const second = run(relayer, { ...relayerEnv, MFC_RELAYER_END_TARGET: "12" });
  assert.doesNotMatch(second, /Release failed/);
  queue = JSON.parse(await fs.readFile(queuePath, "utf8"));
  assert.equal(queue.pending.length, 0);

  const batchQueuePath = path.join(root, "batch-queue.json");
  const batchEnv = { ...relayerEnv, MFC_RELAYER_START_TARGET: "13", MFC_RELAYER_END_TARGET: "14", MFC_RELAYER_QUEUE: batchQueuePath, MFC_RELAYER_BATCH_INTERVAL: "1000" };
  const batch = run(relayer, batchEnv);
  assert.match(batch, /validator_relay_batch_scheduled=true/);
  const batchQueue = JSON.parse(await fs.readFile(batchQueuePath, "utf8"));
  assert.equal(batchQueue.next_batch_at, batchQueue.next_target + 999);
  const waiting = run(relayer, batchEnv);
  assert.doesNotMatch(waiting, /validator_relay_finalized/);
  const waitingQueue = JSON.parse(await fs.readFile(batchQueuePath, "utf8"));
  assert.equal(waitingQueue.next_target, batchQueue.next_target);
  assert.equal(waitingQueue.next_batch_at, batchQueue.next_batch_at);

  const totals = await rpc("mfc_rewardTotals", [null]);
  assert.ok(BigInt(totals.validatorPaid) > 0n);

  const secondaryRoot = path.join(root, "secondary");
  await fs.mkdir(secondaryRoot, { recursive: true });
  const secondaryLog = createWriteStream(path.join(root, "secondary.log"));
  const secondary = spawn(binary, ["--dev", "--base-path", secondaryRoot, "--rpc-port", "9959", "--port", "30442", "--no-mdns", "--no-prometheus"], {
    env: { ...process.env, MFCOIN_GRANDPA_JUSTIFICATION_PERIOD: "1" },
    stdio: ["ignore", "pipe", "pipe"]
  });
  secondary.stdout.pipe(secondaryLog);
  secondary.stderr.pipe(secondaryLog);
  children.push(secondary);
  const genesis = await rpc("chain_getBlockHash", [0]);
  await waitFor("secondary RPC with the same genesis", async () => await rpc("chain_getBlockHash", [0], 9959) === genesis);

  const finalizedHash = await rpc("chain_getFinalizedHead");
  const unfundedTarget = Number((await rpc("chain_getHeader", [finalizedHash])).number) - 10;
  const unfundedQueuePath = path.join(root, "unfunded-queue.json");
  const unfunded = spawnSync(relayer, [], {
    env: {
      ...process.env,
      DEVNET_WS_URL: "ws://127.0.0.1:9958",
      MFC_RELAYER_FALLBACK_WS_URLS: "ws://127.0.0.1:9959",
      MFC_RELAYER_SEED: "//Unfunded",
      MFC_RELAYER_ONCE: "1",
      MFC_RELAYER_START_TARGET: String(unfundedTarget),
      MFC_RELAYER_END_TARGET: String(unfundedTarget),
      MFC_RELAYER_QUEUE: unfundedQueuePath
    },
    encoding: "utf8",
    timeout: 30_000,
    maxBuffer: 16 * 1024 * 1024
  });
  assert.notEqual(unfunded.status, 0, `${unfunded.stdout}\n${unfunded.stderr}`);
  assert.match(unfunded.stderr, /validator_relay_insufficient_fees=true/);
  assert.match(unfunded.stderr, /validator_relay_fatal_error=true/);
  assert.doesNotMatch(unfunded.stdout, /validator_relay_rpc_connected=true endpoint=ws:\/\/127.0.0.1:9959/);
  const unfundedQueue = JSON.parse(await fs.readFile(unfundedQueuePath, "utf8"));
  assert.equal(unfundedQueue.next_target, unfundedTarget + 1);
  assert.deepEqual(unfundedQueue.pending.map(entry => entry.target), [unfundedTarget]);

  const failover = spawn(relayer, [], {
    env: {
      ...process.env,
      DEVNET_WS_URL: "ws://127.0.0.1:9958",
      MFC_RELAYER_FALLBACK_WS_URLS: "ws://127.0.0.1:9959",
      MFC_RELAYER_START_TARGET: "4000000000",
      MFC_RELAYER_QUEUE: path.join(root, "failover-queue.json")
    },
    stdio: ["ignore", "pipe", "pipe"]
  });
  let failoverOutput = "";
  failover.stdout.on("data", chunk => { failoverOutput += chunk; });
  failover.stderr.on("data", chunk => { failoverOutput += chunk; });
  try {
    await waitFor("primary RPC connection", () => failoverOutput.includes("validator_relay_rpc_connected=true endpoint=ws://127.0.0.1:9958"), 20_000);
    await stopChild(child);
    await waitFor("fallback RPC connection after primary shutdown", () => failoverOutput.includes("validator_relay_rpc_connected=true endpoint=ws://127.0.0.1:9959"), 20_000)
      .catch(error => { throw new Error(`${error.message}\n${failoverOutput}`); });
    assert.equal(failover.exitCode, null, failoverOutput);
  } finally {
    await stopChild(failover);
  }
  const failoverQueue = JSON.parse(await fs.readFile(path.join(root, "failover-queue.json"), "utf8"));
  assert.equal(failoverQueue.next_target, 4_000_000_000);
  assert.equal(failoverQueue.pending.length, 0);

  console.log(first.trim());
  console.log(claim.trim());
  console.log(JSON.stringify({ durableRelayerQueue: true, restartSafe: true, liveFailover: true, paymentFailClosed: true, totals }, null, 2));
} catch (error) {
  console.error(error);
  console.error(`Node logs: ${root}`);
  process.exitCode = 1;
} finally {
  await stopAll();
}
