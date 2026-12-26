"""Compara duas tabelas de ranges nó a nó: rodada 1 contra rodada 2, 15 contra 30 flops, m = 0,9
contra m = 1,1, árvore B contra D e assim por diante.

Uso:
    python sensibilidade.py <a.json> <b.json> [--top 8] [--limite 0.05] [--json saida.json]

Por nó (os que estão nos dois arquivos):
  dif. média   média, ponderada por combos × chegada (média dos dois lados), da distância entre as estratégias de cada
               mão (metade da soma dos |Δfreq|: 0 igual, 100% trocou de ação), em pontos percentuais
  Δ total      a maior mudança na frequência de uma ação no range inteiro (freqTotal recalculada)
  Δ EV         média ponderada de |ΔEV| na melhor ação de cada mão, em bb
  as mãos que mais mudaram (só as que chegam ao nó, chegada ≥ 0,005 em algum lado)
Ações que só existem num lado entram com freq 0 no outro (e o nó é marcado). Código de saída 1 se algum nó passar de
--limite na dif. média (sem --limite, sempre 0).
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from comum import CHEGADA_MIN, CLASSES, carregar, chegada, combos, distancia, indice_nos, totais  # noqa: E402


def alinhar(no: dict, ids: list[str], m: dict) -> list[float]:
    k = {a["id"]: i for i, a in enumerate(no["acoes"])}
    return [m["freq"][k[x]] if x in k else 0.0 for x in ids]


def comparar_no(na: dict, nb: dict, top: int = 8) -> dict:
    ids_a, ids_b = [a["id"] for a in na["acoes"]], [a["id"] for a in nb["acoes"]]
    ids = ids_a + [x for x in ids_b if x not in ids_a]
    w_tot = s = s_ev = 0.0
    maos = []
    for c in CLASSES:
        ma, mb = na["maos"][c], nb["maos"][c]
        if chegada(ma) < CHEGADA_MIN and chegada(mb) < CHEGADA_MIN:
            continue
        fa, fb = alinhar(na, ids, ma), alinhar(nb, ids, mb)
        d = distancia(fa, fb)
        w = combos(c) * 0.5 * (chegada(ma) + chegada(mb))
        w_tot += w
        s += w * d
        if ids_a == ids_b:
            s_ev += w * abs(max(ma["evBb"]) - max(mb["evBb"]))
        maos.append((d, c, fa, fb))
    maos.sort(key=lambda x: (-x[0], CLASSES.index(x[1])))
    ta, tb = totais(na), totais(nb)
    tot_a = {x: ta[i] for i, x in enumerate(ids_a)}
    tot_b = {x: tb[i] for i, x in enumerate(ids_b)}
    delta_total = {x: tot_b.get(x, 0.0) - tot_a.get(x, 0.0) for x in ids}
    return {
        "no": na["id"],
        "acoes": ids,
        "acoes_iguais": ids_a == ids_b,
        "dif_media": s / w_tot if w_tot else 0.0,
        "delta_total": delta_total,
        "delta_total_max": max((abs(v) for v in delta_total.values()), default=0.0),
        "delta_ev_bb": (s_ev / w_tot if w_tot else 0.0) if ids_a == ids_b else None,
        "maos": [{"mao": c, "dif": round(d, 3), "a": [round(x, 3) for x in fa], "b": [round(x, 3) for x in fb]} for d, c, fa, fb in maos[:top]],
    }


def comparar(ta: dict, tb: dict, top: int = 8) -> dict:
    ia, ib = indice_nos(ta), indice_nos(tb)
    comuns = [i for i in ia if i in ib]
    nos = [comparar_no(ia[i], ib[i], top) for i in comuns]
    return {
        "nos": nos,
        "so_em_a": [i for i in ia if i not in ib],
        "so_em_b": [i for i in ib if i not in ia],
        "dif_media_geral": sum(n["dif_media"] for n in nos) / len(nos) if nos else 0.0,
        "pior": max(nos, key=lambda n: n["dif_media"])["no"] if nos else None,
    }


def p100(x: float) -> str:
    return f"{100 * x:.1f}".replace(".", ",")


def imprimir(r: dict, limite: float | None) -> None:
    for n in sorted(r["nos"], key=lambda n: -n["dif_media"]):
        marca = "  <-- acima do limite" if limite is not None and n["dif_media"] > limite else ""
        ev = "-" if n["delta_ev_bb"] is None else f"{n['delta_ev_bb']:.3f}"
        aviso = "" if n["acoes_iguais"] else "  (ações diferentes nos dois arquivos)"
        print(f"{n['no']}: dif. média {p100(n['dif_media'])} p.p.; Δ total máx. {p100(n['delta_total_max'])} p.p.; Δ EV {ev} bb{aviso}{marca}")
        print("    Δ total: " + ", ".join(f"{k} {100 * v:+.1f}" for k, v in n["delta_total"].items()))
        if n["maos"] and n["maos"][0]["dif"] > 0:
            print("    mais mudaram: " + "; ".join(f"{m['mao']} {m['a']} -> {m['b']}" for m in n["maos"] if m["dif"] > 0))
    if r["so_em_a"] or r["so_em_b"]:
        print(f"nós só no primeiro: {len(r['so_em_a'])}; só no segundo: {len(r['so_em_b'])}")
    print(f"{len(r['nos'])} nós comparados; dif. média geral {p100(r['dif_media_geral'])} p.p.; pior nó: {r['pior']}")


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Compara duas tabelas de ranges nó a nó.")
    ap.add_argument("a")
    ap.add_argument("b")
    ap.add_argument("--top", type=int, default=8)
    ap.add_argument("--limite", type=float, help="dif. média máxima por nó (fração: 0.05 = 5 p.p.)")
    ap.add_argument("--json")
    x = ap.parse_args(argv)
    ta, tb = carregar(x.a), carregar(x.b)
    if ta["formato"] != tb["formato"]:
        print(f"erro: formatos diferentes ({ta['formato']} e {tb['formato']})")
        return 2
    r = comparar(ta, tb, x.top)
    imprimir(r, x.limite)
    if x.json:
        Path(x.json).write_text(json.dumps(r, ensure_ascii=False, indent=1), encoding="utf-8")
    return 1 if x.limite is not None and any(n["dif_media"] > x.limite for n in r["nos"]) else 0


if __name__ == "__main__":
    sys.exit(main())
