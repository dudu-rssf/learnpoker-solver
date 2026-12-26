"""Compara a nossa tabela de ranges com os números citados nos livros e na web.

Uso:
    python livros.py <ranges.json> [--referencias a.json b.json ...] [--json saida.json]

Por padrão lê referencias-livros.json (livros, com página; só quando está aqui, porque fica fora do repositório público) e referencias-web.json (números agregados publicados de graça
por sites de solver, com URL e data de acesso). Para cada referência: o nosso número, o da fonte, a diferença em pontos
percentuais e se está dentro da faixa declarada. Referências "informativo" (premissas longe das nossas) aparecem mas não
reprovam. Avisa quando o teto de rake da fonte é outro que o da tabela (aí compare também com um solve
no teto da fonte). Código de saída 1 se alguma referência de "conferencia" ficar fora da faixa.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from comum import carregar, indice_nos, k_acao, tipo_acao, total_nao_fold, totais  # noqa: E402

AQUI = Path(__file__).resolve().parent
REFERENCIAS = [AQUI / "referencias-livros.json", AQUI / "referencias-web.json"]


def referencias_padrao() -> list[Path]:
    """As referências padrão que existem aqui: o referencias-livros.json fica fora do repositório público
    (números de livro, sem URL), e aí só a web entra."""
    return [x for x in REFERENCIAS if x.exists()]


def juntar(arquivos: list[dict]) -> dict:
    """Junta vários arquivos de referência: fontes (nome único), referências e sem_comparacao."""
    out: dict = {"fontes": {}, "referencias": [], "sem_comparacao": []}
    ids: set[str] = set()
    for refs in arquivos:
        for nome, f in refs["fontes"].items():
            if nome in out["fontes"] and out["fontes"][nome] != f:
                raise ValueError(f"fonte {nome} definida de dois jeitos")
            out["fontes"][nome] = f
        for r in refs["referencias"]:
            if r["id"] in ids:
                raise ValueError(f"referência repetida: {r['id']}")
            ids.add(r["id"])
            out["referencias"].append(r)
        out["sem_comparacao"] += refs.get("sem_comparacao", [])
    return out


def teto_rake_bb(premissas: dict) -> float | None:
    """'5% com teto de 3 bb, sem rake sem flop' -> 3.0; 'sem rake' -> 0."""
    texto = str(premissas.get("rake", ""))
    if re.search(r"sem rake(?! sem flop)", texto) and "%" not in texto:
        return 0.0
    m = re.search(r"teto de ([\d.,]+) ?bb", texto)
    return float(m.group(1).replace(",", ".")) if m else None


def metrica(no: dict, ref: dict) -> float | None:
    if ref["metrica"] == "nao_fold":
        return total_nao_fold(no)
    if ref["metrica"] == "acao":
        t = totais(no)
        ks = [k for k, a in enumerate(no["acoes"]) if tipo_acao(a["id"]) == ref["acao"]]
        return sum(t[k] for k in ks) if ks else None
    raise ValueError(f"métrica desconhecida: {ref['metrica']}")


def comparar(t: dict, refs: dict) -> list[dict]:
    ix = indice_nos(t)
    teto = teto_rake_bb(t.get("premissas", {}))
    out = []
    for ref in refs["referencias"]:
        fonte = refs["fontes"][ref["fonte"]]
        r = {"id": ref["id"], "fonte": ref["fonte"], "pagina": ref.get("pagina", "web"), "livro_pct": ref["valor_pct"],
             "faixa_pp": ref["faixa_pp"], "uso": ref["uso"], "nota": ref.get("nota", "")}
        if "nos_regex" in ref:
            rx = re.compile(ref["nos_regex"])
            nos = [n for i, n in ix.items() if rx.match(i)]
            r["no"] = f"{len(nos)} nós ({ref['nos_regex']})"
        else:
            nos = [ix[ref["no"]]] if ref["no"] in ix else []
            r["no"] = ref["no"]
        valores = [v for v in (metrica(n, ref) for n in nos) if v is not None]
        if not valores:
            r.update(nosso_pct=None, dif_pp=None, status="sem nó")
            out.append(r)
            continue
        nosso = 100 * sum(valores) / len(valores)
        dif = nosso - ref["valor_pct"]
        dentro = abs(dif) <= ref["faixa_pp"]
        r.update(nosso_pct=round(nosso, 1), dif_pp=round(dif, 1),
                 status=("dentro" if dentro else "fora") if ref["uso"] == "conferencia" else ("informativo, dentro" if dentro else "informativo, fora"))
        tf = fonte.get("rake_teto_bb")
        if teto is not None and tf is not None and abs(teto - tf) > 1e-9:
            livro = "é sem rake" if tf == 0 else f"usa teto de {br(tf)} bb"  # fonte sem teto declarado (None) não avisa
            r["aviso_rake"] = f"{ref['fonte']} {livro} e a tabela tem teto de {br(teto)} bb"
        out.append(r)
    return out


def br(x: float, casas: int | None = None) -> str:
    texto = f"{x:.{casas}f}" if casas is not None else f"{x:g}"
    return texto.replace(".", ",")


def imprimir(t: dict, res: list[dict], refs: dict) -> None:
    print(f"Tabela {t['formato']}, rake: {t.get('premissas', {}).get('rake')}")
    for nome, f in refs["fontes"].items():
        onde = f" ({f['url']}, lido em {f['acesso']})" if f.get("url") else ""
        print(f"  {nome}: {f['obra']}{onde}. Premissas: {f['premissas']}.")
    print()
    print(f"{'referência':22} {'página':9} {'nosso':>7} {'fonte':>7} {'dif.':>7} {'faixa':>6}  status")
    for r in res:
        nosso = "-" if r["nosso_pct"] is None else br(r["nosso_pct"], 1) + "%"
        dif = "-" if r["dif_pp"] is None else ("+" if r["dif_pp"] >= 0 else "") + br(r["dif_pp"], 1)
        print(f"{r['id']:22} {r['pagina']:9} {nosso:>7} {br(r['livro_pct'], 1) + '%':>7} {dif:>7} {'±' + br(r['faixa_pp']):>6}  {r['status']}")
    avisos = sorted({r["aviso_rake"] for r in res if r.get("aviso_rake")})
    for a in avisos:
        print(f"AVISO rake: {a}; parte da diferença vem daí (rake maior aperta os ranges). Compare também com um solve no teto da fonte.")
    n_fora = sum(r["status"] == "fora" for r in res)
    n_conf = sum(r["uso"] == "conferencia" and r["nosso_pct"] is not None for r in res)
    print(f"\n{n_conf - n_fora} de {n_conf} referências de conferência dentro da faixa; {n_fora} fora.")
    if refs.get("sem_comparacao"):
        print("Números das fontes sem comparação: " + "; ".join(f"{x['fonte']} {x['pagina']} ({x['motivo']})" for x in refs["sem_comparacao"]))


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Compara a tabela de ranges com os números dos livros e da web.")
    ap.add_argument("ranges")
    ap.add_argument("--referencias", nargs="+")
    ap.add_argument("--json")
    a = ap.parse_args(argv)
    if a.referencias is None:
        a.referencias = [str(x) for x in referencias_padrao()]
        for x in REFERENCIAS:
            if not x.exists():
                print(f"(sem {x.name}: comparação sem essas referências)")
        if not a.referencias:
            raise SystemExit("nenhum arquivo de referência: " + ", ".join(x.name for x in REFERENCIAS))
    t = carregar(a.ranges)
    refs = juntar([json.loads(Path(x).read_text(encoding="utf-8")) for x in a.referencias])
    res = comparar(t, refs)
    imprimir(t, res, refs)
    if a.json:
        Path(a.json).write_text(json.dumps(res, ensure_ascii=False, indent=1), encoding="utf-8")
    return 1 if any(r["status"] == "fora" for r in res) else 0


if __name__ == "__main__":
    sys.exit(main())
