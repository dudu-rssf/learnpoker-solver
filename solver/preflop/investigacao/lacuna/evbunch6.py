import json, pickle
from base import *
from v2help import R_semente
from bunching import ModeloBunching
a = arvore("6max")
e, d = da_solucao(SOLUCAO_R0, a)
mod = ModeloBunching(a, R=R_semente(a))
ids = json.load(open(f"{CONFIG}/nos-curados-6max.json"))
out = {}
ch = chegada(a, e)
for ident in ids:
    i = d["nos"].index(ident)
    out[ident] = dict(ev=ev_por_acao(mod, e, i), cheg=ch[i], estr=e[i], acoes=a.nos[i]["acoes"], i=i)
pickle.dump(out, open(f"{S}/evbunch6.pkl", "wb"))
print("ok", len(out))
