import copy
import json

import pytest

import sanidade as z
import sintetico as s
from conftest import AQUI

FIXTURE = AQUI / "dados" / "6max-mini.json"


def regras(viols, sev="erro"):
    return {(v["regra"], v["no"], v["mao"]) for v in viols if v["severidade"] == sev}


@pytest.fixture
def t6():
    return s.tabela("6max")


@pytest.fixture
def t9():
    return s.tabela("9max")


def test_sintetica_limpa(t6, t9):
    assert z.checar_tabela(t6) == []
    assert z.checar_tabela(t9) == []
    assert z.checar_formatos(t6, t9) == []


def test_aa_folda(t6):
    no = s.no_de(t6, "6max:UTG raise 2.5|BB")
    no["maos"]["AA"] = {"freq": [1.0, 0.0, 0.0], "evBb": [0.0, 3.0, 5.0]}
    r = regras(z.checar_tabela(s.refazer_totais(t6)))
    assert ("aa-kk", "6max:UTG raise 2.5|BB", "AA") in r


def test_kk_nao_abre_tudo_no_utg(t6):
    s.no_de(t6, "6max:|UTG")["maos"]["KK"] = {"freq": [0.1, 0.9], "evBb": [0.0, 2.0]}
    r = regras(z.checar_tabela(s.refazer_totais(t6)))
    assert ("aa-kk", "6max:|UTG", "KK") in r


def test_aa_limp_no_sb_e_so_aviso(t6):
    s.no_de(t6, "6max:|SB")["maos"]["AA"] = {"freq": [0.0, 0.6, 0.4], "evBb": [0.0, 2.0, 2.0]}
    v = z.checar_tabela(s.refazer_totais(t6))
    assert ("aa-kk", "6max:|SB", "AA") in regras(v, "aviso")
    assert not any(x["regra"] == "aa-kk" for x in v if x["severidade"] == "erro")


def test_72o_no_utg(t6):
    s.no_de(t6, "6max:|UTG")["maos"]["72o"] = {"freq": [0.5, 0.5], "evBb": [0.0, 0.0]}
    assert ("72o-utg", "6max:|UTG", "72o") in regras(z.checar_tabela(s.refazer_totais(t6)))


def test_rfi_nao_monotono():
    t = s.tabela("6max", rfi={"UTG": 0.16, "HJ": 0.25, "CO": 0.19, "BTN": 0.40, "SB": 0.45})
    v = [x for x in z.checar_tabela(t) if x["regra"] == "rfi-monotono"]
    assert [(x["no"], x["severidade"]) for x in v] == [("6max:|CO", "erro")]
    assert "CO abre 19,8%, menos que o HJ (25,3%)" in v[0]["detalhe"]


def test_bb_defende_menos_contra_btn():
    t = s.tabela("6max", defesa={"UTG": 0.70, "HJ": 0.48, "CO": 0.55, "BTN": 0.40})
    v = z.checar_tabela(t)
    assert ("bb-defesa", "6max:BTN raise 2.5|BB", None) in regras(v)
    assert ("bb-defesa", "6max:HJ raise 2.5|BB", None) in regras(v, "aviso")


def test_soma_e_ev_fold(t6):
    no = s.no_de(t6, "6max:|CO")
    no["maos"]["K9s"] = {"freq": [0.52, 0.5], "evBb": [0.0, 0.0]}
    no["maos"]["Q2o"] = {"freq": [1.0, 0.0], "evBb": [0.1, -1.0]}
    r = regras(z.checar_tabela(t6))
    assert ("estrutura", "6max:|CO", "K9s") in r
    assert ("ev-fold", "6max:|CO", "Q2o") in r


def test_classe_faltando(t6):
    del s.no_de(t6, "6max:|HJ")["maos"]["T9s"]
    v = [x for x in z.checar_tabela(t6) if x["regra"] == "estrutura"]
    assert v and "faltam 1 classes" in v[0]["detalhe"]


def test_raise_com_ev_muito_abaixo_do_fold(t6):
    s.no_de(t6, "6max:|CO")["maos"]["94o"] = {"freq": [0.0, 1.0], "evBb": [0.0, -2.0]}
    r = regras(z.checar_tabela(s.refazer_totais(t6)))
    assert ("ev-coerente", "6max:|CO", "94o") in r


def test_mistura_indiferente_nao_e_violacao(t6):
    s.no_de(t6, "6max:|CO")["maos"]["94o"] = {"freq": [0.4, 0.6], "evBb": [0.0, -0.01]}
    v = z.checar_tabela(s.refazer_totais(t6))
    assert not any(x["mao"] == "94o" and x["regra"] == "ev-coerente" for x in v)
    # mas a 94o jogando 60% com a 94s (dominante, EV −1 jogando) foldando é dominância
    assert any(x["mao"] == "94o" and x["regra"] == "dominancia" and "94s" in x["detalhe"] for x in v)


def test_a2o_abre_mais_que_a5o(t6):
    no = s.no_de(t6, "6max:|BTN")
    no["maos"]["A2o"] = {"freq": [0.0, 1.0], "evBb": [0.0, 0.5]}
    no["maos"]["A5o"] = {"freq": [1.0, 0.0], "evBb": [0.0, -0.4]}
    v = [x for x in z.checar_tabela(s.refazer_totais(t6)) if x["regra"] == "dominancia"]
    assert any(x["mao"] == "A2o" and "A5o" in x["detalhe"] and x["severidade"] == "erro" for x in v)


