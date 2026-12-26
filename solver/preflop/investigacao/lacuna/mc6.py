"""Referência exata (Monte Carlo sobre distribuições reais das 6 mãos) para uma estratégia fixa."""
import sys, time, pickle
import numpy as np
from base import *
from v2help import R_semente_folha

def classe_do_combo(c1, c2):
    r1, r2 = c1 // 4, c2 // 4
    alta, baixa = np.maximum(r1, r2), np.minimum(r1, r2)
    i, j = 12 - alta, 12 - baixa
    par = alta == baixa
    suited = (c1 % 4) == (c2 % 4)
    return np.where(par, 13 * i + i, np.where(suited, 13 * i + j, 13 * j + i))

def rodar(a, e, n_lotes, D, semente=1):
    rng = np.random.default_rng(semente)
    pares, eq = ler_hu()
    eq0, _ = ler_3()
    n = a.n
    rs = R_semente_folha(a)  # rs[k][j] = R semente do jogador j na folha k
    soma_ev = {"r1": np.zeros((n, N)), "rs": np.zeros((n, N))}
    cont = np.zeros((n, N))
    soma_ev2 = {"r1": np.zeros(n), "rs": np.zeros(n)}
    tot = {"r1": np.zeros(n), "rs": np.zeros(n)}
    pz = np.zeros(len(a.folhas))
    rake_tot = 0.0
    for lote in range(n_lotes):
        cartas = rng.random((D, 52)).argsort(axis=1)[:, :2 * n]
        cls = np.stack([classe_do_combo(cartas[:, 2 * p], cartas[:, 2 * p + 1]) for p in range(n)], axis=1)
        ev = {"r1": np.zeros((n, D)), "rs": np.zeros((n, D))}
        rake_l = np.zeros(D)
        def rec(f, w):
            nonlocal rake_l
            tipo, k = f
            if tipo == "folha":
                fo = a.folhas[k]
                pz[k] += w.sum()
                pote = fo["pote"] / 10.0
                for p in range(n):
                    inv = fo["investido"][p] / 10.0
                    if p not in fo["jogadores"]:
                        for key in ev: ev[key][p] -= w * inv
                js = fo["jogadores"]
                if fo["tipo"] == "fold":
                    for key in ev: ev[key][js[0]] += w * (pote - fo["investido"][js[0]] / 10.0)
                    return
                if fo["tipo"] == "allin":
                    rk = rake_allin(a, fo["pote"]) / 10.0
                    rake_l += w * rk
                    K = pote - rk
                else:
                    K = pote
                for p in js:
                    inv = fo["investido"][p] / 10.0
                    outros = [q for q in js if q != p]
                    if len(outros) == 1:
                        share = eq[cls[:, p], cls[:, outros[0]]]
                    else:
                        share = eq0[cls[:, p], cls[:, outros[0]], cls[:, outros[1]]]
                    ev["r1"][p] += w * (K * share - inv)
                    r = 1.0 if fo["tipo"] == "allin" else rs[k][p]
                    ev["rs"][p] += w * (K * r * share - inv)
                return
            no = a.nos[k]
            p = no["jogador"]
            sig = e[k][:, cls[:, p]]
            for ai, fi in enumerate(no["filhos"]):
                w2 = w * sig[ai]
                if w2.any():
                    rec(fi, w2)
        rec(("no", 0), np.ones(D))
        rake_tot += rake_l.sum()
        for p in range(n):
            cont[p] += np.bincount(cls[:, p], minlength=N)
            for key in ev:
                soma_ev[key][p] += np.bincount(cls[:, p], weights=ev[key][p], minlength=N)
                tot[key][p] += ev[key][p].sum()
                soma_ev2[key][p] += (ev[key][p] ** 2).sum()
    M = n_lotes * D
    out = dict(M=M, pz=pz / M, rake=rake_tot / M, cont=cont)
    for key in ev:
        media = tot[key] / M
        ep = np.sqrt((soma_ev2[key] / M - media ** 2) / M)
        out[key] = dict(ev_pos=media, ep_pos=ep, ev_classe=soma_ev[key] / np.maximum(cont, 1))
    return out

if __name__ == "__main__":
    n_lotes, D = int(sys.argv[1]), int(sys.argv[2])
    a = arvore("6max")
    e, d = da_solucao(SOLUCAO_R0, a)
    t0 = time.time()
    out = rodar(a, e, n_lotes, D)
    print(f"{out['M']} distribuições, {time.time()-t0:.0f} s")
    pickle.dump(out, open(f"{S}/mc6-r0-{out['M']}.pkl", "wb"))
    for key in ["r1", "rs"]:
        o = out[key]
        print(key, "EV por posição (bb/100):", " ".join(f"{100*x:+.2f}±{100*s:.2f}" for x, s in zip(o["ev_pos"], o["ep_pos"])),
              f"soma+rake {100*(o['ev_pos'].sum()+out['rake']):+.4f}")
