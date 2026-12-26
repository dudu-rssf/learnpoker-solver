import time, sys
from base import *
from collections import Counter
for nome in ["teste-hu-20bb", "teste-hu-pushfold-10bb", "3max", "3max-pf", "6max"]:
    a = arvore(f"{nome}")
    c = Counter((f["tipo"], len(f["jogadores"])) for f in a.folhas)
    print(nome, len(a.nos), "nós", len(a.folhas), "folhas", dict(c))
a = arvore("6max")
mod = ModeloPares(a)
t0 = time.time()
print("uniforme", 100 * lacuna(mod, uniforme(a)), "bb/100", time.time() - t0)
print("artificial", lacuna(mod, artificial(a)), "bb/mão (Rust: -0,074)")
e, d = da_solucao(SOLUCAO_R0, a)
ids = [f"6max:{no['linha']}|{a.pos[no['jogador']]}" for no in a.nos]
assert ids == d["nos"], "ordem dos nós"
print("r0", 100 * lacuna(mod, e), "bb/100 (gravado:", d["lacuna_conservacao_bb100"], ")")
print("EV por posição r0 (bb/100):", [round(100 * v, 2) for v in valores(mod, e)])
