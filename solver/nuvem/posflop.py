"""Rodada dos puzzles de pós-flop no GitHub Actions (`.github/workflows/posflop.yml`): prepara as
situações com os ranges de uma execução do pré-flop, divide em partes, resolve uma parte e junta as
partes no artifact `posflop-<formato>`.

Uso (em solver/; o preparar regrava e apaga situações: no workflow, ou numa cópia com --permitir-local):
    python -I -X utf8 nuvem/posflop.py preparar --folhas <formato>-folhas.json --final <formato>-final.json
        --formato 6max --selecao todas --linha <bin preflop-linha>
    bin/medir --estimar situacoes/*.json > memoria.txt
    python -I -X utf8 nuvem/posflop.py planejar --partes 20 --fator 2.5 --memoria memoria.txt
    python -I -X utf8 nuvem/posflop.py parte --parte 3 --gerar <bin gerar> --saida saida [--max-por-ponto 20]
    python -I -X utf8 nuvem/posflop.py juntar --partes <pasta com parte-*/> --destino <pasta nova>

A trava dos ranges provisórios (a mesma do conversor do app, que recusa publicar `ranges_provisorios`):
- um flop (situação sem `origem`) só sai com `ranges_provisorios: false` se a linha do pré-flop do
  histórico dele existe nas folhas, chega ao flop com os mesmos dois jogadores e a rodada do pré-flop
  fechou pelo critério de parada (convergiu, ou é a amortecida da rodada 3); senão fica provisório, com o
  motivo no manifesto. A linha que não existe deixa os ranges que a situação já tinha (os provisórios);
- turn e river saem provisórios da preparação e só herdam a marca do solve da origem, pelo
  `situacoes/ranges_da_origem.py`, que confere a impressão da saída da origem;
- o `juntar` confere de novo, linha a linha, a impressão e a marca de cada candidato contra a situação,
  e a cadeia de cada situação definitiva até um flop definitivo; qualquer diferença recusa o artifact.

Rake: toda situação tem de usar o padrão do `gerar` (5% com teto de 3 bb); a preparação recusa outra.

Mãos por ponto: sem `--max-por-ponto`, o padrão do `gerar` (3). Com ele, o `gerar` grava até n mãos por ponto,
cada uma com a `ordem` em que foi escolhida; o conversor do app corta as trilhas dos níveis nas de ordem até 3
(as mesmas do padrão) e deixa as do treino contínuo (`treino-*`) com todas.
"""

import argparse
import hashlib
import importlib.util
import json
import os
import re
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

SOLVER = Path(__file__).resolve().parent.parent
SITUACOES = SOLVER / "situacoes"
FAMILIAS = Path(__file__).resolve().parent / "familias.json"
# o plano e o preparo vão com as situações no artifact da preparação, numa pasta à parte
RODADA = SOLVER / "rodada"
PLANO = RODADA / "plano.json"
PREPARO = RODADA / "preparo.json"
ID = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*$")
RAKE = {"taxa": 0.05, "teto_bb": 3.0}
RUA = {3: "flop", 4: "turn", 5: "river"}

# Tempo de solve na máquina de referência, em segundos por GB da memória que o
# `medir --estimar` dá para a situação, mais um custo fixo por situação. Medido em 25/12/2026 com
# `medir --arvore=3` (árvore D, flop 33%, turn e river 75%, raise 3x, ranges provisórios, alvo de 0,3%
# do pote, sem compressão como as da biblioteca): flop seco de pote simples 5,26 GB em 308,6 s
# (58,7 s/GB), flop conectado 3,11 GB em 183,4 s (59,0 s/GB), flop de pote 3-betado 0,23 GB em 13,3 s
# (57,8 s/GB), turn 0,01 GB em 0,7 s. A conta usa 90 s/GB (uma folga de 1,5 vez: a árvore e os ranges da
# biblioteca não são os da medição). O runner tem 4 vCPUs: o `fator` (como no preflop.yml) multiplica.
SEG_POR_GB = {"flop": 90.0, "turn": 90.0, "river": 90.0}
SEG_FIXO = 10.0
# a parte estimada não passa disto: o job tem 6 h e o passo de solve, 340 min
LIMITE_PARTE_H = 5.0


