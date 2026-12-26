"""Tabelas de ranges sintéticas para os testes: limpas (passam em todas as checagens) e com violações plantadas.

A força de cada classe é uma conta simples que respeita a dominância (par maior > menor, suited > offsuit, kicker maior
> menor com a mesma carta alta), e cada nó joga uma estratégia pura por limiar de força. Os números não são poker de
verdade: servem só para que cada checagem tenha um caso que passa e um que falha.
"""

from __future__ import annotations

import copy

from comum import CLASSES, POSICOES, RANKS, combos

VALOR = {r: 14 - i for i, r in enumerate(RANKS)}  # A = 14 ... 2 = 2


def forca(c: str) -> float:
    if len(c) == 2:
        return 3 * VALOR[c[0]] + 8
    h, l = VALOR[c[0]], VALOR[c[1]]
    g = h - l
    s = 2 * h + l + (3 if c[2] == "s" else 0) + max(0, 5 - g) * 0.8
    if h == 14 and l <= 5:
        s += 1.5  # wheel
    return s


ORDEM = sorted(CLASSES, key=forca, reverse=True)
TOTAL = 1326


def topo(pct: float) -> set[str]:
    """As classes mais fortes até somar pct dos combos."""
    out, soma = set(), 0
    for c in ORDEM:
        if soma >= pct * TOTAL:
            break
        out.add(c)
        soma += combos(c)
    return out


def acao(ident: str) -> dict:
    if ident.startswith("raise-"):
        v = ident[6:]
        return {"id": ident, "rotulo": f"Raise {v.replace('.', ',')} bb", "valorBb": float(v)}
    if ident == "allin":
        return {"id": "allin", "rotulo": "All-in 100 bb", "valorBb": 100}
    return {"id": ident, "rotulo": ident.capitalize()}


def montar_no(formato: str, linha: str, jogador: str, acoes: list[str], camadas: list[set[str]], chegada=None) -> dict:
    """camadas[k] = classes que jogam a ação k+1 (da mais agressiva à passiva: a última ação ganha a sobra até o fold).

    acoes[0] é o fold (ou o check, num nó sem fold). EV: +1 na ação escolhida, −1 nas outras, fold 0.
    """
    tem_fold = acoes[0] == "fold"
    maos = {}
    for c in CLASSES:
        k_escolhida = 0
        for k, camada in enumerate(camadas):
            if c in camada:
                k_escolhida = len(acoes) - 1 - k
                break
        freq = [0.0] * len(acoes)
        freq[k_escolhida] = 1.0
        ev = [(1.0 if k == k_escolhida else -1.0) for k in range(len(acoes))]
        if tem_fold:
            ev[0] = 0.0
            if k_escolhida == 0:
                ev = [0.0] + [-1.0] * (len(acoes) - 1)
        m = {"freq": freq, "evBb": ev}
        if chegada is not None:
            m["chegada"] = chegada(c)
        maos[c] = m
    no = {"id": f"{formato}:{linha}|{jogador}", "linha": linha, "jogador": jogador, "acoes": [acao(a) for a in acoes], "maos": maos}
    no["freqTotal"] = calc_totais(no)
    return no


def calc_totais(no: dict) -> list[float]:
    n = len(no["acoes"])
    soma, w_tot = [0.0] * n, 0.0
    for c, m in no["maos"].items():
        w = combos(c) * m.get("chegada", 1.0)
        w_tot += w
        for k in range(n):
            soma[k] += w * m["freq"][k]
    return [round(s / w_tot, 3) for s in soma]


RFI_6 = {"UTG": 0.16, "HJ": 0.19, "CO": 0.25, "BTN": 0.40, "SB": 0.45}
RFI_9 = {"UTG": 0.11, "UTG+1": 0.12, "MP": 0.14, "LJ": 0.16, "HJ": 0.19, "CO": 0.25, "BTN": 0.40, "SB": 0.45}
DEFESA_6 = {"UTG": 0.40, "HJ": 0.48, "CO": 0.55, "BTN": 0.70}
DEFESA_9 = {"UTG": 0.34, "UTG+1": 0.36, "MP": 0.38, "LJ": 0.40, "HJ": 0.48, "CO": 0.55, "BTN": 0.70}
EQUIV_6 = {"LJ": "UTG", "HJ": "HJ", "CO": "CO", "BTN": "BTN", "SB": "SB"}


def tabela(formato: str = "6max", rfi: dict | None = None, defesa: dict | None = None) -> dict:
    if rfi is None:
        rfi = RFI_6 if formato == "6max" else RFI_9
    if defesa is None:
        defesa = DEFESA_6 if formato == "6max" else DEFESA_9
    nos = []
    for pos, x in rfi.items():
        if pos == "SB":
            nos.append(montar_no(formato, "", "SB", ["fold", "limp", "raise-3"], [topo(0.15), topo(x)]))
        else:
            nos.append(montar_no(formato, "", pos, ["fold", "raise-2.5"], [topo(x)]))
    for pos in POSICOES[formato][:-2]:
        if pos in defesa:
            nos.append(montar_no(formato, f"{pos} raise 2.5", "BB", ["fold", "call", "raise-10"], [topo(0.05), topo(defesa[pos])]))
    # opener do UTG contra o 3-bet do BB: chegada = abriu ou não
    abriu = topo(rfi["UTG"])
    nos.append(montar_no(formato, "UTG raise 2.5, BB raise 10", "UTG", ["fold", "call", "raise-23"],
                         [topo(0.02), topo(0.06)], chegada=lambda c: 1.0 if c in abriu else 0.0))
    nos.append(montar_no(formato, "SB limp", "BB", ["check", "raise-3.5"], [topo(0.35)]))
    t = {
        "formato": formato,
        "premissas": {"stackBb": 100, "ante": 0, "rake": "5% com teto de 3 bb, sem rake sem flop", "fonte": "teste",
                      "versaoSolver": "sintetico", "realizacao": "nenhuma", "exploitabilityBb100": 0},
        "nos": nos,
    }
    if formato == "9max":
        # isomorfia: os nós só com LJ em diante são os do 6-max com o LJ no lugar do UTG
        t6 = tabela("6max")
        ix6 = {n["id"]: n for n in t6["nos"]}
        for n in t["nos"]:
            id6 = None
            if n["linha"] == "" and n["jogador"] in EQUIV_6:
                id6 = f"6max:|{EQUIV_6[n['jogador']]}"
            elif n["jogador"] == "BB" and n["linha"].split(" ")[0] in EQUIV_6:
                id6 = f"6max:{EQUIV_6[n['linha'].split(' ')[0]]} {n['linha'].split(' ', 1)[1]}|BB"
            if id6 in ix6:
                n["maos"] = copy.deepcopy(ix6[id6]["maos"])
                n["freqTotal"] = list(ix6[id6]["freqTotal"])
    return t


def no_de(t: dict, id_no: str) -> dict:
    return next(n for n in t["nos"] if n["id"] == id_no)


def refazer_totais(t: dict) -> dict:
    for n in t["nos"]:
        n["freqTotal"] = calc_totais(n)
    return t
