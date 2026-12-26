"""Referência independente do push/fold heads-up (sem o motor Rust): CFR+ em numpy com a nossa tabela de equity.

Resolve o push/fold do SB contra o BB (sem rake, sem ante) a 10 e 15 bb e grava a fixture
solver/tests/dados/hu-pushfold-exato.json, com a frequência de push e de call de cada classe, o
EV de cada uma em relação ao fold e a porcentagem do range por combos. O teste
solver/tests/preflop_pushfold.rs compara o motor de produção com ela.

Uso: python -I pushfold.py [--stacks 10 15] [--iteracoes 30000] [--destino <arquivo>] [--sem-gravar]
(precisa de solver/preflop/dados/equity-hu.bin, gravado pelo `preflop-equity`; uns 2 min por stack)
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np

SOLVER = Path(__file__).resolve().parents[2]
EQUITY = SOLVER / "preflop" / "dados" / "equity-hu.bin"
FIXTURE = SOLVER / "tests" / "dados" / "hu-pushfold-exato.json"
N = 169
R = "AKQJT98765432"
CLASSES = [R[k // 13] * 2 if k // 13 == k % 13 else (R[k // 13] + R[k % 13] + "s" if k // 13 < k % 13 else R[k % 13] + R[k // 13] + "o") for k in range(N)]
COMBOS = np.array([6 if len(c) == 2 else (4 if c[2] == "s" else 12) for c in CLASSES], float)
CASAS = 6  # casas decimais gravadas na fixture


def ler_equity(caminho: Path = EQUITY) -> tuple[np.ndarray, np.ndarray]:
    """(pares, eq) do formato de equity.rs: mágico de 8 bytes, n (u32), pares u16, eq f32 (a < b), hash."""
    d = caminho.read_bytes()
    corpo, n2 = d[8:-8], N * N
    pares = np.frombuffer(corpo[4:4 + 2 * n2], dtype="<u2").reshape(N, N).astype(float)
    e32 = np.frombuffer(corpo[4 + 2 * n2:4 + 6 * n2], dtype="<f4").reshape(N, N).astype(float)
    sup = np.triu(np.ones((N, N)), 1) > 0
    eq = np.where(sup, e32, 0.0) + np.tril(1 - e32.T, -1) + np.eye(N) * 0.5
    return pares, eq


def resolver(pares: np.ndarray, eq: np.ndarray, stack: float, iteracoes: int):
    """CFR+ com média linear. Devolve (push, call, ev_push − ev_fold, ev_call − ev_fold) por classe.

    O EV do call é condicional a o BB estar no nó (dividido pela chance de o SB empurrar contra a
    mão dele), como o `ev_por_acao` do motor."""
    cond = pares / pares.sum(1, keepdims=True)  # P(mão do outro | a minha), com o card removal
    ganho = 2 * stack * eq - stack  # o que o dono da linha ganha no all-in pago, em bb
    rp, rc = np.zeros((N, 2)), np.zeros((N, 2))
    ap, ac = np.zeros(N), np.zeros(N)

    def rm(r):
        pos = np.maximum(r, 0)
        s = pos.sum(1)
        return np.where(s > 0, pos[:, 1] / np.where(s > 0, s, 1), 0.5)

    def valores(p, c):
        v_push = (cond * (1 - c)[None, :]).sum(1) + (cond * c[None, :] * ganho).sum(1)
        q = cond * p[None, :]
        massa = q.sum(1)
        v_call = (q * ganho).sum(1)
        return v_push, -0.5, v_call, -massa, massa

    for t in range(1, iteracoes + 1):
        p, c = rm(rp), rm(rc)
        v_push, v_fold, _, _, _ = valores(p, c)
        u = p * v_push + (1 - p) * v_fold
        rp[:, 0] = np.maximum(rp[:, 0] + v_fold - u, 0)
        rp[:, 1] = np.maximum(rp[:, 1] + v_push - u, 0)
        ap += t * p
        p = rm(rp)
        _, _, v_call, v_fold_bb, _ = valores(p, c)
        u = c * v_call + (1 - c) * v_fold_bb
        rc[:, 0] = np.maximum(rc[:, 0] + v_fold_bb - u, 0)
        rc[:, 1] = np.maximum(rc[:, 1] + v_call - u, 0)
        ac += t * c
    norma = iteracoes * (iteracoes + 1) / 2
    p, c = ap / norma, ac / norma
    v_push, v_fold, v_call, v_fold_bb, massa = valores(p, c)
    return p, c, v_push - v_fold, (v_call - v_fold_bb) / np.where(massa > 0, massa, 1)


def pct(freq: np.ndarray) -> float:
    """Porcentagem do range (por combos) que joga."""
    return float(100 * (COMBOS * freq).sum() / 1326)


def lista(v: np.ndarray) -> list[float]:
    return [round(float(x), CASAS) for x in v]


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="Grava a fixture do push/fold heads-up resolvido por CFR+ (numpy).")
    ap.add_argument("--stacks", type=float, nargs="+", default=[10.0, 15.0])
    ap.add_argument("--iteracoes", type=int, default=30000)
    ap.add_argument("--destino", type=Path, default=FIXTURE)
    ap.add_argument("--sem-gravar", action="store_true", help="só imprime os agregados")
    a = ap.parse_args(argv)
    pares, eq = ler_equity()
    saida = {
        "sobre": "Push/fold heads-up (SB contra BB, sem rake, sem ante), equilíbrio resolvido por CFR+ em numpy "
                 "(preflop/validacao/pushfold.py), independente do motor Rust. Por stack: frequência de push do SB e de "
                 "call do BB por classe (ordem das classes do motor), EV em bb de cada uma menos o do fold (o do call "
                 "dado que o BB está no nó) e a porcentagem do range por combos.",
        "gerado_por": "preflop/validacao/pushfold.py",
        "equity_hu_sha256": hashlib.sha256(EQUITY.read_bytes()).hexdigest(),
        "iteracoes": a.iteracoes,
        "classes": CLASSES,
        "stacks": {},
    }
    for s in a.stacks:
        p, c, evp, evc = resolver(pares, eq, s, a.iteracoes)
        print(f"{s:g} bb: push {pct(p):.2f}%, call {pct(c):.2f}%")
        saida["stacks"][f"{s:g}"] = {
            "push": lista(p), "call": lista(c), "ev_push": lista(evp), "ev_call": lista(evc),
            "push_pct": round(pct(p), 4), "call_pct": round(pct(c), 4),
        }
    if not a.sem_gravar:
        a.destino.write_text(json.dumps(saida, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8", newline="\n")
        print(f"gravado: {a.destino}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
