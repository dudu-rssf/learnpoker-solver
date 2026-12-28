"""Testes do posflop.py (preparar, planejar, parte e juntar) numa cópia da pasta, sem o solver: o
`preflop-linha` e o `gerar` são trocados por respostas falsas. Rodar: python -I -m pytest solver/nuvem/testes"""

import importlib.util
import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

SOLVER = Path(__file__).resolve().parents[2]
SRP = "BTN raise 2.5, BB call"
LINHA_3BET = "BTN raise 2.5, SB raise 10, BTN call"


def carregar(raiz):
    spec = importlib.util.spec_from_file_location("posflop_copia", raiz / "nuvem" / "posflop.py")
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


@pytest.fixture
def copia(tmp_path):
    """solver/ mínimo: o script, o ranges_da_origem.py, as famílias e as situações."""
    raiz = tmp_path / "solver"
    (raiz / "nuvem").mkdir(parents=True)
    for f in ("posflop.py", "familias.json"):
        shutil.copy(SOLVER / "nuvem" / f, raiz / "nuvem" / f)
    shutil.copytree(SOLVER / "situacoes", raiz / "situacoes", ignore=shutil.ignore_patterns("*.md", "provisorio.py", "test_*", "__pycache__"))
    return raiz


def folhas_e_final(tmp_path, criterio="convergiu", rodada=2):
    folhas = tmp_path / "6max-folhas.json"
    folhas.write_text(json.dumps({"formato": "6max", "hash_config": "abc", "rodada": rodada, "folhas": []}), encoding="utf-8")
    final = tmp_path / "6max-final.json"
    final.write_text(json.dumps({"rodada": rodada, "convergiu": criterio == "convergiu", "amortecida": criterio == "amortecida"}), encoding="utf-8")
    return folhas, final


def linha_falsa(jogadores_srp=("BB", "BTN")):
    """Resposta do preflop-linha: as linhas do pote simples e do 3-bet do SB para 10 bb existem; as outras não."""
    def run(args, **kw):
        linhas = args[3:]
        saida = []
        for l in linhas:
            if l == SRP:
                saida.append({"linha": l, "jogadores": list(jogadores_srp), "oop": "QQ+,AKs", "ip": "22+,A2s+"})
            elif l == LINHA_3BET:
                saida.append({"linha": l, "jogadores": ["SB", "BTN"], "oop": "KK+", "ip": "99-JJ"})
            else:
                saida.append({"linha": l, "erro": f'a linha "{l}" não chega ao flop no 6max (as mais próximas: "BTN raise 2.5, SB raise 10, BTN call")'})
        return subprocess.CompletedProcess(args, 0, json.dumps({"formato": "6max", "hash_config": "abc", "rodada": 2, "linhas": saida}), "")
    return run


def preparar(m, tmp_path, monkeypatch, selecao="todas", criterio="convergiu", jogadores=("BB", "BTN")):
    folhas, final = folhas_e_final(tmp_path, criterio)
    monkeypatch.setattr(m.subprocess, "run", linha_falsa(jogadores))
    m.main(["preparar", "--folhas", str(folhas), "--final", str(final), "--formato", "6max", "--selecao", selecao,
            "--linha", "preflop-linha", "--permitir-local"])
    return json.loads((m.PREPARO).read_text(encoding="utf-8"))


def test_familias_batem_com_as_trilhas():
    trilhas = SOLVER / "trilhas"
    if not trilhas.is_dir():
        pytest.skip("sem trilhas/ (o repositório público não as tem)")
    esperado = {}
    for f in sorted(trilhas.glob("*.json")):
        # os mapas de ids do conversor (<trilha>.ids.json) moram na mesma pasta e não são trilhas
        if f.name.startswith("exemplo") or f.name.endswith(".ids.json"):
            continue
        t = json.loads(f.read_text(encoding="utf-8"))
        esperado[t["id"]] = [i if isinstance(i, str) else i["situacao"] for i in t["situacoes"]]
    assert json.loads((SOLVER / "nuvem" / "familias.json").read_text(encoding="utf-8"))["familias"] == esperado