def falha(msg):
    print(f"erro: {msg}", file=sys.stderr)
    sys.exit(1)


def ler(p):
    return json.loads(Path(p).read_text(encoding="utf-8"))


def gravar(p, dados):
    Path(p).write_text(json.dumps(dados, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")


def origem_mod():
    """O `situacoes/ranges_da_origem.py` (impressão e caminhos), importado pelo caminho."""
    spec = importlib.util.spec_from_file_location("ranges_da_origem", SITUACOES / "ranges_da_origem.py")
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def todas_situacoes():
    """{id: situação} de situacoes/*.json, sem os exemplos dos testes; o id tem de ser o nome do arquivo."""
    out = {}
    for arq in sorted(SITUACOES.glob("*.json")):
        if arq.name.startswith("exemplo-"):
            continue
        s = ler(arq)
        if s.get("id") != arq.stem or not ID.match(arq.stem):
            falha(f"{arq.name}: o id {s.get('id')!r} tem de ser o nome do arquivo (minúsculas, números e hífens)")
        out[s["id"]] = s
    return out


def rua(s):
    return RUA[len(s["board"]) // 2]


def selecionar(texto, formato, sits):
    """Ids da seleção (famílias de familias.json ou ids de situação, separados por vírgula, ou `todas`),
    mais as origens que cada uma pede, até o flop; só as do formato."""
    if not re.fullmatch(r"todas|[a-z0-9-]+(,[a-z0-9-]+)*", texto):
        falha(f"seleção inválida: {texto!r}")
    familias = ler(FAMILIAS)["familias"]
    if texto == "todas":
        pedidos = list(sits)
    else:
        pedidos = []
        for t in texto.split(","):
            if t in familias:
                pedidos += familias[t]
            elif t in sits:
                pedidos.append(t)
            else:
                falha(f"{t!r} não é família ({', '.join(sorted(familias))}) nem situação")
    escolhidos = set()
    for sid in pedidos:
        while sid:
            if sid not in sits:
                falha(f"a situação {sid} não existe em situacoes/")
            escolhidos.add(sid)
            sid = (sits[sid].get("origem") or {}).get("situacao")
    fora = sorted(i for i in escolhidos if sits[i]["formato"] != formato)
    escolhidos -= set(fora)
    if not escolhidos:
        falha(f"nenhuma situação do formato {formato} na seleção {texto!r}" + (f" (de outro formato: {', '.join(fora)})" if fora else ""))
    # uma situação cuja origem ficou de fora (outro formato) não teria de onde tirar os ranges
    for i in sorted(escolhidos):
        o = (sits[i].get("origem") or {}).get("situacao")
        if o and o not in escolhidos:
            falha(f"a situação {i} pede a origem {o}, de outro formato")
    return escolhidos


def linha_do_historico(s):
    """A linha do pré-flop na notação das folhas ("BTN raise 2.5, BB call") a partir do histórico."""
    h = s.get("historico") or []
    if not h or h[0].get("rua") != "preflop":
        raise ValueError("o histórico não começa no pré-flop")
    partes = []
    for a in h[0]["acoes"]:
        texto = a["texto"]
        if "bb" in a:
            texto += f" {float(a['bb']):g}"
        partes.append(texto)
    return ", ".join(partes)


def criterio(final, rodada):
    """'convergiu', 'amortecida' ou 'continua' (a mesma regra do publicar_release.py)."""
    if final.get("rodada") != rodada:
        falha(f"a solução final é da rodada {final.get('rodada')!r} e as folhas da rodada {rodada!r}")
    if final.get("amortecida") is True:
        return "amortecida"
    if final.get("convergiu") is True:
        return "convergiu"
    return "continua"


def ler_memoria(caminho):
    """{id: GB} da saída do `medir --estimar`."""
    out = {}
    for ln in Path(caminho).read_text(encoding="utf-8").splitlines():
        m = re.match(r"^([a-z0-9-]+): ([0-9.]+) GB", ln)
        if m:
            out[m.group(1)] = float(m.group(2))
    return out


def cadeias(ids, sits):
    """Cada flop com as situações que descendem dele, em ordem de rua (a origem antes)."""
    raiz = {}
    for i in ids:
        r = i
        while (sits[r].get("origem") or {}).get("situacao"):
            r = sits[r]["origem"]["situacao"]
        raiz.setdefault(r, []).append(i)
    return {r: sorted(v, key=lambda i: (len(sits[i]["board"]), i)) for r, v in sorted(raiz.items())}


def estimativa_s(sid, sits, memoria, fator):
    if sid not in memoria:
        falha(f"o medir --estimar não deu a memória de {sid}")
    return fator * (SEG_FIXO + SEG_POR_GB[rua(sits[sid])] * memoria[sid])


def dividir(grupos, n):
    """LPT: cada cadeia (a maior primeiro) vai para a parte menos carregada. Devolve [(segundos, [ids])]."""
    partes = [[0.0, []] for _ in range(n)]
    for seg, ids in sorted(grupos, key=lambda g: (-g[0], g[1])):
        alvo = min(partes, key=lambda p: p[0])
        alvo[0] += seg
        alvo[1] += ids
    return [p for p in partes if p[1]]


def plano(ids, sits, memoria, fator, n):
    grupos = [(sum(estimativa_s(i, sits, memoria, fator) for i in v), v) for v in cadeias(ids, sits).values()]
    partes = dividir(grupos, min(n, len(grupos)))
    maior = max(p[0] for p in partes)
    if maior > LIMITE_PARTE_H * 3600:
        bastam = next((k for k in range(1, 21) if max(p[0] for p in dividir(grupos, min(k, len(grupos)))) <= LIMITE_PARTE_H * 3600), None)
        falha(f"com {n} partes a maior fica com {maior / 3600:.2f} h estimadas (limite {LIMITE_PARTE_H} h); "
              + (f"bastam {bastam} partes" if bastam else "nem 20 partes bastam: divida a seleção"))
    return [{"parte": k + 1, "horas_estimadas": round(seg / 3600, 2), "situacoes": v} for k, (seg, v) in enumerate(partes)]


def cmd_planejar(a):
    """Divide as situações preparadas (as que estão em situacoes/) em partes, pela memória do medir."""
    if not 1 <= a.partes <= 20:
        falha("partes: de 1 a 20")
    if not 0.5 <= a.fator <= 100:
        falha("fator: de 0.5 a 100")
    preparo = ler(PREPARO)
    sits = todas_situacoes()
    ids = set(preparo["situacoes"])
    if ids != set(sits):
        falha("as situações da pasta não são as do preparo")
    partes = plano(ids, sits, ler_memoria(a.memoria), a.fator, a.partes)
    gravar(PLANO, {"formato": preparo["formato"], "fator": a.fator, "partes": partes})
    for p in partes:
        print(f"parte {p['parte']}: {len(p['situacoes'])} situações, {p['horas_estimadas']} h estimadas "
              f"({', '.join(p['situacoes'])})")
    if a.github_output:
        with open(a.github_output, "a", encoding="utf-8") as f:
            f.write(f"partes={json.dumps([p['parte'] for p in partes])}\n")


def cmd_preparar(a):
    if not re.fullmatch(r"6max|9max", a.formato):
        falha("formato: 6max ou 9max")
    if os.environ.get("GITHUB_ACTIONS") != "true" and not a.permitir_local:
        falha("preparar regrava e apaga arquivos de situacoes/: rode no workflow ou numa cópia da pasta solver/ com --permitir-local")
    sits = todas_situacoes()
    ids = selecionar(a.selecao, a.formato, sits)
    folhas = ler(a.folhas)
    if folhas.get("formato") != a.formato:
        falha(f"as folhas são do formato {folhas.get('formato')!r}, não {a.formato}")
    rodada = folhas.get("rodada")
    estado = criterio(ler(a.final), rodada)
    fechou = estado in ("convergiu", "amortecida")
    for i in sorted(ids):
        rk = sits[i].get("rake")
        if rk is not None and (float(rk.get("taxa", -1)), float(rk.get("teto_bb", -1))) != (RAKE["taxa"], RAKE["teto_bb"]):
            falha(f"a situação {i} declara rake {rk}; a rodada usa só 5% com teto de 3 bb (o padrão)")
    raizes = sorted(i for i in ids if not sits[i].get("origem"))
    linhas = {}
    for i in raizes:
        try:
            linhas[i] = linha_do_historico(sits[i])
        except (KeyError, ValueError) as e:
            falha(f"situação {i}: {e}")
    distintas = sorted(set(linhas.values()))
    r = subprocess.run([a.linha, "--folhas", a.folhas, *distintas], capture_output=True, text=True, encoding="utf-8")
    if r.returncode:
        falha(f"preflop-linha: {r.stderr.strip()}")
    por_linha = {x["linha"]: x for x in json.loads(r.stdout)["linhas"]}
    preparo = {
        "formato": a.formato,
        "preflop": {"rodada": rodada, "hash_config": folhas.get("hash_config"), "criterio": estado},
        "selecao": a.selecao,
        "situacoes": {},
    }
    for i in sorted(ids):
        s = sits[i]
        info = {"rua": rua(s)}
        if i in linhas:
            x = por_linha[linhas[i]]
            info["linha_preflop"] = linhas[i]
            if "erro" in x:
                s["ranges_provisorios"] = True
                info["motivo"] = f"a linha do pré-flop não serve: {x['erro']} (ficam os ranges provisórios da situação)"
            elif x["jogadores"] != [s["oop"], s["ip"]]:
                s["ranges_provisorios"] = True
                info["motivo"] = f"a linha chega ao flop com {x['jogadores']}, a situação diz oop {s['oop']} e ip {s['ip']}"
            else:
                s["ranges"] = {"oop": x["oop"], "ip": x["ip"]}
                s["ranges_provisorios"] = not fechou
                if not fechou:
                    info["motivo"] = f"a rodada {rodada} do pré-flop não fechou pelo critério de parada (continua)"
        else:
            # turn e river: a marca vem só do solve da origem (ranges_da_origem.py)
            s["ranges_provisorios"] = True
            info["origem"] = s["origem"]["situacao"]
        preparo["situacoes"][i] = info
        gravar(SITUACOES / f"{i}.json", s)
    # só as da seleção ficam na pasta: o ranges_da_origem.py --caminhos-de olha todas as que estão lá
    for arq in SITUACOES.glob("*.json"):
        if arq.stem not in ids:
            arq.unlink()
    RODADA.mkdir(exist_ok=True)
    gravar(PREPARO, preparo)
    definitivos = [i for i in raizes if sits[i]["ranges_provisorios"] is False]
    print(f"{len(ids)} situações ({len(raizes)} flops, {len(definitivos)} com os ranges do pré-flop e a rodada fechada); "
          f"pré-flop rodada {rodada}, {estado}")
    for i, info in preparo["situacoes"].items():
        if "motivo" in info:
            print(f"  provisória: {i}: {info['motivo']}")


def cmd_parte(a):
    plano_ = ler(PLANO)
    parte = next((p for p in plano_["partes"] if p["parte"] == a.parte), None)
    if parte is None:
        falha(f"a parte {a.parte} não está no plano")
    mod = origem_mod()
    saida = Path(a.saida)
    saida.mkdir(parents=True, exist_ok=True)
    resultado = {"parte": a.parte, "situacoes": {}}
    arq_res = saida / f"parte-{a.parte}.json"
    ok = set()
    for sid in parte["situacoes"]:
        if not ID.match(sid):
            falha(f"id inválido no plano: {sid!r}")
        s = ler(SITUACOES / f"{sid}.json")
        r = {"status": "ok"}
        o = (s.get("origem") or {}).get("situacao")
        t0 = time.monotonic()
        if o and o not in ok:
            r = {"status": "pulada", "motivo": f"a origem {o} não foi resolvida"}
        else:
            if o:
                p = subprocess.run([sys.executable, "-I", "-X", "utf8", str(SITUACOES / "ranges_da_origem.py"),
                                    str(SITUACOES / f"{sid}.json"), "--de-saida", str(saida)],
                                   capture_output=True, text=True, encoding="utf-8")
                print(p.stdout, end="", flush=True)
                if p.returncode:
                    r = {"status": "falhou", "motivo": f"ranges da origem: {p.stderr.strip()[-2000:]}"}
            if r["status"] == "ok":
                extra = mod.caminhos_de(sid)
                if a.max_por_ponto is not None:
                    extra += ["--max-por-ponto", str(a.max_por_ponto)]
                p = subprocess.run([a.gerar, str(SITUACOES / f"{sid}.json"), "--saida", str(saida), *extra],
                                   capture_output=True, text=True, encoding="utf-8")
                print(p.stdout, end="", flush=True)
                r["gerar"] = p.stdout.strip()[-1000:]
                if p.returncode:
                    r = {"status": "falhou", "motivo": f"gerar: {p.stderr.strip()[-2000:]}", "gerar": r["gerar"]}
        r["tempo_s"] = round(time.monotonic() - t0, 1)
        if r["status"] == "ok":
            ok.add(sid)
        else:
            print(f"{sid}: {r['status']}: {r['motivo']}", file=sys.stderr, flush=True)
        resultado["situacoes"][sid] = r
        # gravado a cada situação: se o passo estourar o tempo, o que terminou sobe com o resultado
        gravar(arq_res, resultado)
    falhas = [k for k, v in resultado["situacoes"].items() if v["status"] != "ok"]
    print(f"parte {a.parte}: {len(ok)} de {len(parte['situacoes'])} situações resolvidas"
          + (f"; faltaram {', '.join(falhas)}" if falhas else ""))
    sys.exit(1 if falhas else 0)


def sha256(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def cmd_juntar(a):
    entrada = Path(a.partes)
    destino = Path(a.destino)
    if destino.exists() and any(destino.iterdir()):
        falha("o destino já tem arquivos")
    plano_ = ler(PLANO)
    preparo = ler(PREPARO)
    mod = origem_mod()
    (destino / "saida").mkdir(parents=True, exist_ok=True)
    (destino / "situacoes").mkdir(exist_ok=True)
    resultados, onde = {}, {}
    for p in plano_["partes"]:
        pasta = entrada / f"parte-{p['parte']}"
        res = pasta / "saida" / f"parte-{p['parte']}.json"
        r = ler(res)["situacoes"] if res.is_file() else {}
        for sid in p["situacoes"]:
            resultados[sid] = r.get(sid, {"status": "sem resultado", "motivo": f"a parte {p['parte']} não gravou o resultado"})
            onde[sid] = pasta
    finais = {}
    for sid in resultados:
        arq = onde[sid] / "situacoes" / f"{sid}.json"
        if arq.is_file():
            finais[sid] = ler(arq)
    erros, linhas_sit = [], {}
    for sid, r in sorted(resultados.items()):
        jl = onde[sid] / "saida" / f"{sid}.jsonl"
        if not jl.is_file() or sid not in finais:
            continue
        s = finais[sid]
        imp = mod.impressao(s)
        n = 0
        for k, ln in enumerate(jl.read_text(encoding="utf-8").splitlines(), 1):
            if not ln.strip():
                continue
            c = json.loads(ln)
            n += 1
            if c.get("situacao") != sid or c.get("impressao") != imp or c.get("ranges_provisorios") is not s.get("ranges_provisorios"):
                erros.append(f"{sid}.jsonl:{k}: situação, impressão ou marca diferentes da situação gravada")
        linhas_sit[sid] = n
    # cadeia: situação definitiva só de flop definitivo (preparo) ou de origem definitiva com a mesma impressão
    def definitiva_ok(sid, visto=()):
        s = finais.get(sid)
        if s is None or s.get("ranges_provisorios") is not False:
            return False
        o = s.get("origem")
        if not o:
            info = preparo["situacoes"].get(sid, {})
            return "linha_preflop" in info and "motivo" not in info and preparo["preflop"]["criterio"] in ("convergiu", "amortecida")
        orig = finais.get(o["situacao"])
        return orig is not None and o.get("impressao") == mod.impressao(orig) and sid not in visto and definitiva_ok(o["situacao"], visto + (sid,))
    for sid, s in finais.items():
        if s.get("ranges_provisorios") is False and not definitiva_ok(sid):
            erros.append(f"{sid}: marcada sem ranges provisórios, mas a cadeia até o pré-flop não confere")
    if erros:
        falha("trava dos ranges provisórios:\n  " + "\n  ".join(erros[:50]))
    copiados = []
    for sid in sorted(linhas_sit):
        for nome, pasta in ((f"{sid}.jsonl", "saida"), (f"{sid}.ranges.json", "saida"), (f"{sid}.json", "situacoes")):
            o = onde[sid] / pasta / nome
            if o.is_file():
                (destino / pasta / nome).write_bytes(o.read_bytes())
                copiados.append(f"{pasta}/{nome}")
    situacoes = []
    for sid in sorted(resultados):
        r = resultados[sid]
        s = finais.get(sid, {})
        info = preparo["situacoes"].get(sid, {})
        e = {
            "id": sid,
            "rua": info.get("rua"),
            "status": r["status"] if sid in linhas_sit or r["status"] != "ok" else "sem candidatos gravados",
            "ranges_provisorios": s.get("ranges_provisorios", True) if sid in linhas_sit else None,
            "candidatos": linhas_sit.get(sid),
            "tempo_s": r.get("tempo_s"),
        }
        for k in ("linha_preflop", "origem", "motivo"):
            if k in info:
                e[k] = info[k]
        if r["status"] != "ok":
            e["motivo_falha"] = r.get("motivo")
        situacoes.append(e)
    manifesto = {
        "versao": 1,
        "formato": plano_["formato"],
        "gerado_em": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "commit": a.commit,
        "run_id": a.run_id,
        "preflop": {**preparo["preflop"], "run_id": a.preflop_run, "commit": a.preflop_sha},
        "selecao": preparo["selecao"],
        "rake": RAKE,
        "versao_solver": "postflop-solver 9d1509f",
        "situacoes": situacoes,
        "arquivos": {f: sha256(destino / f) for f in sorted(copiados)},
    }
    gravar(destino / "manifesto.json", manifesto)
    todos = sorted(copiados + ["manifesto.json"])
    (destino / "SHA256SUMS").write_text("".join(f"{sha256(destino / f)}  {f}\n" for f in todos), encoding="utf-8", newline="\n")
    defin = sum(1 for e in situacoes if e["ranges_provisorios"] is False)
    prov = sum(1 for e in situacoes if e["ranges_provisorios"] is True)
    faltaram = [e["id"] for e in situacoes if e["candidatos"] is None]
    print(f"{len(linhas_sit)} situações com candidatos ({sum(linhas_sit.values())} candidatos): {defin} definitivas, {prov} provisórias"
          + (f"; faltaram {', '.join(faltaram)}" if faltaram else ""))


def main(argv=None):
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("preparar")
    p.add_argument("--folhas", required=True)
    p.add_argument("--final", required=True)
    p.add_argument("--formato", required=True)
    p.add_argument("--selecao", required=True)
    p.add_argument("--linha", required=True)
    p.add_argument("--permitir-local", action="store_true")
    p = sub.add_parser("planejar")
    p.add_argument("--partes", type=int, required=True)
    p.add_argument("--fator", type=float, required=True)
    p.add_argument("--memoria", required=True)
    p.add_argument("--github-output")
    p = sub.add_parser("parte")
    p.add_argument("--parte", type=int, required=True)
    p.add_argument("--gerar", required=True)
    p.add_argument("--saida", required=True)
    p.add_argument("--max-por-ponto", type=int, choices=range(1, 100), metavar="1..99")
    p = sub.add_parser("juntar")
    p.add_argument("--partes", required=True)
    p.add_argument("--destino", required=True)
    p.add_argument("--commit", default="")
    p.add_argument("--run-id", default="")
    p.add_argument("--preflop-run", default="")
    p.add_argument("--preflop-sha", default="")
    a = ap.parse_args(argv)
    {"preparar": cmd_preparar, "planejar": cmd_planejar, "parte": cmd_parte, "juntar": cmd_juntar}[a.cmd](a)


if __name__ == "__main__":
    main()
