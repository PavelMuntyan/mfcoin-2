#!/usr/bin/env python3
"""Difficulty-algorithm simulator for MFChain (SHA-256 PoW, 6 s target, GRANDPA finality).

Chain rules modelled from mfcoin-2 fe62999 / runtime 117:
  * block timestamp = max(wall clock, parent timestamp + 3 s)  (pallet_timestamp MinimumPeriod 3000 ms)
  * a block whose timestamp is more than 30 s ahead of the wall clock is rejected
    (MAX_TIMESTAMP_DRIFT_MILLIS), so nobody can extend a chain whose parent timestamp is
    more than 27 s in the future
  * CURRENT: every 60 blocks target *= clamp(elapsed / 360 s, 0.75, 1.25), elapsed from the
    runtime timestamps of the window (node/src/pow.rs retarget)
Difficulty D = expected hashes per block; hashrate H in hashes/s; time in seconds.
"""
import math, random, statistics as st, sys, json
from collections import deque

T = 6.0
MIN_PERIOD = 3.0
DRIFT = 30.0


class Current:
    name = "current (60-block window, x0.75..x1.25)"
    def __init__(self, d0):
        self.window = 60
    def next(self, chain):
        h = len(chain) - 1                    # parent height
        d = chain[-1]["d"]
        if h < self.window or h % self.window:
            return d
        elapsed = chain[-1]["ts"] - chain[-1 - self.window]["ts"]
        if elapsed <= 0:
            return d
        target = (1 / d) * elapsed / (self.window * T)
        target = min(max(target, (1 / d) * 0.75), (1 / d) * 1.25)
        return 1 / target


class Asert:
    def __init__(self, d0, half_life):
        self.tau = half_life
        self.name = f"ASERT half-life {int(half_life/60)} min"
        self.anchor = None
    def next(self, chain):
        if self.anchor is None:               # activation: anchor = current parent
            self.anchor = (len(chain) - 1, chain[-1]["ts"], chain[-1]["d"])
        ah, ats, ad = self.anchor
        h, ts = len(chain) - 1, chain[-1]["ts"]
        exponent = ((ts - ats) - T * (h - ah + 1)) / self.tau
        exponent = max(min(exponent, 60), -60)
        return ad / (2 ** exponent)


class Lwma:
    """Zawy LWMA-1: target = avg(target_N) * sum(i*solvetime_i) / (T * N(N+1)/2), solvetime in [-6T, 6T]."""
    def __init__(self, d0, n):
        self.n = n
        self.name = f"LWMA N={n}"
    def next(self, chain):
        n = self.n
        if len(chain) <= n + 1:
            return chain[-1]["d"]
        wsum, tsum = 0.0, 0.0
        for i in range(1, n + 1):
            b, p = chain[-n - 1 + i], chain[-n - 2 + i]
            stime = max(min(b["ts"] - p["ts"], 6 * T), -6 * T)
            wsum += i * stime
            tsum += 1 / b["d"]
        k = n * (n + 1) / 2 * T
        target = (tsum / n) * max(wsum, k / 10) / k
        return 1 / target


def run(algo_factory, schedule, hours, seed, attacker=None, d0=None, warmup_h=2):
    """schedule(t) -> honest hashrate; attacker = (share_fn(t), ts_offset) mines with ts = wall + offset."""
    rnd = random.Random(seed)
    h0 = schedule(0)
    d0 = d0 or h0 * T
    algo = algo_factory(d0)
    chain = [{"t": 0.0, "ts": 0.0, "d": d0, "att": False}]
    end = (hours + warmup_h) * 3600
    wall = 0.0
    activated = False
    while wall < end:
        parent = chain[-1]
        d = algo.next(chain) if activated else Current.next(Current(d0), chain)
        if not activated and wall >= warmup_h * 3600:
            activated = True
        # earliest time a child is valid: parent.ts + MIN_PERIOD <= wall + DRIFT
        start = max(wall, parent["ts"] + MIN_PERIOD - DRIFT)
        # integrate hashrate until accumulated work reaches D * Exp(1)
        need = d * rnd.expovariate(1.0)
        t = start
        step = 1.0
        while True:
            hon = schedule(t - warmup_h * 3600)
            att = attacker[0](t - warmup_h * 3600) * h0 if attacker else 0.0
            rate = hon + att
            if rate * step >= need:
                t += need / rate
                break
            need -= rate * step
            t += step
            if t > end + 3600:
                break
        hon = schedule(t - warmup_h * 3600)
        att = attacker[0](t - warmup_h * 3600) * h0 if attacker else 0.0
        is_att = attacker is not None and rnd.random() < att / (hon + att)
        offset = attacker[1] if is_att else 0.0
        ts = max(t + offset, parent["ts"] + MIN_PERIOD)
        ts = min(ts, t + DRIFT) if is_att else ts
        chain.append({"t": t, "ts": ts, "d": d, "att": is_att})
        wall = t
    return [b for b in chain if b["t"] >= warmup_h * 3600], warmup_h * 3600