def test_linha_do_historico(copia):
    m = carregar(copia)
    s = json.loads((copia / "situacoes" / "srp-flop-kh7d2c.json").read_text(encoding="utf-8"))
    assert m.linha_do_historico(s) == SRP
    s = json.loads((copia / "situacoes" / "3bet-flop-qs7h3d.json").read_text(encoding="utf-8"))
    assert m.linha_do_historico(s) == LINHA_3BET


def test_preparar_trava(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    # uma situação com uma linha que o pré-flop não tem (3-bet para 11 bb)
    arq = copia / "situacoes" / "3bet-flop-adkc6h.json"
    torta = json.loads(arq.read_text(encoding="utf-8"))
    torta["historico"][0]["acoes"][1]["bb"] = 11
    arq.write_text(json.dumps(torta), encoding="utf-8")
    preparo = preparar(m, tmp_path, monkeypatch)
    sit = lambda i: json.loads((copia / "situacoes" / f"{i}.json").read_text(encoding="utf-8"))  # noqa: E731
    # flop de pote simples: ranges da folha e definitivo
    s = sit("srp-flop-kh7d2c")
    assert s["ranges"] == {"oop": "QQ+,AKs", "ip": "22+,A2s+"} and s["ranges_provisorios"] is False
    assert preparo["situacoes"]["srp-flop-kh7d2c"] == {"rua": "flop", "linha_preflop": SRP}
    # flop de pote 3-betado (SB 3-beta para 10 bb): ranges da folha e definitivo
    s = sit("3bet-flop-qs7h3d")
    assert s["ranges"] == {"oop": "KK+", "ip": "99-JJ"} and s["ranges_provisorios"] is False
    assert preparo["situacoes"]["3bet-flop-qs7h3d"] == {"rua": "flop", "linha_preflop": LINHA_3BET}
    # linha que não existe nas folhas: fica com os ranges que tinha, provisória, com o motivo
    s = sit("3bet-flop-adkc6h")
    assert s["ranges"] == torta["ranges"] and s["ranges_provisorios"] is True
    assert "não chega ao flop" in preparo["situacoes"]["3bet-flop-adkc6h"]["motivo"]
    # turn e river: provisórios até o ranges_da_origem.py
    assert sit("barrel-turn-kh7d2c5s")["ranges_provisorios"] is True
    assert sit("river-kh7d2c5stc")["ranges_provisorios"] is True
    # exemplos saem da pasta
    assert not list((copia / "situacoes").glob("exemplo-*.json"))


def test_preparar_rodada_que_nao_fechou(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    preparo = preparar(m, tmp_path, monkeypatch, criterio="continua")
    s = json.loads((copia / "situacoes" / "srp-flop-kh7d2c.json").read_text(encoding="utf-8"))
    assert s["ranges"]["oop"] == "QQ+,AKs" and s["ranges_provisorios"] is True
    assert "critério de parada" in preparo["situacoes"]["srp-flop-kh7d2c"]["motivo"]


def test_preparar_jogadores_trocados(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    preparo = preparar(m, tmp_path, monkeypatch, jogadores=("BTN", "BB"))
    assert json.loads((copia / "situacoes" / "srp-flop-kh7d2c.json").read_text(encoding="utf-8"))["ranges_provisorios"] is True
    assert "chega ao flop com" in preparo["situacoes"]["srp-flop-kh7d2c"]["motivo"]


def test_selecao_leva_as_origens(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    preparo = preparar(m, tmp_path, monkeypatch, selecao="river-blefe")
    ids = set(preparo["situacoes"])
    for r in json.loads((copia / "nuvem" / "familias.json").read_text(encoding="utf-8"))["familias"]["river-blefe"]:
        turn = "barrel-turn-" + r[len("river-"):len("river-") + 8]
        flop = "srp-flop-" + r[len("river-"):len("river-") + 6]
        assert {r, turn, flop} <= ids
    assert {p.stem for p in (copia / "situacoes").glob("*.json")} == ids


TREINO_TURN_RIVER = ["treino-barrel-turn", "treino-defesa-turn", "treino-probe-delay", "treino-turn-3bet",
                     "treino-river-bluff-catch", "treino-river-valor-fino", "treino-river-blefe"]


def test_familias_de_turn_e_river_do_treino(copia, tmp_path, monkeypatch):
    """As famílias de turn e river do treino contínuo existem, cada situação delas tem origem, e a seleção
    das sete leva junto a cadeia inteira (turn e flop de cada river, flop de cada turn), com os turns e rivers
    provisórios até o ranges_da_origem.py."""
    familias = json.loads((copia / "nuvem" / "familias.json").read_text(encoding="utf-8"))["familias"]
    for f in TREINO_TURN_RIVER:
        assert familias.get(f), f
    m = carregar(copia)
    preparo = preparar(m, tmp_path, monkeypatch, selecao=",".join(TREINO_TURN_RIVER))
    ids = set(preparo["situacoes"])
    sit = lambda i: json.loads((copia / "situacoes" / f"{i}.json").read_text(encoding="utf-8"))  # noqa: E731
    for f in TREINO_TURN_RIVER:
        for sid in familias[f]:
            s = sit(sid)
            assert len(s["board"]) in (8, 10) and s["origem"]["situacao"] in ids, sid
            assert s["ranges_provisorios"] is True and preparo["situacoes"][sid]["origem"] == s["origem"]["situacao"]
            cadeia = sid
            while "origem" in sit(cadeia):
                cadeia = sit(cadeia)["origem"]["situacao"]
                assert cadeia in ids, (sid, cadeia)
            assert len(sit(cadeia)["board"]) == 6


def test_selecao_invalida_e_rake(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    with pytest.raises(SystemExit):
        preparar(m, tmp_path, monkeypatch, selecao="nao-existe")
    m = carregar(copia)
    arq = copia / "situacoes" / "srp-flop-kh7d2c.json"
    s = json.loads(arq.read_text(encoding="utf-8"))
    s["rake"] = {"taxa": 0.045, "teto_bb": 3}
    arq.write_text(json.dumps(s), encoding="utf-8")
    with pytest.raises(SystemExit):
        preparar(m, tmp_path, monkeypatch, selecao="cbet-ip-seco")


def test_preparar_fora_do_ci_pede_permissao(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    folhas, final = folhas_e_final(tmp_path)
    monkeypatch.delenv("GITHUB_ACTIONS", raising=False)
    with pytest.raises(SystemExit):
        m.main(["preparar", "--folhas", str(folhas), "--final", str(final), "--formato", "6max", "--selecao", "todas", "--linha", "x"])


def memoria(copia, gb=1.0):
    arq = copia / "memoria.txt"
    arq.write_text("".join(f"{p.stem}: {gb:.2f} GB (sem compressão {gb:.2f} GB)\n" for p in (copia / "situacoes").glob("*.json")), encoding="utf-8")
    return arq


def test_planejar_cadeias_inteiras(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    preparar(m, tmp_path, monkeypatch)
    m.main(["planejar", "--partes", "20", "--fator", "2.5", "--memoria", str(memoria(copia))])
    plano = json.loads(m.PLANO.read_text(encoding="utf-8"))
    sits = m.todas_situacoes()
    vistos = []
    for p in plano["partes"]:
        vistos += p["situacoes"]
        ja = set()
        for i in p["situacoes"]:
            o = (sits[i].get("origem") or {}).get("situacao")
            assert o is None or o in ja, f"{i} antes da origem {o}"
            ja.add(i)
    assert sorted(vistos) == sorted(sits)
    assert len(plano["partes"]) == 20


def test_planejar_recusa_parte_acima_de_5h(copia, tmp_path, monkeypatch, capsys):
    m = carregar(copia)
    preparar(m, tmp_path, monkeypatch)
    with pytest.raises(SystemExit):
        m.main(["planejar", "--partes", "1", "--fator", "2.5", "--memoria", str(memoria(copia, gb=2.0))])
    assert "bastam" in capsys.readouterr().err


def gerar_falso(m, falhar=()):
    """Faz o papel do gerar e do ranges_da_origem.py: grava o .jsonl com a impressão da situação."""
    mod = m.origem_mod()

    def run(args, **kw):
        if str(args[0]).endswith("gerar"):
            arq, saida = Path(args[1]), Path(args[3])
            s = json.loads(arq.read_text(encoding="utf-8"))
            if s["id"] in falhar:
                return subprocess.CompletedProcess(args, 1, "", "gerar: acima de 0,3% do pote")
            linha = {"situacao": s["id"], "ranges_provisorios": s["ranges_provisorios"], "impressao": mod.impressao(s)}
            (saida / f"{s['id']}.jsonl").write_text(json.dumps(linha) + "\n", encoding="utf-8")
            return subprocess.CompletedProcess(args, 0, f"{s['id']}: ok\n", "")
        # ranges_da_origem.py <situação> --de-saida <pasta>: herda a marca e a impressão da origem
        arq = Path(args[5])
        s = json.loads(arq.read_text(encoding="utf-8"))
        o = json.loads((arq.parent / f"{s['origem']['situacao']}.json").read_text(encoding="utf-8"))
        s["ranges_provisorios"] = o["ranges_provisorios"]
        s["origem"]["impressao"] = mod.impressao(o)
        s["origem"]["exploitability_pct_pote"] = 0.2
        arq.write_text(json.dumps(s, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        return subprocess.CompletedProcess(args, 0, "", "")
    return run


def rodar_partes(m, copia, monkeypatch, falhar=()):
    plano = json.loads(m.PLANO.read_text(encoding="utf-8"))
    partes = copia.parent / "partes"
    monkeypatch.setattr(m.subprocess, "run", gerar_falso(m, falhar))
    original = {p.name: p.read_bytes() for p in (copia / "situacoes").glob("*.json")}
    codigos = []
    for p in plano["partes"]:
        # cada parte começa das situações preparadas, como no job
        for nome, b in original.items():
            (copia / "situacoes" / nome).write_bytes(b)
        saida = partes / f"parte-{p['parte']}" / "saida"
        with pytest.raises(SystemExit) as e:
            m.main(["parte", "--parte", str(p["parte"]), "--gerar", "bin/gerar", "--saida", str(saida)])
        codigos.append(e.value.code)
        shutil.copytree(copia / "situacoes", partes / f"parte-{p['parte']}" / "situacoes")
    for nome, b in original.items():
        (copia / "situacoes" / nome).write_bytes(b)
    return partes, codigos


def test_parte_passa_max_por_ponto_ao_gerar(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    preparar(m, tmp_path, monkeypatch, selecao="cbet-oop")
    m.main(["planejar", "--partes", "1", "--fator", "1", "--memoria", str(memoria(copia, 0.1))])
    falso = gerar_falso(m)
    chamadas = []

    def run(args, **kw):
        chamadas.append([str(x) for x in args])
        return falso(args, **kw)
    monkeypatch.setattr(m.subprocess, "run", run)
    for extra in ([], ["--max-por-ponto", "20"]):
        chamadas.clear()
        with pytest.raises(SystemExit) as e:
            m.main(["parte", "--parte", "1", "--gerar", "bin/gerar", "--saida", str(tmp_path / "saida"), *extra])
        assert e.value.code == 0
        do_gerar = [c for c in chamadas if c[0].endswith("gerar")]
        assert do_gerar
        for c in do_gerar:
            # sem a opção, o comando do gerar fica como antes (padrão de 3 por ponto)
            assert ("--max-por-ponto" in c) == bool(extra), c
            if extra:
                assert c[-2:] == extra, c
    for ruim in ("0", "100", "x"):
        with pytest.raises(SystemExit) as e:
            m.main(["parte", "--parte", "1", "--gerar", "bin/gerar", "--saida", str(tmp_path / "saida"), "--max-por-ponto", ruim])
        assert e.value.code == 2


def test_parte_e_juntar(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    preparar(m, tmp_path, monkeypatch, selecao="barrel-turn,river-blefe,cbet-oop")
    m.main(["planejar", "--partes", "3", "--fator", "1", "--memoria", str(memoria(copia, 0.1))])
    partes, codigos = rodar_partes(m, copia, monkeypatch, falhar={"barrel-turn-td8d5s2c"})
    assert sorted(codigos) == [0, 0, 1]
    destino = tmp_path / "posflop-6max"
    m.main(["juntar", "--partes", str(partes), "--destino", str(destino), "--commit", "c" * 40, "--preflop-run", "7"])
    man = json.loads((destino / "manifesto.json").read_text(encoding="utf-8"))
    por_id = {e["id"]: e for e in man["situacoes"]}
    # a cadeia do pote simples sai definitiva; a falha leva junto o river que depende dela
    for i in ("srp-flop-jh9h4c", "barrel-turn-jh9h4c3s", "river-jh9h4c3s4d", "barrel-turn-kh7d2c5s"):
        assert por_id[i]["ranges_provisorios"] is False and por_id[i]["candidatos"] == 1, i
    assert por_id["barrel-turn-td8d5s2c"]["status"] == "falhou" and por_id["barrel-turn-td8d5s2c"]["candidatos"] is None
    assert por_id["river-td8d5s2ckc"]["status"] == "pulada" and "river-td8d5s2ckc" not in str(list(destino.rglob("*.jsonl")))
    # o flop de pote 3-betado (3-bet de 10 bb, a linha do pré-flop) também sai definitivo
    assert por_id["3bet-flop-qs7h3d"]["ranges_provisorios"] is False and "motivo" not in por_id["3bet-flop-qs7h3d"]
    assert man["preflop"]["run_id"] == "7" and man["rake"] == {"taxa": 0.05, "teto_bb": 3.0}
    # SHA256SUMS cobre todos os arquivos, e os nomes são os que o conversor lê
    somas = dict(reversed(ln.split("  ")) for ln in (destino / "SHA256SUMS").read_text(encoding="utf-8").splitlines())
    arquivos = sorted(str(p.relative_to(destino)).replace("\\", "/") for p in destino.rglob("*") if p.is_file() and p.name != "SHA256SUMS")
    assert sorted(somas) == arquivos
    assert "saida/srp-flop-kh7d2c.jsonl" in somas and "situacoes/srp-flop-kh7d2c.json" in somas


def test_juntar_recusa_marca_trocada(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    # rodada do pré-flop que não fechou: tudo provisório
    preparar(m, tmp_path, monkeypatch, selecao="cbet-oop,cbet-ip-seco", criterio="continua")
    m.main(["planejar", "--partes", "2", "--fator", "1", "--memoria", str(memoria(copia, 0.1))])
    partes, _ = rodar_partes(m, copia, monkeypatch)
    # um flop provisório que alguém marcou como definitivo depois do solve
    for arq in partes.glob("parte-*/situacoes/3bet-flop-qs7h3d.json"):
        s = json.loads(arq.read_text(encoding="utf-8"))
        s["ranges_provisorios"] = False
        arq.write_text(json.dumps(s), encoding="utf-8")
    with pytest.raises(SystemExit):
        m.main(["juntar", "--partes", str(partes), "--destino", str(tmp_path / "d1")])


def test_juntar_recusa_definitiva_sem_cadeia(copia, tmp_path, monkeypatch):
    m = carregar(copia)
    preparar(m, tmp_path, monkeypatch, selecao="barrel-turn-kh7d2c5s")
    m.main(["planejar", "--partes", "1", "--fator", "1", "--memoria", str(memoria(copia, 0.1))])
    partes, _ = rodar_partes(m, copia, monkeypatch)
    # o turn diz vir de outro solve do flop: a cadeia não confere
    for arq in partes.glob("parte-*/situacoes/barrel-turn-kh7d2c5s.json"):
        s = json.loads(arq.read_text(encoding="utf-8"))
        s["origem"]["impressao"] = "0" * 16
        arq.write_text(json.dumps(s), encoding="utf-8")
    with pytest.raises(SystemExit):
        m.main(["juntar", "--partes", str(partes), "--destino", str(tmp_path / "d2")])
