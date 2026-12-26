"""Monta os ranges de uma situação de turn ou river a partir do solve da rua anterior.

Uso (em solver/): python situacoes/ranges_da_origem.py situacoes/<id>.json... [--max-iteracoes N]
                  [--conferir] [--de-saida <pasta>]
       python situacoes/ranges_da_origem.py --caminhos-de <id da origem>

--conferir só faz as conferências que não pedem solve (board, histórico, rótulos do caminho contra a
árvore da origem, pote e stack) e não grava nada. --de-saida lê os ranges de <pasta>/<origem>.ranges.json,
gravado por `gerar <origem> --ranges-em <caminho>` (a rodada na nuvem resolve cada situação uma vez só),
em vez de resolver a origem de novo. --caminhos-de imprime os argumentos `--ranges-em` que o gerar da
origem precisa para servir a todas as situações que apontam para ela.

A situação precisa de `origem: {"situacao": <id da situação da rua anterior>, "caminho": [...]}`, com o
caminho da raiz da origem até a carta que abre a rua da situação (ex.: ["check", "bet 1.8", "call", "5s"]).
Para cada uma, o script:
1. confere que o board da situação é o da origem mais as cartas do caminho, e que o histórico da situação
   é o da origem mais as ações do caminho (verbo e valor de cada uma, o OOP abrindo cada rua);
2. roda `gerar --ranges-no-ponto` na origem (um solve de cada vez; o gerar recusa o solve acima de 0,3% do
   pote) e confere que o pote e o stack no ponto são os da situação e que a rua começa sem aposta;
3. recusa a linha que o equilíbrio quase não faz (menos de 5% do range de um dos dois chega ao ponto);
4. confere que a saída (do --de-saida ou do gerar) é do solve desta versão da origem: a `impressao` gravada
   pelo gerar (entradas do solve, inclusive `ranges_provisorios`) tem de ser a do arquivo atual da origem,
   e a marca `ranges_provisorios` gravada é a que passa adiante. Assim um `.ranges.json` antigo de um solve
   provisório nunca vira range "real" só porque a origem passou a dizer `ranges_provisorios: false`;
5. grava na situação os ranges que chegam ao ponto, a exploitability, o alcance, a versão do solver e a
   impressão da origem em `origem`, e `ranges_provisorios` igual ao do solve da origem (ranges de pré-flop
   provisórios continuam provisórios).
Nada é gravado se alguma conferência falha.
"""

import hashlib
import json
import math
import os
import subprocess
import sys
from pathlib import Path

SOLVER = Path(__file__).resolve().parent.parent
GERAR = Path(os.environ.get("GERAR", SOLVER / "target" / "release" / ("gerar.exe" if os.name == "nt" else "gerar")))
CARTA = set("23456789TJQKA")
RUAS = {3: "flop", 4: "turn", 5: "river"}
# o mesmo FREQ_MIN_LINHA do filtro (src/filtro.rs): numa linha que o equilíbrio quase não faz, o range
# de quem chega e os EVs são ruído
ALCANCE_MIN = 0.05


# a mesma regra de solver/src/impressao.rs e do conversor do app
CAMPOS_DO_SOLVE = ["id", "formato", "oop", "ip", "historico", "pote_bb", "stack_bb", "board", "ranges",
                   "ranges_provisorios", "arvore", "rake", "precisao", "pontos"]


def _canonico(v):
    if v is None:
        return "null"
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, (int, float)):
        return str(int(math.floor(v * 1e6 + 0.5)))
    if isinstance(v, str):
        return json.dumps(v, ensure_ascii=False)
    if isinstance(v, list):
        return "[" + ",".join(_canonico(x) for x in v) + "]"
    if isinstance(v, dict):
        return "{" + ",".join(f"{json.dumps(k, ensure_ascii=False)}:{_canonico(v[k])}" for k in sorted(v)) + "}"
    raise TypeError(f"valor sem forma canônica: {v!r}")


def impressao(situacao):
    """Impressão digital das entradas do solve de uma situação (os 16 primeiros hexadecimais do SHA-256)."""
    sub = {k: situacao[k] for k in CAMPOS_DO_SOLVE if k in situacao}
    return hashlib.sha256(_canonico(sub).encode("utf-8")).hexdigest()[:16]


def ler(caminho):
    return json.loads(Path(caminho).read_text(encoding="utf-8"))


def e_carta(token):
    return len(token) == 2 and token[0] in CARTA and token[1] in "cdhs"


