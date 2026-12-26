"""Testes do publicar_release.py com um gh falso (nada sai da máquina)."""

import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import publicar_release as pr  # noqa: E402

REPO = "dono/solver"
SHA = "a" * 40
RUN = "123"


class GhFalso:
    """Responde às chamadas que o script faz; `download` grava os arquivos de cada artifact."""

    def __init__(self, arquivos, run=None, artefatos=None, compare="ahead", tag_existe=False):
        self.arquivos = arquivos  # {artifact: {caminho relativo: conteúdo}}
        self.run = run or {
            "path": pr.WORKFLOW, "event": "workflow_dispatch", "status": "completed", "conclusion": "success",
            "head_branch": "main", "head_sha": SHA, "head_repository": {"full_name": REPO},
        }
        self.artefatos = artefatos if artefatos is not None else [{"name": n, "expired": False} for n in arquivos]
        self.compare = compare
        self.tag_existe = tag_existe
        self.chamadas = []

    def __call__(self, args):
        self.chamadas.append(args)
        if args == ["--version"]:
            return "gh version 2.70.0 (2026-01-01)\n"
        if args[0] == "api":
            url = args[1]
            if url == f"repos/{REPO}":
                return json.dumps({"default_branch": "main"})
            if url == f"repos/{REPO}/actions/runs/{RUN}":
                return json.dumps(self.run)
            if url.startswith(f"repos/{REPO}/compare/"):
                return json.dumps({"status": self.compare})
            if url.startswith(f"repos/{REPO}/actions/runs/{RUN}/artifacts"):
                return json.dumps({"artifacts": self.artefatos})
            if url.startswith(f"repos/{REPO}/git/ref/tags/"):
                if self.tag_existe:
                    return "{}"
                raise pr.Recusa("HTTP 404")
        if args[:2] == ["run", "download"]:
            nome, destino = args[args.index("--name") + 1], Path(args[args.index("--dir") + 1])
            for rel, conteudo in self.arquivos[nome].items():
                p = destino / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(conteudo if isinstance(conteudo, str) else json.dumps(conteudo), encoding="utf-8")
            return ""
        if args[:2] == ["release", "create"]:
            return "https://github.com/dono/solver/releases/tag/" + args[2]
        raise AssertionError(f"chamada inesperada: {args}")


def artefatos_ok(convergiu=True, amortecida=False, rodada=2):
    exc = {"excesso_realizacao_bb100": -0.4}
    return {
        f"ranges-6max-r{rodada}": {"6max.json": {"formato": "6max"}, "6max-iso-HJ.json": {"formato": "6max-iso-HJ"}},
        f"nivel3-6max-r{rodada}": {"saida/6max-ev-posicao.json": {"fonte": "solver", "excessoRealizacaoBb100": 0.12},
                                   "saida/6max-folhas.json": {"folhas": []}},
        f"solucao-6max-r{rodada}": {
            "manifesto-estado.json": {"formato": "6max", "rodada": rodada, "sha": SHA, "codigo": "0123456789abcdef"},
            "saida/6max-final.json": {"rodada": rodada, "convergiu": convergiu, "amortecida": amortecida, **exc},
            f"saida/6max-r{rodada}.json": {"rodada": rodada, **exc},
            "saida/6max-r0.json": {"rodada": 0, **exc},
            f"saida/6max-r{rodada}-spots.json": {"spots": []},
            "realizacao/6max/final/F1.json": {"r": []},
        },
        f"solucao-6max-iso-HJ-r{rodada}": {
            "saida/6max-iso-HJ-r0.json": {"rodada": 0, **exc},
            "saida/6max-iso-HJ-final.json": {"rodada": 0, **exc},
            "saida/6max-iso-HJ-ev-posicao.json": {"fonte": "solver", "excessoRealizacaoBb100": 0.3},
        },
    }


def test_publica_a_rodada_que_convergiu(tmp_path):
    gh = GhFalso(artefatos_ok())
    cmd = pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=False, intermediaria=False, gh=gh)
    assert cmd[:3] == ["release", "create", "tabelas-6max-r2-aaaaaaa"]
    assert cmd[cmd.index("--target") + 1] == SHA
    rel = tmp_path / "p" / "release"
    nomes = sorted(p.name for p in rel.iterdir())
    assert nomes == ["LICENSE-dados.txt", "SHA256SUMS", "nivel3-6max-r2.zip", "ranges-6max-r2.zip",
                     "solucao-6max-iso-HJ-r2.zip", "solucao-6max-r2.zip"]
    assert "Attribution 4.0 International" in (rel / "LICENSE-dados.txt").read_text(encoding="utf-8")
    notas = (tmp_path / "p" / "notas.md").read_text(encoding="utf-8")
    assert "CC BY 4.0" in notas and "convergiu" in notas and "0123456789abcdef" in notas
    assert any(c[:2] == ["release", "create"] for c in gh.chamadas)


def test_ensaio_nao_cria(tmp_path):
    gh = GhFalso(artefatos_ok())
    pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=gh)
    assert not any(c[:2] == ["release", "create"] for c in gh.chamadas)


def test_rodada_que_pede_a_seguinte_e_recusada(tmp_path):
    with pytest.raises(pr.Recusa, match="não convergiu"):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(artefatos_ok(convergiu=False)))
    pr.publicar(REPO, RUN, SHA, tmp_path / "q", ensaio=True, intermediaria=True, gh=GhFalso(artefatos_ok(convergiu=False)))