def test_dominancia_na_margem_e_aviso(t6):
    no = s.no_de(t6, "6max:|BTN")
    no["maos"]["A2o"] = {"freq": [0.0, 1.0], "evBb": [0.0, 0.01]}
    no["maos"]["A5o"] = {"freq": [1.0, 0.0], "evBb": [0.0, -0.02]}
    v = [x for x in z.checar_tabela(s.refazer_totais(t6)) if x["regra"] == "dominancia" and x["mao"] == "A2o"]
    assert v and all(x["severidade"] == "aviso" for x in v)


def test_suited_acima_do_offsuit(t6):
    no = s.no_de(t6, "6max:|UTG")
    no["maos"]["KJo"] = {"freq": [0.0, 1.0], "evBb": [0.0, 0.3]}
    no["maos"]["KJs"] = {"freq": [1.0, 0.0], "evBb": [0.0, -0.3]}
    r = regras(z.checar_tabela(s.refazer_totais(t6)))
    assert ("dominancia", "6max:|UTG", "KJo") in r


def test_pares_de_dominancia():
    p = set(z.PARES_DOMINANCIA)
    assert ("A2o", "A5o") in p and ("22", "AA") in p and ("K7o", "K7s") in p and ("T8s", "T9s") in p
    assert ("A5s", "A6s") not in p and ("A6s", "A5s") not in p  # a wheel quebra a dominância
    assert all(a != b for a, b in p)


def test_fora_do_caminho_vira_aviso(t6):
    # o BB num squeeze que nunca acontece (ninguém paga o open do CO): EV incoerente ali é aviso
    co = s.no_de(t6, "6max:|CO")
    sq = s.montar_no("6max", "CO raise 2.5, BTN call", "BB", ["fold", "call", "raise-12.5"], [s.topo(0.05), s.topo(0.3)])
    sq["maos"]["55"] = {"freq": [0.0, 1.0, 0.0], "evBb": [0.0, 0.3, 1.5]}
    vs_btn = s.montar_no("6max", "CO raise 2.5", "BTN", ["fold", "call", "raise-8.5"], [s.topo(0.08)])
    t6["nos"] += [vs_btn, sq]
    assert co["freqTotal"][1] > 0 and vs_btn["freqTotal"][1] == 0
    v = [x for x in z.checar_tabela(t6) if x["mao"] == "55" and x["regra"] == "ev-coerente"]
    assert len(v) == 1 and v[0]["severidade"] == "aviso" and "fora do caminho" in v[0]["detalhe"]


def test_9max_utg_mais_largo_que_6max(t6):
    t9 = s.tabela("9max", rfi={**s.RFI_9, "UTG": 0.20, "UTG+1": 0.20, "MP": 0.20})
    v = [x for x in z.checar_formatos(t6, t9) if x["regra"] == "9max-apertado"]
    assert {x["no"] for x in v} == {"9max:|UTG", "9max:|UTG+1", "9max:|MP"}


def test_9max_lj_diferente_do_utg_6max(t6, t9):
    lj = s.no_de(t9, "9max:|LJ")
    for c in ["A9o", "KTo", "QJo", "T9s", "98s", "87s", "76s", "65s", "A8o", "K9s", "Q9s", "J9s"]:
        lj["maos"][c] = {"freq": [0.0, 1.0], "evBb": [0.0, 0.2]}
    s.refazer_totais(t9)
    v = [x for x in z.checar_formatos(t6, t9) if x["regra"] == "9max-isomorfo"]
    assert [(x["no"], x["severidade"]) for x in v] == [("9max:|LJ", "erro")]


def test_9max_uma_mao_diferente_e_aviso(t6, t9):
    s.no_de(t9, "9max:|LJ")["maos"]["T9s"] = {"freq": [0.9, 0.1], "evBb": [0.0, 0.0]}
    v = [x for x in z.checar_formatos(t6, t9) if x["regra"] == "9max-isomorfo"]
    assert [(x["no"], x["severidade"], x["mao"]) for x in v] == [("9max:|LJ", "aviso", "T9s")]


def test_id_equivalente():
    assert z.id_equivalente_6max("9max:LJ raise 2.5, BB raise 10|LJ") == "6max:UTG raise 2.5, BB raise 10|UTG"
    assert z.id_equivalente_6max("9max:|UTG+1") is None
    assert z.id_equivalente_6max("9max:MP raise 2.5|BB") is None


def test_fixture_do_app():
    """A fixture do app (números inventados) é bem formada e tem RFI e defesa do BB na ordem certa."""
    t = json.loads(FIXTURE.read_text(encoding="utf-8"))
    v = z.checar_tabela(t)
    assert not [x for x in v if x["regra"] in ("estrutura", "ev-fold", "rfi-monotono", "bb-defesa", "aa-kk", "72o-utg")]
    rfi = z.rfi_por_posicao(t)
    assert list(rfi) == ["UTG", "HJ", "CO", "BTN"] and abs(rfi["UTG"] - 0.17) < 0.005


def test_cli(tmp_path, t6, capsys):
    arq = tmp_path / "6max.json"
    t = copy.deepcopy(t6)
    s.no_de(t, "6max:UTG raise 2.5|BB")["maos"]["KK"] = {"freq": [1.0, 0.0, 0.0], "evBb": [0.0, 1.0, 2.0]}
    arq.write_text(json.dumps(s.refazer_totais(t)), encoding="utf-8")
    saida = tmp_path / "v.json"
    assert z.main([str(arq), "--json", str(saida)]) == 1
    assert "aa-kk" in capsys.readouterr().out
    assert any(x["mao"] == "KK" for x in json.loads(saida.read_text(encoding="utf-8")))
    arq.write_text(json.dumps(t6), encoding="utf-8")
    assert z.main([str(arq)]) == 0
