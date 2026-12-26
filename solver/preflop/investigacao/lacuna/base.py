"""Reimplementação em Python (numpy) do jogo de pré-flop do solver, para medir a lacuna de
conservação de forma independente do Rust (o motor com o bunching em `cfr.rs` reproduz o
protótipo `bunching.py` a 1e-6).

- tabelas: equity-hu.bin e equity-3.bin (mesmo formato do Rust)
- árvore: reconstruída da saída de `preflop-arvore --nos` + a config
- ModeloPares: o modelo do motor (cfr.rs + jogo.rs): removal herói contra cada adversário
- ModeloExato3: distribuição conjunta exata das 3 mãos (tabela `trios`), só para 3 jogadores
- dcfr: o mesmo DCFR do cfr.rs (α 1,5, β 0,5 no negativo, γ 2), alternado
"""
import json, re, struct
import numpy as np

N = 169
import os
AQUI = os.path.dirname(os.path.abspath(__file__))
PREFLOP = os.path.normpath(os.path.join(AQUI, "..", ".."))
DADOS = os.path.join(PREFLOP, "dados")
CONFIG = os.path.join(PREFLOP, "config")
SOLUCAO_R0 = os.path.join(PREFLOP, "saida", "6max-r0.json")
# entradas que não são da produção (configs a 3, saídas de `preflop-arvore --nos`) e tudo o que
# os scripts gravam (fora do git)
S = os.path.join(AQUI, "trabalho")


def arvore(nome):
    """Árvore da config `nome` (de preflop/config ou de trabalho/) com os nós de
    `trabalho/nos-<nome>.txt` (gerado por `preflop-arvore <config> --nos`)."""
    cfg = os.path.join(CONFIG, nome + ".json")
    if not os.path.exists(cfg):
        cfg = os.path.join(S, nome + ".json")
    return ler_arvore(cfg, os.path.join(S, f"nos-{nome}.txt"))


def n_combos(c):
    i, j = divmod(c, 13)
    return 6 if i == j else (4 if i < j else 12)


COMBOS = np.array([n_combos(c) for c in range(N)], float)
PRIOR = COMBOS / 1326.0
RANKS = "AKQJT98765432"
CLASSES = []
for c in range(N):
    i, j = divmod(c, 13)
    CLASSES.append(RANKS[i] * 2 if i == j else (RANKS[i] + RANKS[j] + "s" if i < j else RANKS[j] + RANKS[i] + "o"))


def ler_hu():
    d = open(f"{DADOS}/equity-hu.bin", "rb").read()
    n2 = N * N
    corpo = d[8:-8]
    pares = np.frombuffer(corpo[4:4 + 2 * n2], dtype="<u2").astype(float).reshape(N, N)
    eqraw = np.frombuffer(corpo[4 + 2 * n2:4 + 6 * n2], dtype="<f4").astype(float).reshape(N, N)
    eq = np.full((N, N), 0.5)
    iu = np.triu_indices(N, 1)
    eq[iu] = eqraw[iu]
    eq[(iu[1], iu[0])] = 1.0 - eqraw[iu]
    return pares, eq


_T3 = {}


def ler_3():
    if _T3:
        return _T3["eq0"], _T3["trios"]
    d = open(f"{DADOS}/equity-3.bin", "rb").read()
    n3 = N ** 3
    corpo = d[8:-8]
    eq = np.frombuffer(corpo[16:16 + 12 * n3], dtype="<f4").reshape(n3, 3)
    trios = np.frombuffer(corpo[16 + 12 * n3:16 + 14 * n3], dtype="<u2")
    _T3["eq0"] = eq[:, 0].astype(np.float64).reshape(N, N, N)
    _T3["trios"] = trios.astype(np.float64).reshape(N, N, N)
    return _T3["eq0"], _T3["trios"]


# ---------------------------------------------------------------- árvore

class Arvore:
    pass


