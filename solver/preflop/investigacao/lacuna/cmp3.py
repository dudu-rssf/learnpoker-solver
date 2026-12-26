import sys, pickle
import numpy as np
from base import *
from bunching import ModeloBunching
cfg = sys.argv[1]
modelos = sys.argv[2:]
a = arvore(f"{cfg}")
mx = ModeloExato3(a)
ctor = {
    "pares": lambda: ModeloPares(a, allin3_bug=False),
    "pares-bug": lambda: ModeloPares(a, allin3_bug=True),
    "bunching": lambda: ModeloBunching(a, allin3_bug=False),
    "semfold": lambda: ModeloPares(a, sem_fold=True, allin3_bug=False),
    "semfold-semheroi": lambda: ModeloPares(a, sem_fold=True, sem_heroi=True, allin3_bug=False),
    "exato": lambda: mx,
}
ex = pickle.load(open(f"{S}/estr-{cfg}-exato.pkl", "rb"))
chx = chegada(a, ex)
evx = [ev_por_acao(mx, ex, i) for i in range(len(a.nos))]
print(f"{cfg}: exato, ganho de BR no jogo exato {100*sum(ganhos_br(mx, ex)):.4f} bb/100; lacuna {100*lacuna(mx, ex):+.4f}")
print("  EV por posição (bb/100) exato:", [round(100 * v, 2) for v in valores(mx, ex)])
for nome in modelos:
    mod = ctor[nome]()
    e = pickle.load(open(f"{S}/estr-{cfg}-{nome}.pkl", "rb"))
    ch = chegada(a, e)
    gx = ganhos_br(mx, e)
    print(f"== {nome}: lacuna no próprio modelo {100*lacuna(mod, e):+.3f} bb/100; ganho de BR no jogo exato contra esta estratégia {100*sum(gx):.3f} bb/100 ({', '.join(f'{100*x:.3f}' for x in gx)})")
    print("   EV por posição no próprio modelo:", [round(100 * v, 2) for v in valores(mod, e)], " no jogo exato:", [round(100 * v, 2) for v in valores(mx, e)])
    piores = []
    dfreq_all, dcls_all, dev_all = [], [], []
    for i, no in enumerate(a.nos):
        fx, fm = freq_total(a, ex, i, chx), freq_total(a, e, i, ch)
        if fx is None or fm is None:
            continue
        df = np.abs(fx - fm).max()
        ok = (chx[i] >= 0.005) & (ch[i] >= 0.005)
        dc = np.abs(ex[i] - e[i])[:, ok].max() if ok.any() else 0
        dfreq_all.append(df)
        dcls_all.append(dc)
        evm = ev_por_acao(mod, e, i)
        if evm is not None and evx[i] is not None:
            okv = ok & np.all(np.isfinite(evm), axis=0) & np.all(np.isfinite(evx[i]), axis=0)
            if okv.any():
                d = np.abs(evm - evx[i])[:, okv]
                w = (COMBOS * chx[i])[okv]
                dev_all.append((d.max(), (d.max(axis=0) * w).sum() / w.sum()))
        piores.append((df, f"{no['linha'] or '(início)'}|{a.pos[no['jogador']]}", fm, fx, dc))
    piores.sort(key=lambda x: -x[0])
    print(f"   frequência total: Δ máx {max(dfreq_all):.3f}, média dos nós {np.mean(dfreq_all):.3f}; Δ por classe (alcance ≥ 0,005) máx {max(dcls_all):.3f}")
    if dev_all:
        print(f"   EV por mão (bb, relativo ao fold): Δ máx {max(x[0] for x in dev_all):.3f}, média ponderada por combos×alcance {np.mean([x[1] for x in dev_all]):.3f}")
    for df, nm, fm, fx, dc in piores[:6]:
        print(f"     {nm} {a.nos[[f'{n2['linha'] or '(início)'}|{a.pos[n2['jogador']]}' for n2 in a.nos].index(nm)]['acoes']}: modelo {np.round(fm,3)} exato {np.round(fx,3)} (Δ classe máx {dc:.2f})")
