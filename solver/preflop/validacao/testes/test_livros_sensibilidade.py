import copy
import json

import pytest

import livros
import sensibilidade as sens
import sintetico as s
from conftest import AQUI

FIXTURE = AQUI / "dados" / "6max-mini.json"


LIVROS = livros.REFERENCIAS[0]
precisa_livros = pytest.mark.skipif(
    not LIVROS.exists(),
    reason="referencias-livros.json não está aqui (fica fora do repositório público: números de livro, sem URL)",
)


def refs():
    return json.loads(livros.REFERENCIAS[0].read_text(encoding="utf-8"))


def refs_web():
    return json.loads(livros.REFERENCIAS[1].read_text(encoding="utf-8"))


@precisa_livros
def test_referencias_bem_formadas():
    r = refs()
    ids = [x["id"] for x in r["referencias"]]
    assert len(ids) == len(set(ids))
    for x in r["referencias"]:
        assert x["fonte"] in r["fontes"] and x["pagina"].startswith("p.")
        assert x["uso"] in ("conferencia", "informativo") and x["faixa_pp"] > 0
        assert ("no" in x) != ("nos_regex" in x)
        assert x["metrica"] == "nao_fold" or x["acao"] in ("fold", "call", "raise", "limp", "check", "allin")
    # as três ações do BB contra cada open somam 100% no livro (com o arredondamento dele)
    por_no = {}
    for x in r["referencias"]:
        if x["fonte"] == "MPT" and x.get("no", "").endswith("|BB") and x["metrica"] == "acao" and "limp" not in x["no"]:
            por_no.setdefault(x["no"], 0.0)
            por_no[x["no"]] += x["valor_pct"]
    assert len(por_no) == 5 and all(abs(v - 100) <= 0.25 for v in por_no.values())


@precisa_livros
def test_fixture_contra_livros():
    """Os números esperados saem do arquivo privado de referências; aqui só ficam os da fixture."""
    t = json.loads(FIXTURE.read_text(encoding="utf-8"))
    r = refs()
    ref = {x["id"]: x for x in r["referencias"]}
    res = {x["id"]: x for x in livros.comparar(t, r)}
    # fixture: UTG abre 17,0% (freqTotal 0,17)
    utg = res["mpt-rfi-utg"]
    assert utg["nosso_pct"] == 17.0 and utg["dif_pp"] == round(17.0 - ref["mpt-rfi-utg"]["valor_pct"], 1)
    assert utg["status"] == ("dentro" if abs(utg["dif_pp"]) <= ref["mpt-rfi-utg"]["faixa_pp"] else "fora")
    # a fixture não tem limp no SB nem o nó do limp: sem nó
    assert res["mpt-sb-limp"]["status"] == "sem nó" and res["mpt-bb-limp-raise"]["status"] == "sem nó"
    # SB da fixture: fold 60%
    sb = ref["mpt-sb-fold"]
    assert res["mpt-sb-fold"]["status"] == ("dentro" if abs(60.0 - sb["valor_pct"]) <= sb["faixa_pp"] else "fora")
    # BB contra o UTG: fold 0,70
    bb = ref["mpt-bb-utg-fold"]
    assert res["mpt-bb-utg-fold"]["nosso_pct"] == 70.0
    assert res["mpt-bb-utg-fold"]["status"] == ("dentro" if abs(70.0 - bb["valor_pct"]) <= bb["faixa_pp"] else "fora")
    # a média dos opener contra 3-bet (UTG 0,598 e BTN 0,489 de não-fold), informativo
    j = res["janda-defesa-3bet"]
    assert j["no"].startswith("2 nós") and abs(j["nosso_pct"] - 100 * (1 - (0.402 + 0.511) / 2)) < 0.15
    assert j["status"].startswith("informativo")
    teto = livros.br(r["fontes"]["MPT"]["rake_teto_bb"])
    assert f"teto de {teto} bb" in utg["aviso_rake"]


def test_referencias_web_bem_formadas():
    r = refs_web()
    for f in r["fontes"].values():
        assert f["url"].startswith("https://") and f["acesso"] == "2026-12-25" and "premissas" in f
    for x in r["referencias"]:
        assert x["fonte"] in r["fontes"] and x["pagina"] == "web" and 0 <= x["valor_pct"] <= 100
        assert x["uso"] in ("conferencia", "informativo") and x["faixa_pp"] > 0
    # fold, call e 3-bet do BB de uma mesma fonte e nó somam 100% (com o arredondamento da página)
    trios = {}
    for x in r["referencias"]:
        if x.get("no", "").endswith("|BB") and x["metrica"] == "acao" and "limp" not in x["no"]:
            trios.setdefault((x["fonte"], x["no"]), {})[x["acao"]] = x["valor_pct"]
    completos = [v for v in trios.values() if len(v) == 3]
    assert len(completos) >= 7 and all(abs(sum(v.values()) - 100) <= 0.25 for v in completos)
    # juntar com os livros (quando estão aqui) não repete id nem fonte
    if LIVROS.exists():
        j = livros.juntar([refs(), r])
        assert len(j["referencias"]) == len(refs()["referencias"]) + len(r["referencias"])


def test_juntar_rejeita_repetida():
    r = refs_web()
    try:
        livros.juntar([r, r])
    except ValueError as e:
        assert "repetida" in str(e)
    else:
        raise AssertionError("aceitou id repetido")