def ler_arvore(config_path, nos_path):
    c = json.load(open(config_path))
    pos = c["posicoes"]
    n = len(pos)
    stack = int(round(c["stack_bb"] * 10))
    linhas = open(nos_path, encoding="utf-8").read().splitlines()
    nos = []
    rx = re.compile(r"^[^:]*:(.*)\|(\S+) (\[.*\])$")
    for l in linhas:
        m = rx.match(l)
        if not m:
            continue
        nos.append((m.group(1), pos.index(m.group(2)), json.loads(m.group(3))))
    idx = {(l, p): i for i, (l, p, _) in enumerate(nos)}
    a = Arvore()
    a.config, a.pos, a.n, a.stack = c, pos, n, stack
    a.taxa, a.teto = c["rake"]["taxa"], c["rake"]["teto_bb"] * 10
    a.nos = []  # dict: jogador, acoes, filhos [('no', i) | ('folha', k)], investido (bb, do jogador), linha
    a.folhas = []  # dict: tipo, jogadores, pote (fichas), investido (fichas, lista)
    a.nos = [None] * len(nos)

    def ultimo_ator(linha):
        if not linha:
            return None
        return pos.index(linha.split(", ")[-1].split(" ")[0])

    def proximo(linha, p):
        u = ultimo_ator(linha)
        if u is None:
            cand = range(p + 1, n)
        else:
            cand = []
            q = (p + 1) % n
            while q != u:
                cand.append(q)
                q = (q + 1) % n
        for q in cand:
            if (linha, q) in idx:
                return idx[(linha, q)]
        return None

    def expandir(i, inv, ativo):
        linha, p, acoes = nos[i]
        filhos = []
        for rot in acoes:
            inv2, at2 = list(inv), list(ativo)
            l2 = linha
            if rot == "fold":
                at2[p] = False
            else:
                if rot == "check":
                    pass
                elif rot == "call":
                    inv2[p] = max(inv2)
                elif rot.startswith("limp"):
                    inv2[p] = int(round(float(rot.split()[1]) * 10))
                elif rot.startswith("raise"):
                    inv2[p] = int(round(float(rot.split()[1]) * 10))
                elif rot.startswith("allin"):
                    inv2[p] = stack
                else:
                    raise ValueError(rot)
                l2 = (linha + ", " if linha else "") + f"{pos[p]} {rot}"
            j = proximo(l2, p)
            if j is not None:
                expandir(j, inv2, at2)
                filhos.append(("no", j))
            else:
                ativos = [q for q in range(n) if at2[q]]
                pote = sum(inv2)
                if len(ativos) == 1:
                    tipo = "fold"
                elif any(inv2[q] >= stack for q in ativos):
                    tipo = "allin"
                else:
                    tipo = "flop"
                a.folhas.append(dict(tipo=tipo, jogadores=ativos, pote=pote, investido=inv2, linha=l2))
                filhos.append(("folha", len(a.folhas) - 1))
        a.nos[i] = dict(jogador=p, acoes=acoes, filhos=filhos, investido=inv[p] / 10.0, linha=linha,
                        fold=acoes.index("fold") if "fold" in acoes else None)

    inv0 = [0] * n
    inv0[n - 2], inv0[n - 1] = int(round(c["sb_bb"] * 10)), 10
    expandir(0, inv0, [True] * n)
    assert all(x is not None for x in a.nos), "nó não alcançado"
    return a


def rake_allin(a, pote):
    return min(a.taxa * pote, a.teto)


def uniforme(a):
    return [np.full((len(no["acoes"]), N), 1.0 / len(no["acoes"])) for no in a.nos]


def artificial(a):
    """A estratégia artificial do teste `conservacao` (dependente da mão)."""
    e = []
    x = (np.arange(N) + 0.5) / N
    for no in a.nos:
        na = len(no["acoes"])
        s = np.empty((na, N))
        s[0] = x
        s[1:] = (1 - x) / (na - 1)
        e.append(s.astype(np.float32).astype(float))
    return e


def da_solucao(caminho, a):
    d = json.load(open(caminho))
    e = []
    for i, no in enumerate(a.nos):
        na = len(no["acoes"])
        e.append(np.array(d["estrategia"][i], dtype=np.float32).astype(float).reshape(na, N))
    return e, d


# ---------------------------------------------------------------- modelo de pares (o do motor)

