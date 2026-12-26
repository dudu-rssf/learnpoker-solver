"""Grava tests/dados/3max-pushfold-exato.json: o equilíbrio do push/fold a 3 (BTN, SB e BB a
10 bb, com rake) no jogo exato (ModeloExato3), resolvido por `python solve3.py 3max-pf exato 300`.
Para cada nó: a linha, a posição, as ações, a frequência total (pesada por combos × chegada) e a
estratégia por classe (4 casas)."""
import json, os, pickle
from base import *

a = arvore("3max-pf")
mx = ModeloExato3(a)
e = pickle.load(open(f"{S}/estr-3max-pf-exato.pkl", "rb"))
g = ganhos_br(mx, e)
ch = chegada(a, e)
nos = []
for i, no in enumerate(a.nos):
    ft = freq_total(a, e, i, ch)
    nos.append(dict(linha=no["linha"], posicao=a.pos[no["jogador"]], acoes=no["acoes"],
                    freq_total=[round(float(x), 5) for x in ft],
                    estrategia=[[round(float(x), 4) for x in linha] for linha in e[i]]))
out = dict(
    fonte="preflop/investigacao/lacuna/exato3pf.py (DCFR no jogo exato a 3, tabela trios de equity-3.bin)",
    config="teste-3max-pushfold-10bb.json",
    ganho_br_bb100=[round(100 * x, 5) for x in g],
    ev_posicao_bb100=[round(100 * x, 4) for x in valores(mx, e)],
    nos=nos,
)
destino = os.path.normpath(os.path.join(PREFLOP, "..", "tests", "dados", "3max-pushfold-exato.json"))
json.dump(out, open(destino, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
print(destino, out["ganho_br_bb100"], out["ev_posicao_bb100"])
