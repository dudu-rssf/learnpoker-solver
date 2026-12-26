import numpy as np
from base import N
def ordem_pos(a):
    c = a.config
    if c.get("ordem_pos_flop"):
        return [a.pos.index(x) for x in c["ordem_pos_flop"]]
    n = a.n
    return [n - 2, n - 1] + list(range(n - 2))
def R_semente_folha(a):
    rank = {p: k for k, p in enumerate(ordem_pos(a))}
    out = []
    for f in a.folhas:
        js = f["jogadores"]
        ip = max(js, key=lambda p: rank[p]) if js else None
        out.append({p: (1.0 if p == ip else 0.85) for p in js})
    return out
def R_semente(a):
    rs = R_semente_folha(a)
    return lambda k, j: np.full(N, rs[k][j])