class ModeloPares:
    """O motor do Rust: cfv(h) = prior(h) F(h) valor_folha(h); F = Π (q_fold · π_j) dos que deram
    fold; fold do herói = −investido · prior · F · Π (q_fh · π_ativos)."""

    def __init__(self, a, sem_fold=False, sem_heroi=False, rake=True, allin3_bug=True, R=None, m=1.0):
        pares, eq = ler_hu()
        self.a = a
        self.q = pares / (COMBOS[:, None] * 1225.0)
        self.eq = eq
        self.qe = self.q * eq
        semrem = np.tile(PRIOR, (N, 1))
        self.qf = semrem if sem_fold else self.q
        self.qfh = semrem if sem_heroi else self.q
        self.rake = rake
        self.allin3_bug = allin3_bug
        self.R = R  # função (folha, jogador) -> vetor R, ou None (R = 1)
        self.m = m
        self.t3 = None
        if any(len(f["jogadores"]) == 3 for f in a.folhas):
            eq0, trios = ler_3()
            tot = trios.sum(axis=(1, 2))
            self.t3 = trios / tot[:, None, None]
            self.te3 = self.t3 * eq0

    def liquido(self, f):
        pote = f["pote"]
        return (pote - (rake_allin(self.a, pote) if self.rake else 0.0)) / 10.0

    def valor_folha(self, k, j, alc):
        f = self.a.folhas[k]
        pote = f["pote"] / 10.0
        inv = f["investido"][j] / 10.0
        outros = [p for p in f["jogadores"] if p != j]
        if f["tipo"] == "fold":
            return np.full(N, pote - inv)
        K = self.liquido(f) if f["tipo"] == "allin" else pote
        r = np.ones(N) if (self.R is None or f["tipo"] == "allin") else self.R(k, j)
        if len(outros) == 1 or (f["tipo"] == "allin" and self.allin3_bug):
            o = outros[0]
            return K * r * (self.qe @ alc[o]) - inv * (self.q @ alc[o])
        pj, pk = alc[outros[0]], alc[outros[1]]
        s1 = (self.t3 @ pk) @ pj
        s2 = (self.te3 @ pk) @ pj
        mm = self.m if f["tipo"] == "flop" else 1.0
        return K * r * mm * s2 - inv * s1

    def folha(self, k, j, alc, fator, ativos):
        return self.valor_folha(k, j, alc) * PRIOR * fator

    def fold_heroi(self, i, j, alc, fator, ativos):
        g = np.ones(N)
        for o in range(self.a.n):
            if o != j and ativos[o]:
                g *= self.qfh @ alc[o]
        return -self.a.nos[i]["investido"] * PRIOR * fator * g

    def norma(self, i, j, alc, fator, ativos):
        g = np.ones(N)
        for o in range(self.a.n):
            if o != j and ativos[o]:
                g *= self.q @ alc[o]
        return PRIOR * fator * g

    def fator_fold(self, p, alc_p, fator):
        return fator * (self.qf @ alc_p)


# ---------------------------------------------------------------- modelo exato a 3

