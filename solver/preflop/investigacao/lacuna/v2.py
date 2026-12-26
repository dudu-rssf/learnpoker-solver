import numpy as np
from base import *

def R_semente(a):
    c = a.config
    ordem = c.get("ordem_pos_flop")
    if ordem:
        ordem = [a.pos.index(x) for x in ordem]
    else:
        n = a.n
        ordem = [n - 2, n - 1] + list(range(n - 2))
    rank = {p: k for k, p in enumerate(ordem)}
    def R(k, j):
        f = a.folhas[k]
        js = f["jogadores"]
        ip = max(js, key=lambda p: rank[p])
        return np.full(N, 1.0 if j == ip else 0.85)
    return R

class SemRemoval(ModeloPares):
    """Sem card removal nenhum (mãos independentes): a conjunta é a mesma para todos."""
    def __init__(self, a, **kw):
        super().__init__(a, sem_fold=True, sem_heroi=True, **kw)
        self.q = np.tile(PRIOR, (N, 1))
        self.qe = self.q * self.eq
        if self.t3 is not None:
            eq0, _ = ler_3()
            self.t3 = np.broadcast_to(np.outer(PRIOR, PRIOR), (N, N, N)).copy()
            self.te3 = self.t3 * eq0

print("== heads-up (teste-hu-20bb), estratégia artificial (depende da mão)")
a = arvore("teste-hu-20bb")
e = artificial(a)
print("  R = 1: lacuna", lacuna(ModeloPares(a), e), "bb/mão")
print("  R semente (0,85 OOP / 1,0 IP): soma + rake", lacuna(ModeloPares(a, R=R_semente(a)), e), "bb/mão")
eh = dcfr(ModeloPares(a), 300, checar=300, log=lambda s: print(" ", s))
print("  resolvida (300 it): lacuna", lacuna(ModeloPares(a), eh), "bb/mão")

print("== 6-max, estratégia da rodada 0")
a = arvore("6max")
e, d = da_solucao(SOLUCAO_R0, a)
pf = prob_folhas(ModeloPares(a), e)
print("  Σ prob das folhas (vista do UTG):", pf.sum())
casos = [
    ("modelo atual", ModeloPares(a)),
    ("(c) sem rake", ModeloPares(a, rake=False)),
    ("(b) sem removal nos que deram fold", ModeloPares(a, sem_fold=True)),
    ("(b) sem removal no fold do herói", ModeloPares(a, sem_heroi=True)),
    ("(b) sem removal nos dois", ModeloPares(a, sem_fold=True, sem_heroi=True)),
    ("(b) sem removal nenhum (mãos independentes)", SemRemoval(a)),
]
for nome, mod in casos:
    print(f"  {nome}: lacuna {100 * lacuna(mod, e):+.4f} bb/100")
mod = ModeloPares(a, R=R_semente(a))
print(f"  (a) R semente: soma + rake {100 * lacuna(mod, e):+.2f} bb/100 (com R = 1: {100*lacuna(ModeloPares(a), e):+.2f})")
print("  EV por posição, R semente (bb/100):", [round(100 * v, 1) for v in valores(mod, e)])

# probabilidade de cada folha vista de cada jogador
P = np.array([prob_folhas(ModeloPares(a), e, vista=i) for i in range(6)])
ordem = np.argsort(-P.mean(axis=0))[:8]
print("  folhas mais prováveis: P vista de UTG..BB (%)")
for k in ordem:
    f = a.folhas[k]
    print(f"   {f['linha'] or '(todos fold)'} [{f['tipo']}]: " + " ".join(f"{100*x:.3f}" for x in P[:, k]))
