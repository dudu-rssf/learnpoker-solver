"""Leitura das tabelas de ranges (<formato>.json, a saída do preflop-exportar) e contas comuns às ferramentas de validação.

O formato: `nos[]` com `id` (`<formato>:<linha>|<jogador>`), `acoes[]` (ids fold, check,
call, limp, allin, raise-<v>), `maos[classe] = { freq, evBb, chegada? }` com as listas na ordem de `acoes`, e `freqTotal`.
O peso de uma mão num nó é combos × chegada, a mesma conta que o leitor da tabela faz.
"""

from __future__ import annotations

import json
import re
from pathlib import Path

RANKS = "AKQJT98765432"
POSICOES = {
    "6max": ["UTG", "HJ", "CO", "BTN", "SB", "BB"],
    "9max": ["UTG", "UTG+1", "MP", "LJ", "HJ", "CO", "BTN", "SB", "BB"],
}
# Chegada mínima para a estratégia de uma mão contar (abaixo de 0,005 a saída grava 0 e a estratégia é ruído).
CHEGADA_MIN = 0.005


def classe_em(i: int, j: int) -> str:
    """Classe da célula (i, j) da grade 13 × 13: i == j par, i < j suited, i > j offsuit (a mesma ordem do solver)."""
    if i == j:
        return RANKS[i] * 2
    if i < j:
        return RANKS[i] + RANKS[j] + "s"
    return RANKS[j] + RANKS[i] + "o"


CLASSES: list[str] = [classe_em(k // 13, k % 13) for k in range(169)]
INDICE = {c: k for k, c in enumerate(CLASSES)}


def combos(classe: str) -> int:
    if len(classe) == 2:
        return 6
    return 4 if classe[2] == "s" else 12


def carregar(caminho: str | Path) -> dict:
    with open(caminho, encoding="utf-8") as f:
        t = json.load(f)
    if not isinstance(t, dict) or t.get("formato") not in POSICOES or not isinstance(t.get("nos"), list):
        raise ValueError(f"{caminho}: não parece uma tabela de ranges (falta formato 6max/9max ou a lista nos)")
    return t


def indice_nos(t: dict) -> dict[str, dict]:
    return {n["id"]: n for n in t["nos"]}


def separar_id(id_no: str) -> tuple[str, str, str]:
    """'6max:UTG raise 2.5|BB' -> ('6max', 'UTG raise 2.5', 'BB')."""
    formato, resto = id_no.split(":", 1)
    linha, jogador = resto.rsplit("|", 1)
    return formato, linha, jogador


def acoes_da_linha(linha: str) -> list[tuple[str, str, str | None]]:
    """'UTG raise 2.5, BB call' -> [('UTG', 'raise', '2.5'), ('BB', 'call', None)]."""
    if linha == "":
        return []
    out = []
    for parte in linha.split(", "):
        p = parte.split(" ")
        out.append((p[0], p[1], p[2] if len(p) > 2 else None))
    return out


def ids_acoes(no: dict) -> list[str]:
    return [a["id"] for a in no["acoes"]]


def k_acao(no: dict, ident: str) -> int | None:
    ids = ids_acoes(no)
    return ids.index(ident) if ident in ids else None


def tipo_acao(ident: str) -> str:
    if ident.startswith("raise-"):
        return "raise"
    return ident  # fold, check, call, limp, allin


def chegada(m: dict) -> float:
    return float(m.get("chegada", 1.0))


def peso(classe: str, m: dict) -> float:
    return combos(classe) * chegada(m)


def totais(no: dict) -> list[float]:
    """Frequência de cada ação no range que chega ao nó (combos × chegada), recalculada das mãos."""
    n = len(no["acoes"])
    soma = [0.0] * n
    w_total = 0.0
    for c, m in no["maos"].items():
        w = peso(c, m)
        w_total += w
        for k in range(n):
            soma[k] += w * m["freq"][k]
    return [s / w_total if w_total > 0 else 0.0 for s in soma]


def nao_fold(no: dict, m: dict) -> float:
    k = k_acao(no, "fold")
    return 1.0 - (m["freq"][k] if k is not None else 0.0)


def total_nao_fold(no: dict) -> float:
    k = k_acao(no, "fold")
    t = totais(no)
    return 1.0 - (t[k] if k is not None else 0.0)


def distancia(f1: list[float], f2: list[float]) -> float:
    """Distância de variação total entre duas estratégias (metade da soma dos |Δ|): 0 igual, 1 disjunta."""
    return 0.5 * sum(abs(a - b) for a, b in zip(f1, f2))


def eh_rfi(id_no: str) -> bool:
    _, linha, jogador = separar_id(id_no)
    return linha == "" and jogador != "BB"


_OPEN = re.compile(r"^(\S+) raise [\d.]+$")


def opener_do_no_bb(id_no: str) -> str | None:
    """Se o nó é o BB enfrentando um open simples (só um raise, sem caller), devolve a posição do opener."""
    _, linha, jogador = separar_id(id_no)
    if jogador != "BB":
        return None
    m = _OPEN.match(linha)
    return m.group(1) if m else None


def id_da_acao_na_linha(verbo: str, valor: str | None) -> str:
    return f"raise-{valor}" if verbo == "raise" else verbo


# Abaixo disto o nó está fora do caminho de equilíbrio: o CFR pesa o arrependimento pelo alcance dos outros, então
# a estratégia ali não é otimizada (o EV de cada ação ainda é o certo, a escolha entre elas não).
ALCANCE_MIN = 0.001


def alcance_da_linha(t: dict, id_no: str) -> float:
    """Probabilidade de a linha acontecer, pelo produto das freqTotal das ações dela nos nós da tabela.

    Só entram as ações explícitas (os folds implícitos ficam de fora, então é um teto) e só as dos nós que a tabela
    tem; o card removal entre os jogadores também fica de fora. Serve para achar nó fora do caminho, não como conta exata.
    """
    formato, linha, _ = separar_id(id_no)
    ix = indice_nos(t)
    acoes = acoes_da_linha(linha)
    p = 1.0
    for i, (pos, verbo, valor) in enumerate(acoes):
        prefixo = ", ".join(" ".join(x for x in a if x) for a in acoes[:i])
        no = ix.get(f"{formato}:{prefixo}|{pos}")
        if no is None:
            continue
        k = k_acao(no, id_da_acao_na_linha(verbo, valor))
        if k is not None:
            p *= no["freqTotal"][k]
    return p


def pct(x: float) -> str:
    return f"{100 * x:.1f}%".replace(".", ",")


def pp(x: float) -> str:
    """Diferença em pontos percentuais, com sinal."""
    return f"{100 * x:+.1f} p.p.".replace(".", ",")