class ModeloExato3:
    """Distribuição conjunta exata das três mãos: J(h, x, y) = trios / total. Todos os jogadores
    veem a mesma J: a soma dos EVs é −rake esperado por construção."""

    def __init__(self, a, rake=True, m=1.0):
        assert a.n == 3
        pares, eq = ler_hu()
        eq0, trios = ler_3()
        self.a = a
        self.J = trios / trios.sum()
        self.eq = eq
        self.JE3 = self.J * eq0
        self.rake = rake
        self.m = m

    def liquido(self, f):
        pote = f["pote"]
        return (pote - (rake_allin(self.a, pote) if self.rake else 0.0)) / 10.0

    def _outros(self, j):
        return [o for o in range(3) if o != j]

    def folha(self, k, j, alc, fator, ativos):
        f = self.a.folhas[k]
        pote = f["pote"] / 10.0
        inv = f["investido"][j] / 10.0
        a_, b_ = self._outros(j)
        if f["tipo"] == "fold":
            return (pote - inv) * ((self.J @ alc[b_]) @ alc[a_])
        K = self.liquido(f) if f["tipo"] == "allin" else pote
        vivos = [p for p in f["jogadores"] if p != j]
        if len(vivos) == 1:
            v = vivos[0]
            morto = a_ if v == b_ else b_
            M = self.J @ alc[morto]  # [h, x]: Σ_y J(h, x, y) π_morto(y)
            return (M * (K * self.eq - inv)) @ alc[v]
        mm = self.m if f["tipo"] == "flop" else 1.0
        s1 = (self.J @ alc[b_]) @ alc[a_]
        s2 = (self.JE3 @ alc[b_]) @ alc[a_]
        return K * mm * s2 - inv * s1

    def fold_heroi(self, i, j, alc, fator, ativos):
        a_, b_ = self._outros(j)
        return -self.a.nos[i]["investido"] * ((self.J @ alc[b_]) @ alc[a_])

    def norma(self, i, j, alc, fator, ativos):
        a_, b_ = self._outros(j)
        return (self.J @ alc[b_]) @ alc[a_]

    def fator_fold(self, p, alc_p, fator):
        return fator


# ---------------------------------------------------------------- travessia e DCFR

def percorrer(mod, f, j, alc, fator, ativos, estr, modo, t=None, R=None, S_=None, captura=None):
    """modo: 'fixa' (estr é lista de arrays), 'br' (melhor resposta de j contra estr), 'treino'
    (regret matching em R, soma em S_)."""
    a = mod.a
    tipo, k = f
    if tipo == "folha":
        return mod.folha(k, j, alc, fator, ativos)
    i = k
    no = a.nos[i]
    na = len(no["acoes"])
    p = no["jogador"]
    if modo == "treino":
        r = np.maximum(R[i], 0)
        s = r.sum(axis=0)
        sigma = np.where(s > 0, r / np.where(s > 0, s, 1), 1.0 / na)
    else:
        sigma = estr[i]
    if p == j:
        cfv = []
        for ai, fi in enumerate(no["filhos"]):
            if ai == no["fold"]:
                cfv.append(mod.fold_heroi(i, j, alc, fator, ativos))
            else:
                cfv.append(percorrer(mod, fi, j, alc, fator, ativos, estr, modo, t, R, S_, captura))
        cfv = np.array(cfv)
        if modo == "br":
            valor = cfv.max(axis=0)
        else:
            valor = (sigma * cfv).sum(axis=0)
        if modo == "treino":
            ta = (t - 1) ** 1.5
            alpha = ta / (ta + 1)
            gamma = ((t - 1) / t) ** 2
            d = np.where(R[i] >= 0, alpha, 0.5)
            R[i] = R[i] * d + cfv - valor
            S_[i] = S_[i] * gamma + alc[j] * sigma
        if captura is not None and captura.get("no") == i:
            captura["cfv"] = cfv
            captura["norma"] = mod.norma(i, j, alc, fator, ativos)
        return valor
    valor = np.zeros(N)
    for ai, fi in enumerate(no["filhos"]):
        novo = list(alc)
        novo[p] = alc[p] * sigma[ai]
        if not novo[p].any():
            continue
        if ai == no["fold"]:
            at2 = list(ativos)
            at2[p] = False
            valor += percorrer(mod, fi, j, novo, mod.fator_fold(p, novo[p], fator), at2, estr, modo, t, R, S_, captura)
        else:
            valor += percorrer(mod, fi, j, novo, fator, ativos, estr, modo, t, R, S_, captura)
    return valor


def raiz(mod, j, estr, modo="fixa", **kw):
    n = mod.a.n
    return percorrer(mod, ("no", 0), j, [np.ones(N)] * n, np.ones(N), [True] * n, estr, modo, **kw)


def valores(mod, estr):
    return [raiz(mod, j, estr).sum() for j in range(mod.a.n)]


def ganhos_br(mod, estr):
    return [raiz(mod, j, estr, "br").sum() - raiz(mod, j, estr).sum() for j in range(mod.a.n)]


