import pickle
import numpy as np
from base import *
from bunching import ModeloBunching
from v2help import R_semente
a = arvore("6max")
e, d = da_solucao(SOLUCAO_R0, a)
out = pickle.load(open(f"{S}/mc6-r0-2000000.pkl", "rb"))
for nome, mod, key in [("pares", ModeloPares(a), "r1"), ("bunching", ModeloBunching(a), "r1"), ("bunching R semente", ModeloBunching(a, R=R_semente(a)), "rs")]:
    v = valores(mod, e)
    print(nome, "lacuna", round(100 * lacuna(mod, e), 3), "bb/100; EV por posição modelo − exato (bb/100):",
          [round(100 * (x - y), 2) for x, y in zip(v, out[key]["ev_pos"])])
