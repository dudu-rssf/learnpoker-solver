import glob, pickle, json
import numpy as np
from base import *
P = pickle.load(open(f"{S}/evpares6.pkl", "rb"))
B = pickle.load(open(f"{S}/evbunch6.pkl", "rb"))
X = {}
for f in glob.glob(f"{S}/mc6no-y-*.pkl"):
    X.update(pickle.load(open(f, "rb")))
ids = json.load(open(f"{CONFIG}/nos-curados-6max.json"))
tot = {"pares": [], "bunching": []}
for ident in ids:
    evx, ep = X[ident]
    p = P[ident]
    ch, s = p["cheg"], p["estr"]
    w = COMBOS * ch * (ch >= 0.005)
    def br(E):
        b = np.nanargmax(np.where(np.isfinite(E), E, -1e9), axis=0)
        return np.array([(w * (b == k)).sum() for k in range(len(p["acoes"]))]) / w.sum()
    precisa = ep.max(axis=0)
    okp = (w > 0) & np.all(np.isfinite(evx), axis=0) & (precisa < 0.05)  # só onde o MC é preciso
    linha = f"{ident}: estratégia {np.round((s*w).sum(axis=1)/w.sum(),3)} | MR pares {np.round(br(p['ev']),3)} | MR bunching {np.round(br(B[ident]['ev']),3)} | MR exato {np.round(br(evx),3)}"
    for nome, M in [("pares", p["ev"]), ("bunching", B[ident]["ev"])]:
        if okp.any():
            d = np.abs(M - evx)[:, okp].max(axis=0)
            tot[nome].append(((d * w[okp]).sum() / w[okp].sum(), d.max()))
            linha += f" | {nome} |ΔEV| {tot[nome][-1][0]:.3f} (máx {tot[nome][-1][1]:.2f})"
    print(linha)
for nome in tot:
    t = np.array(tot[nome])
    print(nome, f"nós com MC preciso: {len(t)}; |ΔEV| médio {t[:,0].mean():.4f} bb, máximo {t[:,1].max():.3f} bb")