def acoes_do_caminho(origem, caminho):
    """As ruas que o caminho joga, no formato do histórico: [{"rua", "acoes"}] desde a rua da origem."""
    board = origem["board"]
    ruas = [{"rua": RUAS[len(board) // 2], "acoes": []}]
    for token in caminho:
        if e_carta(token):
            board += token
            ruas.append({"rua": RUAS[len(board) // 2], "acoes": []})
            continue
        atual = ruas[-1]["acoes"]
        quem = origem["oop"] if len(atual) % 2 == 0 else origem["ip"]
        verbo, _, valor = token.partition(" ")
        if verbo == "allin":
            raise SystemExit(f"caminho com all-in ({token}): a rua seguinte não tem decisão")
        acao = {"texto": f"{quem} {verbo}"}
        if valor:
            acao["bb"] = float(valor)
        atual.append(acao)
    # a última rua é a da situação: começa vazia (o caminho termina na carta)
    if ruas[-1]["acoes"]:
        raise SystemExit("o caminho tem de terminar na carta que abre a rua da situação")
    return board, ruas[:-1]


def arred(x):
    return int(math.floor(x + 0.5))


def tamanhos(texto, pote, aposta_atual):
    """Valores (em fichas) que a árvore permite: "33%, 75%" do pote, "3x" da aposta anterior."""
    valores = set()
    for t in [x.strip() for x in texto.split(",") if x.strip()]:
        if t.endswith("%"):
            valores.add(aposta_atual + arred(pote * float(t[:-1]) / 100) if aposta_atual else arred(pote * float(t[:-1]) / 100))
        elif t.endswith("x"):
            valores.add(arred(aposta_atual * float(t[:-1])))
    return valores


def conferir_caminho(origem, caminho):
    """Cada aposta do caminho é um tamanho da árvore da origem; devolve pote e stack no fim, em bb."""
    pote = arred(origem["pote_bb"] * 10)
    stack = arred(origem["stack_bb"] * 10)
    board = origem["board"]
    arvore = origem.get("arvore", {})
    apostas, vez = [0, 0], 0
    for token in caminho:
        if e_carta(token):
            if apostas[0] != apostas[1]:
                raise SystemExit(f"caminho {caminho}: carta {token} com aposta aberta")
            pote += 2 * apostas[0]
            stack -= apostas[0]
            board += token
            apostas, vez = [0, 0], 0
            continue
        verbo, _, valor = token.partition(" ")
        if verbo in ("bet", "raise"):
            rua = RUAS[len(board) // 2]
            lado = "oop" if vez == 0 else "ip"
            if rua not in arvore:
                raise SystemExit(f"caminho {caminho}: a origem não declara a árvore (padrão do gerador); confira à mão")
            chave = "apostas" if verbo == "bet" else "aumentos"
            pote_rua = pote + apostas[0] + apostas[1]
            # raise "3x": sobre a aposta enfrentada; % no raise: o pote depois do call, mais o call
            enfrentada = apostas[1 - vez]
            base = pote_rua + enfrentada - apostas[vez] if verbo == "raise" else pote
            permitidos = tamanhos(arvore[rua][lado][chave], base, enfrentada if verbo == "raise" else 0)
            if arred(float(valor) * 10) not in permitidos:
                raise SystemExit(f"caminho {caminho}: \"{token}\" não é um tamanho da árvore da origem no {rua} "
                                 f"({arvore[rua][lado][chave] or 'sem apostas'})")
            apostas[vez] = arred(float(valor) * 10)
        elif verbo == "call":
            apostas[vez] = apostas[1 - vez]
        vez ^= 1
    return pote / 10, stack / 10


def mesmo_historico(a, b):
    def norma(h):
        return [(r["rua"], [(x["texto"], float(x["bb"]) if "bb" in x else None) for x in r["acoes"]]) for r in h]
    return norma(a) == norma(b)


def converter(arquivo, max_iteracoes, so_conferir=False, de_saida=None):
    alvo = ler(arquivo)
    origem_ref = alvo.get("origem")
    if not origem_ref:
        raise SystemExit(f"{arquivo}: sem o campo origem")
    arq_origem = SOLVER / "situacoes" / f"{origem_ref['situacao']}.json"
    origem = ler(arq_origem)
    caminho = origem_ref["caminho"]
    erro = lambda msg: SystemExit(f"situação {alvo['id']}: {msg}")  # noqa: E731

    if (alvo["oop"], alvo["ip"], alvo["formato"]) != (origem["oop"], origem["ip"], origem["formato"]):
        raise erro("posições ou formato diferentes dos da origem")
    board, ruas = acoes_do_caminho(origem, caminho)
    if board != alvo["board"]:
        raise erro(f"o board da origem mais o caminho dá {board}, não {alvo['board']}")
    if not mesmo_historico(origem["historico"] + ruas, alvo["historico"]):
        raise erro("o histórico não é o da origem mais as ações do caminho")
    pote, stack = conferir_caminho(origem, caminho)
    if (pote, stack) != (alvo["pote_bb"], alvo["stack_bb"]):
        raise erro(f"o caminho dá pote {pote} e stack {stack}, a situação diz {alvo['pote_bb']} e {alvo['stack_bb']}")
    o_da_origem = origem.get("origem")
    pronta = not o_da_origem or "exploitability_pct_pote" in o_da_origem
    if so_conferir:
        aviso = "" if pronta else f" (a origem {origem['id']} ainda não tem os ranges da origem dela)"
        print(f"{alvo['id']}: conferida{aviso}")
        return
    if not pronta:
        raise erro(f"a origem {origem['id']} ainda usa a regra de dedo: monte antes os ranges dela")

    if de_saida:
        arq = Path(de_saida) / f"{origem['id']}.ranges.json"
        if not arq.exists():
            raise erro(f"{arq} não existe (rode o gerar da origem com --ranges-em)")
        r = next((x for x in ler(arq) if x["caminho"] == caminho), None)
        if r is None:
            raise erro(f"{arq} não tem o caminho {caminho}")
    else:
        cmd = [str(GERAR), "--ranges-no-ponto", str(arq_origem), json.dumps(caminho)]
        if max_iteracoes:
            cmd += ["--max-iteracoes", str(max_iteracoes)]
        print(f"{alvo['id']}: resolvendo {origem['id']} até {caminho}...", flush=True)
        feito = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8")
        if feito.returncode:
            raise erro(feito.stderr.strip())
        r = json.loads(feito.stdout)
    esperada = impressao(origem)
    if r.get("impressao") != esperada:
        de_onde = arq if de_saida else "o gerar"
        raise erro(f"{de_onde} é de outro solve de {origem['id']} (impressão {r.get('impressao') or 'ausente'}, "
                   f"a da origem atual é {esperada}): resolva a origem de novo; nada gravado")
    if not isinstance(r.get("ranges_provisorios"), bool):
        raise erro("a saída do gerar não traz a marca ranges_provisorios: resolva a origem de novo")
    alcance = r.get("alcance")
    if alcance is None:
        raise erro("a saída do gerar não traz o alcance (gerada antes de 25/12/2026): resolva a origem de novo")
    baixos = [f"{lado} {a:.1%}" for lado, a in zip(("OOP", "IP"), alcance) if not a >= ALCANCE_MIN]
    if baixos:
        raise erro(f"a linha {caminho} chega com pouco do range ({', '.join(baixos)}; mínimo {ALCANCE_MIN:.0%}): "
                   "troque o caminho ou tire a situação da biblioteca; nada gravado")
    if r["apostas_bb"] != [0.0, 0.0]:
        raise erro(f"no ponto ainda há aposta na rua ({r['apostas_bb']})")
    if (r["pote_bb"], r["stack_bb"]) != (alvo["pote_bb"], [alvo["stack_bb"]] * 2):
        raise erro(f"pote {r['pote_bb']} e stacks {r['stack_bb']} no ponto, a situação diz {alvo['pote_bb']} e {alvo['stack_bb']}")

    alvo["ranges"] = {"oop": r["ranges"]["oop"], "ip": r["ranges"]["ip"]}
    # a marca do solve, não a do arquivo: são iguais (a impressão cobre a marca), e é a do solve que vale
    alvo["ranges_provisorios"] = r["ranges_provisorios"]
    alvo["origem"] = {
        "situacao": origem["id"],
        "caminho": caminho,
        "exploitability_pct_pote": r["exploitability_pct_pote"],
        "alcance": alcance,
        "versao_solver": r["versao_solver"],
        "impressao": r["impressao"],
    }
    Path(arquivo).write_text(json.dumps(alvo, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"{alvo['id']}: ranges gravados (origem a {r['exploitability_pct_pote']}% do pote)")


def opcao(args, nome):
    if nome not in args:
        return None, args
    i = args.index(nome)
    return args[i + 1], args[:i] + args[i + 2:]


def caminhos_de(origem_id):
    """Os argumentos --ranges-em do gerar da origem, um por situação que aponta para ela."""
    caminhos = []
    for arq in sorted((SOLVER / "situacoes").glob("*.json")):
        o = ler(arq).get("origem")
        if o and o["situacao"] == origem_id and o["caminho"] not in caminhos:
            caminhos.append(o["caminho"])
    return [x for c in caminhos for x in ("--ranges-em", json.dumps(c))]


def main(args):
    origem_id, args = opcao(args, "--caminhos-de")
    if origem_id:
        print(" ".join(f"'{a}'" if a.startswith("[") else a for a in caminhos_de(origem_id)))
        return
    max_iteracoes, args = opcao(args, "--max-iteracoes")
    de_saida, args = opcao(args, "--de-saida")
    so_conferir = "--conferir" in args
    args = [a for a in args if a != "--conferir"]
    if not args:
        raise SystemExit(__doc__)
    for arquivo in args:
        converter(arquivo, int(max_iteracoes) if max_iteracoes else None, so_conferir, de_saida)


if __name__ == "__main__":
    main(sys.argv[1:])
