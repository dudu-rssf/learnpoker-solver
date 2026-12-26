import sys, time, pickle
from base import *
from bunching import ModeloBunching
cfg, modelo, iters = sys.argv[1], sys.argv[2], int(sys.argv[3])
a = arvore(f"{cfg}")
mods = {
    "exato": lambda: ModeloExato3(a),
    "pares": lambda: ModeloPares(a, allin3_bug=False),
    "pares-bug": lambda: ModeloPares(a, allin3_bug=True),
    "bunching": lambda: ModeloBunching(a, allin3_bug=False),
    "semfold": lambda: ModeloPares(a, sem_fold=True, allin3_bug=False),
    "semfold-semheroi": lambda: ModeloPares(a, sem_fold=True, sem_heroi=True, allin3_bug=False),
}
mod = mods[modelo]()
t0 = time.time()
log = open(f"{S}/solve-{cfg}-{modelo}.log", "w")
def p(s):
    print(s, file=log, flush=True)
e = dcfr(mod, iters, checar=max(1, iters // 10), log=p)
p(f"tempo {time.time()-t0:.0f} s; lacuna {100*lacuna(mod, e):.4f} bb/100")
pickle.dump(e, open(f"{S}/estr-{cfg}-{modelo}.pkl", "wb"))
