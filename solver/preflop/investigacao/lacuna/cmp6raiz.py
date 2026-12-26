import pickle
import numpy as np
from base import *
from v2help import R_semente
out = pickle.load(open(f"{S}/mc6-r0-2000000.pkl", "rb"))
a = arvore("6max")
e, d = da_solucao(SOLUCAO_R0, a)
for key, mod in [("r1", ModeloPares(a)), ("rs", ModeloPares(a, R=R_semente(a)))]:
    vp = np.array([raiz(mod, j, e) for j in range(6)])  # cfv por classe (com prior)
    evp = vp.sum(axis=1)
    o = out[key]
    print(key, "posição: modelo | exato ± ep (bb/100)")
    for j in range(6):
        print(f"  {a.pos[j]}: {100*evp[j]:+.2f} | {100*o['ev_pos'][j]:+.2f} ± {100*o['ep_pos'][j]:.2f}")
    print(f"  soma + rake: modelo {100*(evp.sum()+0):+.2f} (lacuna {100*lacuna(mod,e):+.2f}) | exato {100*(o['ev_pos'].sum()+out['rake']):+.4f}")
    # EV por classe na raiz (bb por mão com a classe)
    evc = vp / PRIOR
    dif = o["ev_classe"] - evc
    print("  EV por classe na raiz, exato − modelo (bb): média ponderada por combos |Δ|:",
          [round(float((np.abs(dif[j]) * COMBOS).sum() / COMBOS.sum()), 3) for j in range(6)])
    for j in range(6):
        k = np.argsort(-np.abs(dif[j]))[:3]
        print("   ", a.pos[j], [(CLASSES[x], round(float(dif[j][x]), 3), int(o is None or out['cont'][j][x])) for x in k])
# probabilidade das folhas: exata contra a vista de cada jogador
Pv = np.array([prob_folhas(ModeloPares(a), e, vista=i) for i in range(6)])
pz = out["pz"]
ordem = np.argsort(-pz)[:8]
print("folhas mais prováveis: exata (MC) | vista de UTG..BB (%)")
for k in ordem:
    f = a.folhas[k]
    print(f"  {f['linha'] or '(todos fold)'}: {100*pz[k]:.3f} | " + " ".join(f"{100*x:.3f}" for x in Pv[:, k]))
