"""Protótipo: modelo de pares com bunching (correlação entre os adversários pela aproximação de
superposição aos pares). Na vista do herói h:
  - herói × cada adversário: q (como hoje)
  - adversário ativo v × quem deu fold k: o alcance de v é multiplicado por (q·π_k)(v) / f̄_k
  - pares entre os que deram fold (e, no fold do herói, entre todos os outros): fator escalar
    c_jk = π_jᵀ P2 π_k / (f̄_j f̄_k), P2 = pares / (1326·1225)
Numa folha heads-up as vistas dos dois que seguem ficam iguais (simétrico)."""
import numpy as np
from base import *

class ModeloBunching(ModeloPares):
    def __init__(self, a, **kw):
        super().__init__(a, **kw)
        pares, _ = ler_hu()
        self.P2 = pares / (1326.0 * 1225.0)

    def _fbar(self, pi):
        return PRIOR @ pi

    def _c(self, pj, pk):
        return (pj @ self.P2 @ pk) / (self._fbar(pj) * self._fbar(pk))

    def folha(self, k, j, alc, fator, ativos):
        f = self.a.folhas[k]
        n = self.a.n
        S = [o for o in range(n) if o != j and not ativos[o]]
        vivos = [o for o in f["jogadores"] if o != j]
        alc2 = list(alc)
        for v in vivos:
            g = np.ones(N)
            for s in S:
                g = g * (self.q @ alc[s]) / self._fbar(alc[s])
            alc2[v] = alc[v] * g
        C = 1.0
        for x in range(len(S)):
            for y in range(x + 1, len(S)):
                C *= self._c(alc[S[x]], alc[S[y]])
        return self.valor_folha(k, j, alc2, ) * PRIOR * fator * C if False else self.valor_folha(k, j, alc2) * PRIOR * fator * C

    def _C_outros(self, j, alc):
        outros = [o for o in range(self.a.n) if o != j]
        C = 1.0
        for x in range(len(outros)):
            for y in range(x + 1, len(outros)):
                C *= self._c(alc[outros[x]], alc[outros[y]])
        return C

    def fold_heroi(self, i, j, alc, fator, ativos):
        return super().fold_heroi(i, j, alc, fator, ativos) * self._C_outros(j, alc)

    def norma(self, i, j, alc, fator, ativos):
        return super().norma(i, j, alc, fator, ativos) * self._C_outros(j, alc)
