import glob, pickle, json
import numpy as np
from base import *
P = pickle.load(open(f"{S}/evpares6.pkl", "rb"))
X = {}
for f in glob.glob(f"{S}/mc6no-y-*.pkl"):
    X.update(pickle.load(open(f, "rb")))
ids = [i for i in json.load(open(f"{CONFIG}/nos-curados-6max.json")) if i in X]
linhas = []
tot = dict(w=0, dabs=0, flip=0, regx=0, regp=0, sig=0)
for ident in ids:
    p = P[ident]; evx, ep = X[ident]
    ev, ch, s = p["ev"], p["cheg"], p["estr"]
    ok = (ch >= 0.005) & np.all(np.isfinite(ev), axis=0) & np.all(np.isfinite(evx), axis=0)
    w = COMBOS * ch * ok
    W = w.sum()
    if W == 0:
        continue
    d = evx - ev
    dabs = (np.abs(d).max(axis=0) * w).sum() / W                    # |Δ EV| da ação mais afetada, média
    sig = ((np.abs(d) > 3 * ep).any(axis=0) * w).sum() / W              # fração com Δ acima de 3 erros padrão
    regx = ((evx.max(axis=0) - (s * evx).sum(axis=0)) * w).sum() / W    # quanto a estratégia atual perde no exato
    regp = ((ev.max(axis=0) - (s * ev).sum(axis=0)) * w).sum() / W      # o mesmo no próprio modelo (≈ 0)
    # combos em que a melhor ação no exato é outra, com margem acima de 3 erros padrão
    bx = evx.argmax(axis=0)
    usada = s.argmax(axis=0)
    margem = evx[bx, np.arange(N)] - evx[usada, np.arange(N)]
    epm = np.sqrt(ep[bx, np.arange(N)] ** 2 + ep[usada, np.arange(N)] ** 2)
    flip = (((bx != usada) & (margem > 3 * epm) & (margem > 0.02)) * w).sum() / W
    ep_med = (ep.max(axis=0) * w).sum() / W
    linhas.append((ident, p["acoes"], dabs, sig, regx, regp, flip, ep_med, (d * w).sum(axis=1) / W))
    for k, v in [("w", 1), ("dabs", dabs), ("flip", flip), ("regx", regx), ("regp", regp), ("sig", sig)]:
        tot[k] += v
n = tot["w"]
print(f"{n} nós curados. Média por nó: |ΔEV| {tot['dabs']/n:.3f} bb, fração com Δ significativo {tot['sig']/n:.2f}, perda da estratégia atual no exato {tot['regx']/n:.4f} bb (no próprio modelo {tot['regp']/n:.4f}), combos que trocariam de ação {tot['flip']/n:.3f}")
linhas.sort(key=lambda x: -x[4])
print("nó | ações | |ΔEV| médio (bb) | erro padrão médio | perda no exato | perda no modelo | fração que troca | ΔEV médio por ação (exato − modelo)")
for l in linhas:
    print(f"{l[0]} | {l[1]} | {l[2]:.3f} | {l[7]:.3f} | {l[4]:.4f} | {l[5]:.4f} | {l[6]:.3f} | {np.round(l[8], 3)}")