def prob_folhas(mod, estr, vista=0):
    """Probabilidade de cada folha vista de `vista` no modelo de pares (como o Rust, vista 0)."""
    a = mod.a
    out = np.zeros(len(a.folhas))

    def rec(f, alc):
        tipo, k = f
        if tipo == "folha":
            g = PRIOR * alc[vista]
            for p in range(a.n):
                if p != vista:
                    g = g * (mod.q @ alc[p])
            out[k] = g.sum()
            return
        no = a.nos[k]
        for ai, fi in enumerate(no["filhos"]):
            novo = list(alc)
            novo[no["jogador"]] = alc[no["jogador"]] * estr[k][ai]
            rec(fi, novo)

    rec(("no", 0), [np.ones(N)] * a.n)
    return out


def prob_folhas_exata3(mod, estr):
    a = mod.a
    out = np.zeros(len(a.folhas))

    def rec(f, alc):
        tipo, k = f
        if tipo == "folha":
            out[k] = np.einsum("hxy,h,x,y->", mod.J, alc[0], alc[1], alc[2])
            return
        no = a.nos[k]
        for ai, fi in enumerate(no["filhos"]):
            novo = list(alc)
            novo[no["jogador"]] = alc[no["jogador"]] * estr[k][ai]
            rec(fi, novo)

    rec(("no", 0), [np.ones(N)] * a.n)
    return out


def lacuna(mod, estr, probs=None):
    """Soma dos EVs da raiz + rake esperado dos all-ins (bb por mão)."""
    soma = sum(valores(mod, estr))
    if probs is None:
        probs = prob_folhas(mod, estr) if isinstance(mod, ModeloPares) else prob_folhas_exata3(mod, estr)
    rake = 0.0
    if getattr(mod, "rake", True):
        rake = sum(pr * rake_allin(mod.a, f["pote"]) / 10.0 for f, pr in zip(mod.a.folhas, probs) if f["tipo"] == "allin")
    return soma + rake


def media(S_, a):
    e = []
    for i, no in enumerate(a.nos):
        na = len(no["acoes"])
        tot = S_[i].sum(axis=0)
        e.append(np.where(tot > 0, S_[i] / np.where(tot > 0, tot, 1), 1.0 / na))
    return e


def dcfr(mod, iters, checar=100, log=print):
    a = mod.a
    R = [np.zeros((len(no["acoes"]), N)) for no in a.nos]
    S_ = [np.zeros((len(no["acoes"]), N)) for no in a.nos]
    for t in range(1, iters + 1):
        for j in range(a.n):
            raiz(mod, j, None, "treino", t=t, R=R, S_=S_)
        if t % checar == 0 or t == iters:
            e = media(S_, a)
            g = ganhos_br(mod, e)
            log(f"  it {t}: soma BR {100 * sum(g):.4f} bb/100 ({', '.join(f'{100 * x:.3f}' for x in g)})")
    return media(S_, a)


def ev_por_acao(mod, estr, i):
    """EV de cada ação dado que o jogador chega ao nó com a mão, relativo ao fold (como o Rust)."""
    no = mod.a.nos[i]
    cap = {"no": i}
    raiz(mod, no["jogador"], estr, captura=cap)
    if "cfv" not in cap:
        return None
    nm = cap["norma"]
    with np.errstate(invalid="ignore", divide="ignore"):
        return np.where(nm > 1e-300, cap["cfv"] / nm + no["investido"], np.nan)


def chegada(a, estr):
    """Alcance próprio de cada jogador em cada nó (produto da própria estratégia no caminho)."""
    out = [None] * len(a.nos)

    def rec(i, alc):
        out[i] = alc[a.nos[i]["jogador"]].copy()
        no = a.nos[i]
        for ai, (tipo, k) in enumerate(no["filhos"]):
            if tipo == "no":
                novo = list(alc)
                novo[no["jogador"]] = alc[no["jogador"]] * estr[i][ai]
                rec(k, novo)

    rec(0, [np.ones(N)] * a.n)
    return out


def freq_total(a, estr, i, cheg):
    w = COMBOS * cheg[i]
    if w.sum() == 0:
        return None
    return (estr[i] * w).sum(axis=1) / w.sum()
