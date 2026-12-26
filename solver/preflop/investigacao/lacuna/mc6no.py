"""EV exato (Monte Carlo sobre as mãos reais dos outros 5, herói vetorizado nas 169 classes) de
cada ação num nó, para uma estratégia fixa; o mesmo número que o app mostra (EV relativo ao fold)."""
import sys, time, pickle, json
import numpy as np
from base import *
from v2help import R_semente_folha

COMBO_CARTAS = []
COMBO_CLASSE = []
for c1 in range(52):
    for c2 in range(c1):
        COMBO_CARTAS.append((c1, c2))
COMBO_CARTAS = np.array(COMBO_CARTAS)
def _cls(c1, c2):
    r1, r2 = c1 // 4, c2 // 4
    alta, baixa = max(r1, r2), min(r1, r2)
    i, j = 12 - alta, 12 - baixa
    if alta == baixa: return 13 * i + i
    if c1 % 4 == c2 % 4: return 13 * i + j
    return 13 * j + i
COMBO_CLASSE = np.array([_cls(a, b) for a, b in COMBO_CARTAS])
IND = np.zeros((1326, N)); IND[np.arange(1326), COMBO_CLASSE] = 1.0

def caminho(a, alvo):
    pai = {}
    for i, no in enumerate(a.nos):
        for ai, (t, k) in enumerate(no["filhos"]):
            if t == "no":
                pai[k] = (i, ai)
    c = []
    x = alvo
    while x in pai:
        c.append(pai[x]); x = pai[x][0]
    return c[::-1]

def ev_no(a, e, alvo, n_lotes, D, R="rs", semente=7):
    rng = np.random.default_rng(semente + alvo)
    pares, eq = ler_hu(); eq0, _ = ler_3()
    rs = R_semente_folha(a)
    no = a.nos[alvo]; p = no["jogador"]; n = a.n
    outros = [q for q in range(n) if q != p]
    cam = caminho(a, alvo)
    na = len(no["acoes"])
    num = np.zeros((na, N)); den = np.zeros(N)
    lotes = []
    for _ in range(n_lotes):
        cartas = rng.random((D, 52)).argsort(axis=1)[:, :2 * len(outros)]
        cls = np.zeros((D, n), int)
        usado = np.zeros((D, 52), bool)
        for k, q in enumerate(outros):
            c1, c2 = cartas[:, 2 * k], cartas[:, 2 * k + 1]
            cls[:, q] = [_cls(x, y) for x, y in zip(c1, c2)] if False else _vcls(c1, c2)
            usado[np.arange(D), c1] = True; usado[np.arange(D), c2] = True
        livre = ~usado[:, COMBO_CARTAS[:, 0]] & ~usado[:, COMBO_CARTAS[:, 1]]
        w = livre.astype(float) @ IND  # (D, N): combos compatíveis de cada classe do herói
        rho = np.ones(D)
        for (i, ai) in cam:
            q = a.nos[i]["jogador"]
            if q != p:
                rho = rho * e[i][ai, cls[:, q]]
        base = w * rho[:, None]
        den += base.sum(axis=0)
        def rec(f, W):
            tipo, k = f
            if tipo == "folha":
                fo = a.folhas[k]
                pote = fo["pote"] / 10.0; inv = fo["investido"][p] / 10.0
                js = fo["jogadores"]
                if fo["tipo"] == "fold":
                    return (W * (pote - inv)).sum(axis=0)
                K = pote - rake_allin(a, fo["pote"]) / 10.0 if fo["tipo"] == "allin" else pote
                r = 1.0 if (fo["tipo"] == "allin" or R == "r1") else rs[k][p]
                vs = [q for q in js if q != p]
                if len(vs) == 1:
                    share = eq[:, cls[:, vs[0]]].T
                else:
                    share = eq0[:, cls[:, vs[0]], cls[:, vs[1]]].T
                return (W * (K * r * share - inv)).sum(axis=0)
            nd = a.nos[k]; q = nd["jogador"]
            tot = np.zeros(N)
            for ai, fi in enumerate(nd["filhos"]):
                if q == p:
                    W2 = W * e[k][ai][None, :]
                    if ai == nd["fold"]:
                        tot += (W2 * (-nd["investido"])).sum(axis=0); continue
                else:
                    W2 = W * e[k][ai, cls[:, q]][:, None]
                if W2.any():
                    tot += rec(fi, W2)
            return tot
        nl = np.zeros((na, N))
        for ai, fi in enumerate(no["filhos"]):
            if ai == no["fold"]:
                nl[ai] = (base * (-no["investido"])).sum(axis=0)
            else:
                nl[ai] = rec(fi, base)
        num += nl
        lotes.append((nl, base.sum(axis=0)))
    with np.errstate(invalid="ignore", divide="ignore"):
        ev = num / den + no["investido"]
        # erro padrão pelo método das médias de lote (razão): resíduos nl - ev·dl
        res = np.array([nl - (ev - no["investido"]) * dl for nl, dl in lotes])
        ep = np.sqrt((res ** 2).sum(axis=0)) / den
    return ev, ep

def _vcls(c1, c2):
    r1, r2 = c1 // 4, c2 // 4
    alta, baixa = np.maximum(r1, r2), np.minimum(r1, r2)
    i, j = 12 - alta, 12 - baixa
    return np.where(alta == baixa, 13 * i + i, np.where(c1 % 4 == c2 % 4, 13 * i + j, 13 * j + i))

if __name__ == "__main__":
    n_lotes, D = int(sys.argv[1]), int(sys.argv[2])
    ids = sys.argv[3:]
    a = arvore("6max")
    e, d = da_solucao(SOLUCAO_R0, a)
    out = {}
    for ident in ids:
        i = d["nos"].index(ident)
        t0 = time.time()
        out[ident] = ev_no(a, e, i, n_lotes, D)
        print(ident, f"{time.time()-t0:.0f} s", flush=True)
        pickle.dump(out, open(f"{S}/mc6no-{sys.argv[0][-1]}-{ids[0].replace(':','_').replace('|','_').replace(' ','_').replace(',','')}.pkl", "wb"))
