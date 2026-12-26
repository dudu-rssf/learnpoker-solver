import json, pickle
import numpy as np
from base import *
from bunching import ModeloBunching
from v2help import R_semente
a = arvore("6max")
r0, d = da_solucao(SOLUCAO_R0, a)
ep = pickle.load(open(f"{S}/estr6-pares.pkl", "rb"))
eb = pickle.load(open(f"{S}/estr6-bunching.pkl", "rb"))
mp, mb = ModeloPares(a, R=R_semente(a)), ModeloBunching(a, R=R_semente(a))
mp1, mb1 = ModeloPares(a), ModeloBunching(a)
print("lacuna (R = 1): r0 Rust no modelo atual", round(100*lacuna(mp1, r0), 3), "| pares Python", round(100*lacuna(mp1, ep), 3),
      "| solução bunching no modelo bunching", round(100*lacuna(mb1, eb), 3), "| no modelo atual", round(100*lacuna(mp1, eb), 3))
print("EV por posição (R semente, bb/100): r0", [round(100*x, 2) for x in valores(mp, r0)], "| bunching", [round(100*x, 2) for x in valores(mb, eb)])
ids = json.load(open(f"{CONFIG}/nos-curados-6max.json"))
c0, cp, cb = chegada(a, r0), chegada(a, ep), chegada(a, eb)
rows = []
for ident in ids:
    i = d["nos"].index(ident)
    f0, fp, fb = freq_total(a, r0, i, c0), freq_total(a, ep, i, cp), freq_total(a, eb, i, cb)
    ok = (c0[i] >= 0.005) & (cb[i] >= 0.005)
    dcl = np.abs(eb[i] - r0[i])[:, ok]
    w = COMBOS[ok] * c0[i][ok]
    dcl_med = (dcl.max(axis=0) * w).sum() / w.sum() if ok.any() else 0
    rows.append((np.abs(fb - f0).max(), ident, a.nos[i]["acoes"], f0, fp, fb, np.abs(fp - f0).max(), dcl_med))
rows.sort(key=lambda x: -x[0])
print("Δ freq total máx: bunching − r0 média", round(np.mean([r[0] for r in rows]), 4), "máx", round(max(r[0] for r in rows), 3),
      "| ruído (pares Python − r0) média", round(np.mean([r[6] for r in rows]), 4), "máx", round(max(r[6] for r in rows), 3))
for r in rows:
    print(f"{r[1]} {r[2]}: r0 {np.round(r[3],3)} | pares Py {np.round(r[4],3)} | bunching {np.round(r[5],3)} | Δ classe médio {r[7]:.3f}")
