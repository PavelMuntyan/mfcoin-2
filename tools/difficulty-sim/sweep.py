import sim, statistics as st, json
H=12e9
algos=[lambda d0: sim.Current(d0), lambda d0: sim.Asert(d0,300), lambda d0: sim.Asert(d0,600), lambda d0: sim.Lwma(d0,60), lambda d0: sim.Lwma(d0,144)]
def hop(t):  # pool with 2x base hashrate on 30 min, off 30 min
    return H*(3.0 if t>=0 and int(t//1800)%2==0 else 1.0)
sc={
 "steady": (lambda t:H, 6, None, []),
 "drop90": (lambda t: H*(0.1 if 3600<=t<6*3600 else 1.0), 8, None, [("drop",3600),("return",6*3600)]),
 "x10_join": (lambda t: H*(10.0 if t>=3600 else 1.0), 4, None, [("join",3600)]),
 "hop_2x_30min": (hop, 6, None, []),
 "ts_attack30": (lambda t:H*0.7, 6, (lambda t:0.3, 30.0), []),
}
for mp in (3.0, 1.0):
  sim.MIN_PERIOD=mp
  for sname,(sched,hours,att,ev) in sc.items():
    for af in algos:
      rows=[]
      for s in range(6):
        b,o=sim.run(af,sched,hours,3000+s,attacker=att)
        m=sim.metrics(b,o,H,ev)
        gaps=[y["t"]-x["t"] for x,y in zip(b,b[1:])]
        m["blocks_per_h"]=len(b)/hours
        if sname=="steady": m["d_cv"]=st.pstdev([x["d"] for x in b])/st.mean([x["d"] for x in b])
        if sname=="ts_attack30": m["d_rel_fair"]=st.mean(x["d"] for x in b[len(b)//3:])/(0.91*H*6)
        rows.append(m)
      keys=[k for k in rows[0] if k in ("blocks_per_h","p99_gap","max_gap","d_cv","d_rel_fair") or k.endswith("recovery_min") or k.endswith("first_hour")]
      agg={k: round(st.median([r[k] for r in rows if r[k] is not None]),2) if any(r[k] is not None for r in rows) else None for k in keys}
      print(f"minp={mp} {sname:13s} {af(H).name:42s} {json.dumps(agg)}", flush=True)
