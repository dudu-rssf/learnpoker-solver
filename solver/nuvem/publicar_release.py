"""Publica as tabelas de uma rodada conferida como release pública do repositório (roda na máquina do dono).

O workflow só tem `contents: read` e não publica nada. Este script, rodado pelo dono com o `gh`
autenticado na conta dele, baixa os artifacts finais de uma execução do `preflop.yml` e cria a
release com eles. Não executa nada do que baixa: só lê JSON (`json.load`), confere e compacta.

Uso (de qualquer pasta, com o `gh` 2.63.1 ou mais novo):
    python -I solver/nuvem/publicar_release.py --repo <dono>/<repositório> --run <run-id> --sha <commit> [--ensaio]
        [--pasta <pasta nova>] [--rodada-intermediaria]

O que confere antes de publicar:
- a execução: do `.github/workflows/preflop.yml`, disparada à mão (`workflow_dispatch`), concluída
  com sucesso, do próprio repositório, com `head_sha` igual ao `--sha` dado (o commit que o dono
  conferiu) e esse commit no branch padrão (uma tag com o nome do branch não passa);
- os artifacts: `ranges-<formato>-rN`, `nivel3-<formato>-rN` e `solucao-<formato>-rN` (e os
  `solucao-<cenário>-rN` do formato, se houver), ainda não expirados; os intermediários
  (binários, partes, estado) não entram;
- os arquivos baixados: só arquivos comuns `.json` com nomes simples, sem link e sem `..`, e cada
  um é um JSON válido;
- o manifesto (`manifesto-estado.json` da solução): formato, rodada, commit igual ao `--sha` e o
  hash do código;
- o critério de parada (README, "Quantas rodadas"): a solução final da rodada convergiu ou é a
  amortecida da rodada 3. Uma rodada que ainda pede a seguinte só sai com `--rodada-intermediaria`;
- o alarme de conservação: toda solução dos artifacts `solucao-*` (as rodadas, a amortecida, a
  final e a rodada 0 dos cenários) e todo `*-ev-posicao.json` têm o excesso de realização (a
  lacuna com o R menos a com R = 1) até `MAX_EXCESSO_BB100` em módulo; acima, nem com
  `--rodada-intermediaria`;
- as tabelas: cada `ranges/<nome>.json` tem `formato` igual ao nome do arquivo.

A release leva um `.zip` por artifact, a licença dos dados (CC BY 4.0, `LICENSE-dados.txt`) e o
`SHA256SUMS` dos arquivos, com a tag `tabelas-<formato>-r<N>-<commit curto>` apontando para o
commit conferido. Com `--ensaio`, faz tudo menos criar a release e imprime o comando.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path
from typing import Callable

WORKFLOW = ".github/workflows/preflop.yml"
GH_MINIMO = (2, 63, 1)  # corrige a travessia de caminho do `gh run download` (CVE-2024-54132)
RX_REPO = re.compile(r"[A-Za-z0-9-]{1,39}/[A-Za-z0-9._-]{1,100}")
RX_SHA = re.compile(r"[0-9a-f]{40}")
RX_RUN = re.compile(r"[0-9]{1,20}")
RX_MESA = re.compile(r"(ranges|nivel3|solucao)-(6max|9max)-r([1-3])")
RX_SOLUCAO = re.compile(r"solucao-([0-9A-Za-z-]{1,40})-r([1-3])")
RX_NOME = re.compile(r"[0-9A-Za-z][0-9A-Za-z._-]{0,99}")
RX_ARQ_SOLUCAO = re.compile(r"[0-9A-Za-z-]+-(r[0-9]+(-amortecida)?|final)\.json")
MAX_ARQUIVO = 64 * 1024 * 1024
# o teto do |excesso de realização| em bb/100: o MAX_EXCESSO_BB100 de solver/src/preflop/pontofixo.rs
MAX_EXCESSO_BB100 = 1.0
LICENCA_DADOS = "LICENSE-dados.txt"

Gh = Callable[[list[str]], str]


class Recusa(Exception):
    """Uma conferência falhou: nada é publicado."""


def gh_real(args: list[str]) -> str:
    r = subprocess.run(["gh", *args], capture_output=True, text=True, encoding="utf-8")
    if r.returncode != 0:
        raise Recusa(f"gh {' '.join(args[:3])}...: {r.stderr.strip()[:500]}")
    return r.stdout


def versao_gh(gh: Gh) -> tuple[int, ...]:
    m = re.search(r"gh version (\d+)\.(\d+)\.(\d+)", gh(["--version"]))
    if not m:
        raise Recusa("não consegui ler a versão do gh")
    return tuple(int(x) for x in m.groups())


def conferir_run(run: dict, repo: str, sha: str, padrao: str) -> None:
    """A execução tem de ser deste workflow, à mão, concluída com sucesso, deste repositório e do commit dado."""
    esperado = {
        "path": WORKFLOW,
        "event": "workflow_dispatch",
        "status": "completed",
        "conclusion": "success",
        "head_branch": padrao,
        "head_sha": sha,
    }
    for campo, valor in esperado.items():
        if run.get(campo) != valor:
            raise Recusa(f"a execução tem {campo} = {str(run.get(campo))[:80]!r}, esperado {valor!r}")
    if (run.get("head_repository") or {}).get("full_name") != repo:
        raise Recusa("a execução é de outro repositório")


def escolher_artefatos(artefatos: list[dict]) -> tuple[str, int, list[str]]:
    """(formato, rodada, nomes) dos artifacts finais; recusa se faltar um ou se houver mais de uma rodada."""
    vivos = [a for a in artefatos if not a.get("expired")]
    mesa = {}
    for a in vivos:
        m = RX_MESA.fullmatch(a.get("name", ""))
        if m:
            mesa.setdefault((m.group(2), int(m.group(3))), set()).add(m.group(1))
    if len(mesa) != 1:
        raise Recusa(f"esperava os artifacts finais de um formato e uma rodada, achei {sorted(mesa) or 'nenhum'}")
    (formato, rodada), tipos = next(iter(mesa.items()))
    faltam = {"ranges", "nivel3", "solucao"} - tipos
    if faltam:
        raise Recusa(f"faltam (ou expiraram) os artifacts {sorted(faltam)} de {formato}, rodada {rodada}")
    nomes = [f"ranges-{formato}-r{rodada}", f"nivel3-{formato}-r{rodada}", f"solucao-{formato}-r{rodada}"]
    for a in vivos:
        m = RX_SOLUCAO.fullmatch(a.get("name", ""))
        if m and m.group(1).startswith(formato + "-") and int(m.group(2)) == rodada:
            nomes.append(a["name"])
    return formato, rodada, nomes


def conferir_arvore(pasta: Path) -> list[Path]:
    """Só arquivos comuns .json com nomes simples, sem link; cada um um JSON válido. Devolve os arquivos."""
    arquivos = []
    for base, pastas, arqs in os.walk(pasta, followlinks=False):
        for nome in pastas + arqs:
            p = Path(base) / nome
            rel = p.relative_to(pasta)
            if p.is_symlink() or not RX_NOME.fullmatch(nome) or ".." in rel.parts:
                raise Recusa(f"nome ou tipo recusado: {rel.as_posix()[:200]!r}")
        for nome in arqs:
            p = Path(base) / nome
            rel = p.relative_to(pasta).as_posix()
            if not p.is_file() or not nome.endswith(".json"):
                raise Recusa(f"só arquivos .json: {rel}")
            if p.stat().st_size > MAX_ARQUIVO:
                raise Recusa(f"arquivo grande demais: {rel}")
            try:
                with open(p, encoding="utf-8") as f:
                    json.load(f)
            except (ValueError, UnicodeDecodeError) as e:
                raise Recusa(f"{rel} não é JSON: {e}") from None
            arquivos.append(p)
    if not arquivos:
        raise Recusa(f"artifact vazio: {pasta.name}")
    return sorted(arquivos)


def ler(p: Path) -> dict:
    with open(p, encoding="utf-8") as f:
        d = json.load(f)
    if not isinstance(d, dict):
        raise Recusa(f"{p.name}: esperava um objeto JSON")
    return d


def conferir_manifesto(m: dict, formato: str, rodada: int, sha: str) -> str:
    """Devolve o hash do código do manifesto, conferido."""
    if m.get("formato") != formato or m.get("rodada") != rodada or m.get("sha") != sha:
        raise Recusa(f"manifesto de {m.get('formato')!r}, rodada {m.get('rodada')!r}, commit {str(m.get('sha'))[:40]!r}; "
                     f"esperado {formato}, {rodada}, {sha}")
    codigo = m.get("codigo")
    if not isinstance(codigo, str) or not re.fullmatch(r"[0-9a-f]{16}", codigo):
        raise Recusa("manifesto sem hash do código válido")
    return codigo


def situacao_final(final: dict, rodada: int) -> str:
    """O que o critério de parada diz da solução final da rodada: 'convergiu', 'amortecida' ou 'continua'."""
    if final.get("rodada") != rodada:
        raise Recusa(f"a solução final é da rodada {final.get('rodada')!r}, não da {rodada}")
    if final.get("amortecida") is True:
        return "amortecida"
    if final.get("convergiu") is True:
        return "convergiu"
    return "continua"


def conferir_excesso(baixados: Path, nomes: list[str]) -> int:
    """O alarme de conservação de toda solução e todo EV por posição baixados. Devolve quantos conferiu."""
    n = 0
    for nome in nomes:
        if not nome.startswith(("solucao-", "nivel3-")):
            continue
        saida = baixados / nome / "saida"
        achou = 0
        for p in sorted(saida.glob("*.json")) if saida.is_dir() else []:
            if p.name.endswith("-ev-posicao.json"):
                campo = "excessoRealizacaoBb100"
            elif nome.startswith("solucao-") and RX_ARQ_SOLUCAO.fullmatch(p.name):
                campo = "excesso_realizacao_bb100"
            else:
                continue
            x = ler(p).get(campo)
            if not isinstance(x, (int, float)) or isinstance(x, bool) or not math.isfinite(x):
                raise Recusa(f"{nome}/saida/{p.name} sem o excesso de realização ({campo})")
            if abs(x) > MAX_EXCESSO_BB100:
                raise Recusa(f"{nome}/saida/{p.name}: excesso de realização {x} bb/100, acima de {MAX_EXCESSO_BB100} em módulo "
                             "(o R está criando ou destruindo valor)")
            achou += 1
        if achou == 0:
            raise Recusa(f"{nome} sem solução nem EV por posição para conferir o excesso de realização")
        n += achou
    return n


def conferir_tabelas(pasta: Path) -> list[str]:
    nomes = []
    for p in sorted(pasta.glob("*.json")):
        if ler(p).get("formato") != p.stem:
            raise Recusa(f"ranges/{p.name}: formato diferente do nome do arquivo")
        nomes.append(p.stem)
    if not nomes:
        raise Recusa("ranges sem tabela")
    return nomes


def zipar(pasta: Path, destino: Path) -> None:
    with zipfile.ZipFile(destino, "w", zipfile.ZIP_DEFLATED) as z:
        for p in sorted(x for x in pasta.rglob("*") if x.is_file()):
            info = zipfile.ZipInfo(p.relative_to(pasta).as_posix(), date_time=(2026, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, p.read_bytes())


def sha256(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def achar_licenca() -> Path:
    aqui = Path(__file__).resolve().parent
    for c in (aqui.parents[1] / LICENCA_DADOS, aqui / LICENCA_DADOS):
        if c.is_file():
            return c
    raise Recusa(f"não achei {LICENCA_DADOS} (na raiz do repositório público ou em solver/nuvem/)")


def publicar(repo: str, run_id: str, sha: str, pasta: Path, ensaio: bool, intermediaria: bool, gh: Gh = gh_real) -> list[str]:
    """Faz as conferências, monta a release em `pasta` e (sem `ensaio`) cria a release. Devolve o comando."""
    if not RX_REPO.fullmatch(repo) or not RX_RUN.fullmatch(run_id) or not RX_SHA.fullmatch(sha):
        raise Recusa("--repo <dono>/<repositório>, --run só dígitos, --sha com 40 dígitos hex")
    if versao_gh(gh) < GH_MINIMO:
        raise Recusa(f"o gh precisa ser {'.'.join(map(str, GH_MINIMO))} ou mais novo")
    if pasta.exists() and any(pasta.iterdir()):
        raise Recusa(f"a pasta {pasta} já tem arquivos: use uma nova")
    padrao = json.loads(gh(["api", f"repos/{repo}"]))["default_branch"]
    run = json.loads(gh(["api", f"repos/{repo}/actions/runs/{run_id}"]))
    conferir_run(run, repo, sha, padrao)
    st = json.loads(gh(["api", f"repos/{repo}/compare/{sha}...{padrao}"])).get("status")
    if st not in ("identical", "ahead"):
        raise Recusa(f"o commit {sha} não está no branch {padrao} (compare: {st})")
    artefatos = json.loads(gh(["api", f"repos/{repo}/actions/runs/{run_id}/artifacts?per_page=100"])).get("artifacts", [])
    formato, rodada, nomes = escolher_artefatos(artefatos)
    print(f"execução {run_id}: commit {sha}, {formato}, rodada {rodada}; artifacts: {', '.join(nomes)}")

    baixados = pasta / "baixados"
    for nome in nomes:
        alvo = baixados / nome
        alvo.mkdir(parents=True)
        gh(["run", "download", run_id, "--repo", repo, "--name", nome, "--dir", str(alvo)])
        n = len(conferir_arvore(alvo))
        print(f"  {nome}: {n} arquivos JSON conferidos")
    sol = baixados / f"solucao-{formato}-r{rodada}"
    man = sol / "manifesto-estado.json"
    if not man.is_file():
        raise Recusa(f"a solução não tem manifesto-estado.json")
    codigo = conferir_manifesto(ler(man), formato, rodada, sha)
    final = sol / "saida" / f"{formato}-final.json"
    if not final.is_file():
        raise Recusa(f"a solução não tem saida/{formato}-final.json")
    situacao = situacao_final(ler(final), rodada)
    if situacao == "continua" and not intermediaria:
        raise Recusa(f"a rodada {rodada} não convergiu e não é a última: pelo critério de parada ela pede a rodada {rodada + 1} "
                     "(use --rodada-intermediaria para publicar mesmo assim)")
    print(f"  excesso de realização conferido em {conferir_excesso(baixados, nomes)} arquivos")
    tabelas = conferir_tabelas(baixados / f"ranges-{formato}-r{rodada}")

    release = pasta / "release"
    release.mkdir()
    for nome in nomes:
        zipar(baixados / nome, release / f"{nome}.zip")
    shutil.copyfile(achar_licenca(), release / LICENCA_DADOS)
    assets = sorted(release.iterdir())
    (release / "SHA256SUMS").write_text("".join(f"{sha256(p)}  {p.name}\n" for p in assets), encoding="utf-8", newline="\n")
    assets.append(release / "SHA256SUMS")
    curto = sha[:7]
    tag = f"tabelas-{formato}-r{rodada}-{curto}"
    texto_situacao = {"convergiu": "convergiu (critério de parada)", "amortecida": "amortecida (rodada 3 sem convergir)",
                      "continua": "intermediária (não convergiu; publicada com --rodada-intermediaria)"}[situacao]
    notas = pasta / "notas.md"
    notas.write_text(
        f"Tabelas de pré-flop {formato}, rodada {rodada}: {texto_situacao}.\n\n"
        f"- Execução: https://github.com/{repo}/actions/runs/{run_id}\n"
        f"- Commit: {sha} (hash do código do crate: {codigo})\n"
        f"- Tabelas: {', '.join(tabelas)}\n"
        f"- Arquivos: {', '.join(p.name for p in assets)} (sha256 em SHA256SUMS)\n\n"
        "Os dados desta release (tabelas, soluções, EV por posição e fatores de realização) são distribuídos sob a "
        "Creative Commons Attribution 4.0 International (CC BY 4.0, texto em LICENSE-dados.txt). Atribuição: "
        f"\"Solver de pré-flop do LearnPoker (dudu-rssf), https://github.com/{repo}\". "
        "O código que os gerou segue sob a AGPL-3.0-or-later (LICENSE do repositório).\n",
        encoding="utf-8", newline="\n")
    try:
        gh(["api", f"repos/{repo}/git/ref/tags/{tag}"])
        raise Recusa(f"a tag {tag} já existe")
    except Recusa as e:
        if "já existe" in str(e):
            raise
    comando = ["release", "create", tag, "--repo", repo, "--target", sha,
               "--title", f"Tabelas {formato}, rodada {rodada} ({curto})", "--notes-file", str(notas),
               *[str(p) for p in assets]]
    if ensaio:
        print("ensaio: nada publicado. Comando:\n  gh " + " ".join(f'"{x}"' if " " in x else x for x in comando))
    else:
        print(gh(comando).strip())
    return comando


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="Publica as tabelas de uma rodada conferida como release do repositório.")
    ap.add_argument("--repo", required=True)
    ap.add_argument("--run", required=True)
    ap.add_argument("--sha", required=True, help="o commit conferido (40 dígitos hex)")
    ap.add_argument("--pasta", type=Path, help="pasta nova para o download e os arquivos da release")
    ap.add_argument("--ensaio", action="store_true", help="confere e monta tudo, sem criar a release")
    ap.add_argument("--rodada-intermediaria", action="store_true", help="publica uma rodada que ainda pede a seguinte")
    a = ap.parse_args(argv)
    if shutil.which("gh") is None:
        print("erro: falta o gh (https://cli.github.com)", file=sys.stderr)
        return 1
    pasta = a.pasta or Path(tempfile.mkdtemp(prefix="release-preflop-"))
    try:
        publicar(a.repo, a.run, a.sha.lower(), pasta, a.ensaio, a.rodada_intermediaria)
    except Recusa as e:
        print(f"recusado: {e}", file=sys.stderr)
        return 1
    print(f"arquivos em {pasta}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