def test_amortecida_da_rodada_3_sai(tmp_path):
    a = artefatos_ok(convergiu=None, amortecida=True, rodada=3)
    pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(a))


@pytest.mark.parametrize("campo,valor", [
    ("path", ".github/workflows/outro.yml"), ("event", "push"), ("conclusion", "failure"),
    ("head_branch", "main-tag"), ("head_sha", "b" * 40),
])
def test_execucao_errada_e_recusada(tmp_path, campo, valor):
    gh = GhFalso(artefatos_ok())
    gh.run[campo] = valor
    with pytest.raises(pr.Recusa):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=gh)
    assert not any(c[:2] == ["run", "download"] for c in gh.chamadas), "nada é baixado antes de conferir a execução"


def test_commit_fora_do_branch_padrao(tmp_path):
    with pytest.raises(pr.Recusa, match="não está no branch"):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(artefatos_ok(), compare="diverged"))


def test_manifesto_de_outro_commit(tmp_path):
    a = artefatos_ok()
    a["solucao-6max-r2"]["manifesto-estado.json"]["sha"] = "c" * 40
    with pytest.raises(pr.Recusa, match="manifesto"):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(a))


@pytest.mark.parametrize("rel,conteudo", [("x.sh", "echo oi"), ("saida/y.json", "{nao json"), ("..x.json", "{}")])
def test_arquivo_recusado(tmp_path, rel, conteudo):
    a = artefatos_ok()
    a["nivel3-6max-r2"][rel] = conteudo
    with pytest.raises(pr.Recusa):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(a))


def test_tabela_com_formato_errado(tmp_path):
    a = artefatos_ok()
    a["ranges-6max-r2"]["6max.json"] = {"formato": "9max"}
    with pytest.raises(pr.Recusa, match="formato diferente"):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(a))


def test_falta_artifact_ou_expirou(tmp_path):
    a = artefatos_ok()
    lista = [{"name": n, "expired": n.startswith("nivel3")} for n in a]
    with pytest.raises(pr.Recusa, match="nivel3"):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(a, artefatos=lista))


def test_tag_existente(tmp_path):
    with pytest.raises(pr.Recusa, match="já existe"):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(artefatos_ok(), tag_existe=True))


def test_entradas_invalidas(tmp_path):
    for repo, run, sha in [("dono/solver;x", RUN, SHA), (REPO, "12a", SHA), (REPO, RUN, "abc")]:
        with pytest.raises(pr.Recusa, match="--repo"):
            pr.publicar(repo, run, sha, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(artefatos_ok()))


@pytest.mark.parametrize("artefato,arquivo,campo,valor", [
    ("solucao-6max-r2", "saida/6max-final.json", "excesso_realizacao_bb100", 1.5),
    ("solucao-6max-r2", "saida/6max-r0.json", "excesso_realizacao_bb100", -1.01),
    ("solucao-6max-iso-HJ-r2", "saida/6max-iso-HJ-r0.json", "excesso_realizacao_bb100", 3.0),
    ("solucao-6max-iso-HJ-r2", "saida/6max-iso-HJ-ev-posicao.json", "excessoRealizacaoBb100", -2.0),
    ("nivel3-6max-r2", "saida/6max-ev-posicao.json", "excessoRealizacaoBb100", 134.0),
])
def test_excesso_acima_do_teto_e_recusado(tmp_path, artefato, arquivo, campo, valor):
    a = artefatos_ok()
    a[artefato][arquivo][campo] = valor
    with pytest.raises(pr.Recusa, match="excesso de realização"):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=True, gh=GhFalso(a))


def test_amortecida_com_excesso_e_recusada(tmp_path):
    a = artefatos_ok(convergiu=None, amortecida=True, rodada=3)
    a["solucao-6max-r3"]["saida/6max-r3-amortecida.json"] = {"rodada": 3, "excesso_realizacao_bb100": 1.2}
    with pytest.raises(pr.Recusa, match="r3-amortecida.json: excesso"):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(a))


@pytest.mark.parametrize("valor", [None, True, "0.1", "NaN"])
def test_excesso_ausente_ou_invalido_e_recusado(tmp_path, valor):
    a = artefatos_ok()
    if valor is None:
        del a["solucao-6max-r2"]["saida/6max-final.json"]["excesso_realizacao_bb100"]
    elif valor == "NaN":
        a["solucao-6max-r2"]["saida/6max-final.json"] = (
            '{"rodada": 2, "convergiu": true, "amortecida": false, "excesso_realizacao_bb100": NaN}')
    else:
        a["solucao-6max-r2"]["saida/6max-final.json"]["excesso_realizacao_bb100"] = valor
    with pytest.raises(pr.Recusa, match="sem o excesso"):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(a))


def test_cenario_sem_solucao_e_recusado(tmp_path):
    a = artefatos_ok()
    a["solucao-6max-iso-HJ-r2"] = {"saida/6max-iso-HJ-folhas.json": {"folhas": []}}
    with pytest.raises(pr.Recusa, match="sem solução"):
        pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(a))


def test_excesso_no_teto_passa(tmp_path):
    a = artefatos_ok()
    a["solucao-6max-r2"]["saida/6max-final.json"]["excesso_realizacao_bb100"] = -1.0
    a["nivel3-6max-r2"]["saida/6max-ev-posicao.json"]["excessoRealizacaoBb100"] = 1.0
    pr.publicar(REPO, RUN, SHA, tmp_path / "p", ensaio=True, intermediaria=False, gh=GhFalso(a))
