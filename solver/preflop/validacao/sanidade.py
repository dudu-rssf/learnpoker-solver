"""Checagens de sanidade das tabelas de ranges , as que não dependem de opinião.

Uso:
    python sanidade.py <ranges.json> [<outro-formato.json>] [--json violacoes.json] [--tol-ev 0.25]

Com um arquivo de 6-max e outro de 9-max, roda também as checagens entre os formatos. Saída: a lista de violações
com a regra, o nó e a mão; código de saída 1 se houver alguma de severidade "erro" (os "avisos" não reprovam).

Regras (as tolerâncias estão em PADRAO, abaixo):
  estrutura       169 classes, freq e evBb com uma entrada por ação, freq em [0, 1] e somando 1 (± 0,005)
  ev-fold         EV do fold = 0 em toda mão
  aa-kk           AA e KK nunca foldam (fold ≤ 0,01 onde chegam); no RFI fora do SB, raise ≥ 0,99
  72o-utg         72o folda ≥ 0,99 no RFI do UTG
  rfi-monotono    % de abertura (ponderada por combos) não diminui do UTG ao BTN
  bb-defesa       o BB defende mais contra o BTN que contra o UTG (erro); defesa crescente UTG → BTN (aviso)
  ev-coerente     ação jogada com freq ≥ 0,5 não pode valer mais de tol-ev bb abaixo da melhor ação da mão
  dominancia      mão dominada não joga (não-fold) mais que a dominante além de 0,10, nos nós de primeira decisão
  9max-apertado   UTG, UTG+1 e MP do 9-max abrem no máximo o que o UTG do 6-max abre
  9max-isomorfo   nós do 9-max só com LJ em diante = nó do 6-max com LJ no lugar do UTG (dif. média ≤ 2 p.p.)
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from comum import (  # noqa: E402
    ALCANCE_MIN,
    CHEGADA_MIN,
    CLASSES,
    POSICOES,
    RANKS,
    alcance_da_linha,
    carregar,
    chegada,
    distancia,
    eh_rfi,
    indice_nos,
    k_acao,
    nao_fold,
    opener_do_no_bb,
    pct,
    peso,
    separar_id,
    total_nao_fold,
    totais,
)

PADRAO = {
    "tol_soma": 0.005,  # a mesma do validador do app
    "tol_ev_fold": 1e-9,
    "fold_aa_kk": 0.01,
    "raise_aa_kk_rfi": 0.99,
    "fold_72o_utg": 0.99,
    "tol_rfi": 0.0,
    "freq_jogada": 0.5,
    "tol_ev": 0.25,  # bb
    "tol_dominancia": 0.10,
    "ev_indiferente": 0.05,  # bb: as duas mãos na margem, a ordem das frequências é ruído do CFR
    "tol_9max_rfi": 0.0,
    "tol_isomorfo_media": 0.02,
    "tol_isomorfo_mao": 0.02,
}


def violacao(regra: str, sev: str, no: str | None, mao: str | None, detalhe: str) -> dict:
    return {"regra": regra, "severidade": sev, "no": no, "mao": mao, "detalhe": detalhe}


# ---------------------------------------------------------------- pares de dominância


def pares_dominancia() -> list[tuple[str, str]]:
    """(dominada, dominante): par menor < par maior; offsuit < suited; kicker menor < maior com a mesma carta alta.

    Só entram as cadeias em que a dominância vale em tudo (carta alta e sequências): para o ás, os kickers 2 a 5
    (wheel) e 6 a K ficam em cadeias separadas, porque o A5 faz a wheel que o A6 não faz.
    """
    pares: list[tuple[str, str]] = []
    pares_pp = [r * 2 for r in reversed(RANKS)]  # 22 ... AA
    for a in range(len(pares_pp)):
        for b in range(a + 1, len(pares_pp)):
            pares.append((pares_pp[a], pares_pp[b]))
    for i in range(13):
        for j in range(i + 1, 13):
            pares.append((RANKS[i] + RANKS[j] + "o", RANKS[i] + RANKS[j] + "s"))
    for i, alta in enumerate(RANKS[:-1]):
        kickers = list(reversed(RANKS[i + 1:]))  # do 2 até a carta logo abaixo da alta
        cadeias = [[k for k in kickers if k in "2345"], [k for k in kickers if k not in "2345"]] if alta == "A" else [kickers]
        for cadeia in cadeias:
            for a in range(len(cadeia)):
                for b in range(a + 1, len(cadeia)):
                    for s in "so":
                        pares.append((alta + cadeia[a] + s, alta + cadeia[b] + s))
    return pares


PARES_DOMINANCIA = pares_dominancia()

# ---------------------------------------------------------------- checagens de uma tabela


def checar_estrutura(t: dict, p: dict) -> list[dict]:
    out = []
    for no in t["nos"]:
        n = len(no["acoes"])
        faltam = [c for c in CLASSES if c not in no["maos"]]
        if faltam:
            out.append(violacao("estrutura", "erro", no["id"], None, f"faltam {len(faltam)} classes (ex.: {', '.join(faltam[:3])})"))
        for c, m in no["maos"].items():
            f = m.get("freq", [])
            if len(f) != n or len(m.get("evBb", [])) != n:
                out.append(violacao("estrutura", "erro", no["id"], c, f"freq/evBb com {len(f)}/{len(m.get('evBb', []))} entradas para {n} ações"))
                continue
            if any(x < -1e-9 or x > 1 + 1e-9 for x in f):
                out.append(violacao("estrutura", "erro", no["id"], c, f"freq fora de [0, 1]: {f}"))
            s = sum(f)
            if abs(s - 1) > p["tol_soma"] + 1e-9:
                out.append(violacao("estrutura", "erro", no["id"], c, f"freq soma {s:.3f} (deveria ser 1 ± {p['tol_soma']})"))
            if not 0 <= chegada(m) <= 1:
                out.append(violacao("estrutura", "erro", no["id"], c, f"chegada {chegada(m)} fora de [0, 1]"))
    return out


def checar_ev_fold(t: dict, p: dict) -> list[dict]:
    out = []
    for no in t["nos"]:
        k = k_acao(no, "fold")
        if k is None:
            continue
        for c, m in no["maos"].items():
            if len(m["evBb"]) > k and abs(m["evBb"][k]) > p["tol_ev_fold"]:
                out.append(violacao("ev-fold", "erro", no["id"], c, f"EV do fold = {m['evBb'][k]} (deveria ser 0)"))
    return out


def checar_aa_kk(t: dict, p: dict) -> list[dict]:
    out = []
    for no in t["nos"]:
        k = k_acao(no, "fold")
        _, _, jogador = separar_id(no["id"])
        for c in ("AA", "KK"):
            m = no["maos"].get(c)
            if m is None or chegada(m) < CHEGADA_MIN:
                continue
            if k is not None and m["freq"][k] > p["fold_aa_kk"]:
                out.append(violacao("aa-kk", "erro", no["id"], c, f"folda {pct(m['freq'][k])} (máximo {pct(p['fold_aa_kk'])})"))
            if eh_rfi(no["id"]):
                raise_ = sum(f for a, f in zip(no["acoes"], m["freq"]) if a["id"].startswith("raise-") or a["id"] == "allin")
                if raise_ < p["raise_aa_kk_rfi"]:
                    sev = "aviso" if jogador == "SB" else "erro"  # limp de armadilha no SB é estratégia legítima
                    out.append(violacao("aa-kk", sev, no["id"], c, f"raise {pct(raise_)} no RFI (mínimo {pct(p['raise_aa_kk_rfi'])})"))
    return out


def checar_72o(t: dict, p: dict) -> list[dict]:
    no = indice_nos(t).get(f"{t['formato']}:|UTG")
    if no is None:
        return []
    k = k_acao(no, "fold")
    f = no["maos"]["72o"]["freq"][k] if k is not None else 0.0
    if f < p["fold_72o_utg"]:
        return [violacao("72o-utg", "erro", no["id"], "72o", f"folda só {pct(f)} (mínimo {pct(p['fold_72o_utg'])})")]
    return []


def rfi_por_posicao(t: dict) -> dict[str, float]:
    ix = indice_nos(t)
    out = {}
    for pos in POSICOES[t["formato"]]:
        no = ix.get(f"{t['formato']}:|{pos}")
        if no is not None and pos not in ("SB", "BB"):
            out[pos] = total_nao_fold(no)
    return out


def checar_rfi(t: dict, p: dict) -> list[dict]:
    out = []
    rfi = rfi_por_posicao(t)
    ordem = [x for x in POSICOES[t["formato"]] if x in rfi]
    for a, b in zip(ordem, ordem[1:]):
        if rfi[b] < rfi[a] - p["tol_rfi"]:
            out.append(violacao("rfi-monotono", "erro", f"{t['formato']}:|{b}", None,
                                f"{b} abre {pct(rfi[b])}, menos que o {a} ({pct(rfi[a])})"))
    return out


def defesa_bb(t: dict) -> dict[str, tuple[str, float]]:
    out = {}
    for no in t["nos"]:
        x = opener_do_no_bb(no["id"])
        if x is not None and x != "SB":
            out[x] = (no["id"], total_nao_fold(no))
    return out


def checar_bb(t: dict, p: dict) -> list[dict]:
    out = []
    d = defesa_bb(t)
    if "UTG" in d and "BTN" in d and not d["BTN"][1] > d["UTG"][1]:
        out.append(violacao("bb-defesa", "erro", d["BTN"][0], None,
                            f"BB defende {pct(d['BTN'][1])} contra o BTN e {pct(d['UTG'][1])} contra o UTG"))
    ordem = [x for x in POSICOES[t["formato"]] if x in d]
    for a, b in zip(ordem, ordem[1:]):
        if d[b][1] < d[a][1]:
            out.append(violacao("bb-defesa", "aviso", d[b][0], None,
                                f"BB defende {pct(d[b][1])} contra o {b}, menos que contra o {a} ({pct(d[a][1])})"))
    return out


def fora_do_caminho(t: dict, no: dict) -> str | None:
    """Nota para o detalhe se o nó está fora do caminho de equilíbrio (aí a violação vira aviso)."""
    a = alcance_da_linha(t, no["id"])
    return f"; nó fora do caminho (alcance da linha {a:.4f})" if a < ALCANCE_MIN else None


def checar_ev(t: dict, p: dict) -> list[dict]:
    out = []
    for no in t["nos"]:
        fora = fora_do_caminho(t, no)
        for c, m in no["maos"].items():
            if chegada(m) < CHEGADA_MIN:
                continue
            melhor = max(m["evBb"])
            kb = m["evBb"].index(melhor)
            for k, f in enumerate(m["freq"]):
                if f >= p["freq_jogada"] and melhor - m["evBb"][k] > p["tol_ev"]:
                    a, b = no["acoes"][k]["id"], no["acoes"][kb]["id"]
                    out.append(violacao("ev-coerente", "aviso" if fora else "erro", no["id"], c,
                                        f"{a} com freq {f:.3f} vale {m['evBb'][k]:+.2f} bb, {melhor - m['evBb'][k]:.2f} bb abaixo de {b} ({melhor:+.2f}){fora or ''}"))
    return out


def primeira_decisao(no: dict) -> bool:
    return all(chegada(m) >= 0.999 for m in no["maos"].values())


def melhor_ev_jogando(no: dict, m: dict) -> float:
    k = k_acao(no, "fold")
    return max(e for i, e in enumerate(m["evBb"]) if i != k)


def checar_dominancia(t: dict, p: dict) -> list[dict]:
    out = []
    for no in t["nos"]:
        if k_acao(no, "fold") is None or not primeira_decisao(no):
            continue
        fora = fora_do_caminho(t, no)
        for fraca, forte in PARES_DOMINANCIA:
            mf, mF = no["maos"].get(fraca), no["maos"].get(forte)
            if mf is None or mF is None:
                continue
            jf, jF = nao_fold(no, mf), nao_fold(no, mF)
            if jf > jF + p["tol_dominancia"]:
                ev_f, ev_F = melhor_ev_jogando(no, mf), melhor_ev_jogando(no, mF)
                margem = abs(ev_f) <= p["ev_indiferente"] and abs(ev_F) <= p["ev_indiferente"]
                out.append(violacao("dominancia", "aviso" if margem or fora else "erro", no["id"], fraca,
                                    f"{fraca} joga {pct(jf)} e a dominante {forte} só {pct(jF)} "
                                    f"(EV jogando {ev_f:+.2f} contra {ev_F:+.2f} bb{'; as duas na margem' if margem else ''}{fora or ''})"))
    return out


CHECAGENS = [checar_estrutura, checar_ev_fold, checar_aa_kk, checar_72o, checar_rfi, checar_bb, checar_ev, checar_dominancia]


def checar_tabela(t: dict, p: dict | None = None) -> list[dict]:
    p = {**PADRAO, **(p or {})}
    out: list[dict] = []
    for f in CHECAGENS:
        out += f(t, p)
    return out


# ---------------------------------------------------------------- 9-max contra 6-max

# Sem bunching, a mão de 9-max que chega ao LJ com UTG, UTG+1 e MP fora é a do 6-max a partir do UTG.
DE_9_PARA_6 = {"LJ": "UTG", "HJ": "HJ", "CO": "CO", "BTN": "BTN", "SB": "SB", "BB": "BB"}


def id_equivalente_6max(id9: str) -> str | None:
    _, linha, jogador = separar_id(id9)
    if jogador not in DE_9_PARA_6:
        return None
    partes = []
    for parte in ([] if linha == "" else linha.split(", ")):
        pos, resto = parte.split(" ", 1)
        if pos not in DE_9_PARA_6:
            return None
        partes.append(f"{DE_9_PARA_6[pos]} {resto}")
    return f"6max:{', '.join(partes)}|{DE_9_PARA_6[jogador]}"


def checar_formatos(t6: dict, t9: dict, p: dict | None = None) -> list[dict]:
    p = {**PADRAO, **(p or {})}
    out = []
    rfi6, rfi9 = rfi_por_posicao(t6), rfi_por_posicao(t9)
    if "UTG" in rfi6:
        for pos in ("UTG", "UTG+1", "MP"):
            if pos in rfi9 and rfi9[pos] > rfi6["UTG"] + p["tol_9max_rfi"]:
                out.append(violacao("9max-apertado", "erro", f"9max:|{pos}", None,
                                    f"{pos} do 9-max abre {pct(rfi9[pos])}, mais que o UTG do 6-max ({pct(rfi6['UTG'])})"))
    ix6 = indice_nos(t6)
    for no9 in t9["nos"]:
        id6 = id_equivalente_6max(no9["id"])
        no6 = ix6.get(id6) if id6 else None
        if no6 is None:
            continue
        ids9 = [a["id"] for a in no9["acoes"]]
        if ids9 != [a["id"] for a in no6["acoes"]]:
            out.append(violacao("9max-isomorfo", "erro", no9["id"], None, f"ações {ids9} diferentes das do {id6}"))
            continue
        w_tot = s = 0.0
        pior = (0.0, None)
        for c in CLASSES:
            m9, m6 = no9["maos"][c], no6["maos"][c]
            if chegada(m9) < CHEGADA_MIN and chegada(m6) < CHEGADA_MIN:
                continue
            d = distancia(m9["freq"], m6["freq"])
            w = 0.5 * (peso(c, m9) + peso(c, m6))
            w_tot += w
            s += w * d
            dmax = max(abs(a - b) for a, b in zip(m9["freq"], m6["freq"]))
            if dmax > pior[0]:
                pior = (dmax, c)
        media = s / w_tot if w_tot else 0.0
        if media > p["tol_isomorfo_media"]:
            out.append(violacao("9max-isomorfo", "erro", no9["id"], pior[1],
                                f"diferença média {pct(media)} contra {id6} (máximo {pct(p['tol_isomorfo_media'])})"))
        elif pior[0] > p["tol_isomorfo_mao"]:
            out.append(violacao("9max-isomorfo", "aviso", no9["id"], pior[1],
                                f"média {pct(media)} contra {id6}, mas a {pior[1]} difere {pior[0]:.3f} (mão indiferente?)"))
    return out


# ---------------------------------------------------------------- saída


def resumo(t: dict) -> list[str]:
    linhas = [f"{t['formato']}: {len(t['nos'])} nós; fonte {t.get('premissas', {}).get('fonte')}"]
    rfi = rfi_por_posicao(t)
    if rfi:
        linhas.append("  RFI: " + ", ".join(f"{k} {pct(v)}" for k, v in rfi.items()))
    d = defesa_bb(t)
    if d:
        linhas.append("  defesa do BB: " + ", ".join(f"contra {k} {pct(v)}" for k, (_, v) in d.items()))
    return linhas


def imprimir(viols: list[dict]) -> None:
    if not viols:
        print("nenhuma violação")
        return
    for v in viols:
        onde = v["no"] or "-"
        mao = f" [{v['mao']}]" if v["mao"] else ""
        print(f"{v['severidade'].upper():5} {v['regra']:14} {onde}{mao}: {v['detalhe']}")
    n_erro = sum(v["severidade"] == "erro" for v in viols)
    print(f"{n_erro} erro(s), {len(viols) - n_erro} aviso(s)")


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Checagens de sanidade das tabelas de ranges.")
    ap.add_argument("arquivos", nargs="+", help="um ou dois arquivos (6max e/ou 9max)")
    ap.add_argument("--json", help="grava as violações neste arquivo")
    ap.add_argument("--tol-ev", type=float, default=PADRAO["tol_ev"])
    ap.add_argument("--tol-dominancia", type=float, default=PADRAO["tol_dominancia"])
    a = ap.parse_args(argv)
    p = {"tol_ev": a.tol_ev, "tol_dominancia": a.tol_dominancia}
    tabelas = {}
    for arq in a.arquivos:
        t = carregar(arq)
        tabelas[t["formato"]] = t
    viols = []
    for t in tabelas.values():
        for l in resumo(t):
            print(l)
        viols += checar_tabela(t, p)
    if "6max" in tabelas and "9max" in tabelas:
        viols += checar_formatos(tabelas["6max"], tabelas["9max"], p)
    imprimir(viols)
    if a.json:
        Path(a.json).write_text(json.dumps(viols, ensure_ascii=False, indent=1), encoding="utf-8")
    return 1 if any(v["severidade"] == "erro" for v in viols) else 0


if __name__ == "__main__":
    sys.exit(main())
