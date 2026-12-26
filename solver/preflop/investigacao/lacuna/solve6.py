import sys, time, pickle
from base import *
from bunching import ModeloBunching
from v2help import R_semente
modelo, iters = sys.argv[1], int(sys.argv[2])
a = arvore("6max")
mod = (ModeloBunching if modelo == "bunching" else ModeloPares)(a, R=R_semente(a))
log = open(f"{S}/solve6-{modelo}.log", "w")
t0 = time.time()
def p(s):
    print(f"{s} [{time.time()-t0:.0f} s]", file=log, flush=True)
e = dcfr(mod, iters, checar=200, log=p)
pickle.dump(e, open(f"{S}/estr6-{modelo}.pkl", "wb"))
p(f"fim; lacuna (R semente, inclui o que o R tira) {100*lacuna(mod, e):+.3f}")
