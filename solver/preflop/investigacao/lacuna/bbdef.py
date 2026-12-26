import numpy as np
from base import *
from v2help import R_semente_folha
a = arvore("6max")
e, d = da_solucao(SOLUCAO_R0, a)
i = d["nos"].index("6max:BTN raise 2.5|BB")
no = a.nos[i]
print("nó", no["acoes"], "investido do BB no nó", no["investido"])
# folha do call
k = [k for t, k in [no["filhos"][1]]][0]
f = a.folhas[k]
print("folha do call:", f["linha"], f["tipo"], "pote", f["pote"] / 10, "investido", [x / 10 for x in f["investido"]])
ch = chegada(a, e)
w = COMBOS * ch[i]
print("estratégia r0 (fold, call, raise):", np.round((e[i] * w).sum(axis=1) / w.sum(), 3))
# 1) teste mínimo: R = 1, sem rake: EV(call) − EV(fold) = 5,5 · eq − 1,5, eq contra o range do BTN com removal
mod = ModeloPares(a, rake=False)
ev = ev_por_acao(mod, e, i)
pares, eq = ler_hu()
q = pares / (COMBOS[:, None] * 1225)
# range do BTN que chega aqui: alcance próprio do BTN no nó dele vezes o raise
iB = d["nos"].index("6max:|BTN")
piB = ch[iB] * e[iB][1]
for nome in ["AA", "KTo", "72o", "J4s", "T2o"]:
    h = CLASSES.index(nome)
    eqh = (q[h] * piB * eq[h]).sum() / (q[h] * piB).sum()
    print(f"  {nome}: EV call no motor {ev[1][h]:+.4f} | à mão 5,5·eq − 1,5 = {5.5 * eqh - 1.5:+.4f} (eq {eqh:.3f})")
# 2) quanto o R constante do OOP muda a defesa (melhor resposta do BB, os outros fixos na r0)
rs = R_semente_folha(a)
for roop in [1.0, 0.85, 0.75, 0.65, 0.55]:
    R = lambda kk, j, roop=roop: np.full(N, 1.0 if rs[kk][j] == 1.0 else roop)
    evr = ev_por_acao(ModeloPares(a, R=R), e, i)
    b = np.nanargmax(evr, axis=0)
    fr = [(w * (b == x)).sum() / w.sum() for x in range(3)]
    print(f"  R do OOP = {roop}: melhor resposta do BB fold {fr[0]:.3f}, call {fr[1]:.3f}, 3-bet {fr[2]:.3f}; break-even do call {1.5/(5.5*roop):.3f} de equity")