def metrics(blocks, origin, h0, events):
    times = [b["t"] - origin for b in blocks]
    gaps = [b - a for a, b in zip(times, times[1:])]
    out = {"blocks": len(blocks), "mean_gap": st.mean(gaps), "p99_gap": sorted(gaps)[int(len(gaps) * .99)],
           "max_gap": max(gaps)}
    ds = [b["d"] / (h0 * T) for b in blocks]
    out["d_cv_steady"] = st.pstdev(ds[: len(ds) // 6]) / st.mean(ds[: len(ds) // 6]) if len(ds) > 60 else None
    for name, t0 in events:
        # recovery: first time after t0 when the mean of the next 60 gaps <= 9 s
        idx = next((i for i, x in enumerate(times) if x >= t0), None)
        rec = None
        if idx is not None:
            for j in range(idx, len(gaps) - 60):
                if st.mean(gaps[j:j + 60]) <= 9.0:
                    rec = times[j] - t0
                    break
        out[f"{name}_recovery_min"] = None if rec is None else rec / 60
        first_hour = [x for x in times if t0 <= x < t0 + 3600]
        out[f"{name}_blocks_first_hour"] = len(first_hour)
    return out


def main():
    seeds = int(sys.argv[1]) if len(sys.argv) > 1 else 8
    H = 12e9
    algos = [
        lambda d0: Current(d0),
        lambda d0: Asert(d0, 600), lambda d0: Asert(d0, 1800), lambda d0: Asert(d0, 3600),
        lambda d0: Lwma(d0, 60), lambda d0: Lwma(d0, 144),
    ]
    scenarios = {
        "steady": (lambda t: H, 6, None, []),
        "drop90": (lambda t: H * (0.1 if 3600 <= t < 6 * 3600 else 1.0), 9, None, [("drop", 3600), ("return", 6 * 3600)]),
        "drop95": (lambda t: H * (0.05 if 3600 <= t < 12 * 3600 else 1.0), 13, None, [("drop", 3600)]),
        "x10_join": (lambda t: H * (10.0 if t >= 3600 else 1.0), 4, None, [("join", 3600)]),
        "ts_attack30": (lambda t: H * 0.7, 6, (lambda t: 0.3, DRIFT), []),
    }
    res = {}
    for sname, (sched, hours, attacker, events) in scenarios.items():
        for af in algos:
            name = af(H * T).name
            rows = []
            for s in range(seeds):
                blocks, origin = run(af, sched, hours, seed=1000 + s, attacker=attacker)
                m = metrics(blocks, origin, H, events)
                if attacker:
                    m["attacker_block_share"] = sum(b["att"] for b in blocks) / len(blocks)
                    m["mean_d_rel"] = st.mean(b["d"] for b in blocks[len(blocks)//3:]) / (H * T)
                rows.append(m)
            agg = {}
            for k in rows[0]:
                vals = [r[k] for r in rows if r[k] is not None]
                agg[k] = (round(st.median(vals), 3) if vals else None, len(vals))
            res.setdefault(sname, {})[name] = agg
            print(sname, "|", name, "|", json.dumps({k: v[0] for k, v in agg.items()}), flush=True)
    json.dump(res, open("results.json", "w"), indent=1)


if __name__ == "__main__":
    main()