def test_fixture_contra_web():
    t = json.loads(FIXTURE.read_text(encoding="utf-8"))
    res = {r["id"]: r for r in livros.comparar(t, livros.juntar(([refs()] if LIVROS.exists() else []) + [refs_web()]))}
    # UTG da fixture abre 17,0% contra 17,6% da Pokalab: dentro de ±5
    assert res["pk-rfi-utg"]["dif_pp"] == -0.6 and res["pk-rfi-utg"]["status"] == "dentro"
    # o GTO Preflop tem teto de 4 bb: avisa; a Pokalab não declara teto: não avisa
    assert "teto de 4 bb" in res["gp-rfi-btn"]["aviso_rake"] and "aviso_rake" not in res["pk-rfi-utg"]
    # ART/GTO usa open de 2 bb: só informativo, nunca reprova
    assert all(v["status"].startswith("informativo") or v["status"] == "sem nó" for k, v in res.items() if k.startswith("ag-"))


def test_rake_do_texto():
    assert livros.teto_rake_bb({"rake": "5% com teto de 3 bb, sem rake sem flop"}) == 3.0
    assert livros.teto_rake_bb({"rake": "5% com teto de 0,6 bb, sem rake sem flop"}) == 0.6
    assert livros.teto_rake_bb({"rake": "sem rake"}) == 0.0


@precisa_livros
def test_livros_cli(tmp_path, capsys):
    t = json.loads(FIXTURE.read_text(encoding="utf-8"))
    assert livros.main([str(FIXTURE)]) == 1  # a fixture tem referências fora da faixa
    out = capsys.readouterr().out
    assert "mpt-rfi-utg" in out and "Números das fontes sem comparação" in out
    # uma tabela que bate em tudo o que é conferência sai com 0
    r = refs()
    so_rfi = {**r, "referencias": [x for x in r["referencias"] if x["id"].startswith("mpt-rfi")]}
    arq = tmp_path / "refs.json"
    arq.write_text(json.dumps(so_rfi), encoding="utf-8")
    assert livros.main([str(FIXTURE), "--referencias", str(arq)]) == 0
    assert t["formato"] == "6max"


def test_padrao_sem_livros(tmp_path, monkeypatch, capsys):
    # sem referencias-livros.json (repositório público), o padrão usa só as que existem
    monkeypatch.setattr(livros, "REFERENCIAS", [tmp_path / "nao-existe.json", livros.REFERENCIAS[1]])
    assert livros.referencias_padrao() == [livros.REFERENCIAS[1]]
    assert livros.main([str(FIXTURE)]) in (0, 1)
    out = capsys.readouterr().out
    assert "pk-rfi-utg" in out and "mpt-" not in out and "nao-existe.json" in out
    # nenhuma referência: erro claro
    monkeypatch.setattr(livros, "REFERENCIAS", [tmp_path / "nao-existe.json"])
    with pytest.raises(SystemExit, match="nenhum arquivo de referência"):
        livros.main([str(FIXTURE)])


def test_sensibilidade_igual():
    t = s.tabela("6max")
    r = sens.comparar(t, copy.deepcopy(t))
    assert r["dif_media_geral"] == 0 and all(n["dif_media"] == 0 and n["delta_total_max"] == 0 for n in r["nos"])


def test_sensibilidade_conta():
    a = s.tabela("6max")
    b = copy.deepcopy(a)
    no = s.no_de(b, "6max:|BTN")
    no["maos"]["K2o"]["freq"] = [0.5, 0.5]  # 12 combos mudam 50%
    no["maos"]["AA"]["freq"] = [1.0, 0.0]  # 6 combos mudam 100%
    s.refazer_totais(b)
    r = sens.comparar(a, b)
    n = next(x for x in r["nos"] if x["no"] == "6max:|BTN")
    assert abs(n["dif_media"] - (12 * 0.5 + 6 * 1.0) / 1326) < 1e-12
    assert [m["mao"] for m in n["maos"][:2]] == ["AA", "K2o"]
    k2o_jogava = s.no_de(a, "6max:|BTN")["maos"]["K2o"]["freq"][1] == 1.0
    esperado = (-6 + (-6 if k2o_jogava else 6)) / 1326
    assert abs(n["delta_total"]["raise-2.5"] - esperado) < 0.002
    assert r["pior"] == "6max:|BTN"


def test_sensibilidade_chegada_pesa():
    a = s.tabela("6max")
    b = copy.deepcopy(a)
    no = s.no_de(b, "6max:UTG raise 2.5, BB raise 10|UTG")
    # 72o não chega ao nó (chegada 0 nos dois lados): mudar a estratégia dela não conta
    no["maos"]["72o"]["freq"] = [0.0, 1.0, 0.0]
    r = sens.comparar(a, b)
    assert next(x for x in r["nos"] if x["no"] == no["id"])["dif_media"] == 0


def test_sensibilidade_acoes_diferentes_e_cli(tmp_path, capsys):
    a = s.tabela("6max")
    b = copy.deepcopy(a)
    b["nos"] = [n for n in b["nos"] if n["id"] != "6max:|HJ"]
    pa, pb = tmp_path / "a.json", tmp_path / "b.json"
    pa.write_text(json.dumps(a), encoding="utf-8")
    pb.write_text(json.dumps(b), encoding="utf-8")
    assert sens.main([str(pa), str(pb), "--limite", "0.01"]) == 0
    assert "só no primeiro: 1" in capsys.readouterr().out
    assert sens.main([str(pa), str(FIXTURE), "--limite", "0.01"]) == 1
