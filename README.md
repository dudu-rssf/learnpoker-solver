# Solver do LearnPoker (pré-flop e pós-flop)

Código que calcula os ranges de pré-flop de cash game (6-max e 9-max, 100 bb, com rake) usados num app de treino de poker e, com esses ranges, as respostas dos exercícios de pós-flop (puzzles). Os números que ele gera (frequência de cada ação por mão, EV por ação e por posição) alimentam as lições e os exercícios do app; o app em si não está neste repositório.

## O que tem aqui

- `solver/src/preflop/`: árvore de ações, CFR do pré-flop, valor das folhas com rake e realização de equity, laço de ponto fixo entre o pré-flop e a realização medida no pós-flop, divisão da rodada em partes e exportação das tabelas.
- `solver/src/bin/`: os comandos do pré-flop (`preflop-equity`, `preflop-arvore`, `preflop-resolver`, `preflop-realizacao`, `preflop-exportar`, `preflop-linha`, `medir-realizacao`) e os do pós-flop dos exercícios (`gerar`, `medir`, `conferir`); o resto de `solver/src/` é a parte do pós-flop.
- `solver/preflop/config/`: as configs dos formatos, dos cenários contra perfil declarado (isolamento de limper e squeeze contra cold caller) e de teste.
- `solver/tests/`: os testes do `cargo test`, entre eles o push/fold heads-up contra um equilíbrio resolvido à parte em numpy (`preflop/validacao/pushfold.py`) e contra os agregados do Nash publicado pelo HoldemResources.net.
- `solver/situacoes/`: as situações de pós-flop dos puzzles (um spot por arquivo: histórico desde o pré-flop, board, árvore de apostas, ranges e pontos de decisão) e `ranges_da_origem.py`, que dá a um turn ou river os ranges com que os jogadores chegam lá no solve da rua anterior.
- `solver/preflop/validacao/`: conferências em Python das tabelas exportadas (sanidade, comparação com números agregados publicados, sensibilidade).
- `.github/workflows/preflop.yml` e `solver/nuvem/estado.sh`: a rodada de produção no GitHub Actions e o empacotamento do estado entre rodadas; `solver/nuvem/publicar_release.py` (e os testes dele em `solver/nuvem/testes/`): a publicação das tabelas como release, rodada pelo dono.
- `.github/workflows/posflop.yml` e `solver/nuvem/posflop.py` (testes em `solver/nuvem/testes/`): os puzzles de pós-flop no GitHub Actions, com os ranges de uma execução do pré-flop; `solver/nuvem/familias.json` agrupa as situações por família de puzzle.

O pós-flop usa o [postflop-solver](https://github.com/b-inary/postflop-solver) (AGPL-3.0-or-later), fixado num commit no `Cargo.toml`.

## Como rodar

Localmente (Rust na versão fixada em `solver/rust-toolchain.toml`, que o rustup instala sozinho):

```
cd solver
cargo build --release --locked
cargo run --release --bin preflop-equity            # tabela de equity heads-up (uns 20 min)
cargo run --release --bin preflop-equity -- --tres  # tabela de equity a 3
cargo test --release --locked
```

No GitHub Actions (Actions → preflop → Run workflow), nesta ordem:

1. `amostra` marcado (uma vez, ou quando o código do pós-flop mudar): compila, testa e roda 3 solves de referência para medir o tempo do runner contra a máquina de referência.
2. 6-max, `rodada` 1, com `fator` = a razão medida na amostra (o padrão, 1,3, vem das rodadas de dezembro de 2026, em que as partes levaram perto do tempo da máquina de referência).
3. 6-max, `rodada` 2, só se a rodada 1 não convergiu (o resumo do job `final` diz), com `run_anterior` = o run-id da execução da rodada 1 (o número no fim da URL `.../actions/runs/<run-id>`); a rodada 3 do mesmo jeito, só se a 2 não convergiu.
4. 9-max, `rodada` 1, com `run_base` = o run-id da última rodada do 6-max.
5. 9-max, rodadas 2 e 3 pela mesma regra, com `run_anterior` = o run-id da rodada anterior do 9-max.
6. Publicar a última rodada de cada formato como release (abaixo, "Tabelas publicadas").

Cada rodada se divide em até 20 partes paralelas de no máximo 5 h estimadas; o job final junta as partes (o resultado é o mesmo, byte a byte, da rodada feita de uma vez), resolve o pré-flop e sobe o estado e a solução logo depois; cada cenário contra perfil declarado roda no seu próprio job, e o último job junta as tabelas num artifact.

O estado que passa de uma rodada para a outra (`estado.tgz`) leva um manifesto com o formato, a rodada, o commit e um hash do código do crate. Ao abrir, `solver/nuvem/estado.sh` só aceita arquivos de `saida/` e `realizacao/` (sem link, sem caminho absoluto, sem `..`) e recusa estado gerado por outro código, a não ser com a opção `aceitar_outro_codigo`. Antes de baixar, o workflow confere pela API que a execução de origem é deste workflow, disparada à mão no branch padrão e concluída com sucesso.

Permissões: nos dois workflows, o token tem `contents: read` em todos os jobs e, só no job que baixa artifacts de outra execução (o estado da rodada anterior no pré-flop, as folhas e a solução do pré-flop no pós-flop), também `actions: read`; não há segredo e as actions são fixadas pelo SHA do commit. Os workflows não publicam nada. Os artifacts ficam públicos, como os logs, e o GitHub apaga os do resultado (estado, soluções, tabelas) depois de 90 dias e os intermediários (binários, partes) depois de 7; a versão publicada das tabelas é a release.

## Puzzles de pós-flop

Depois de uma execução do pré-flop: Actions → posflop → Run workflow, com `run_preflop` = o run-id dela (o número no fim da URL `.../actions/runs/<run-id>`), o formato, a seleção (`todas`, ou famílias de `solver/nuvem/familias.json` e ids de situação separados por vírgula; as situações de origem entram sozinhas) o número de partes (até 20) e `max_por_ponto`, quantas mãos por ponto de decisão o `gerar` grava (3 por padrão; até 99).

O workflow confere pela API que a execução do pré-flop é do `preflop.yml`, disparada à mão no branch padrão, concluída com sucesso e de um commit do branch padrão; baixa dela as folhas (os ranges de cada linha do pré-flop que chega ao flop) e a solução final; dá a cada flop os ranges da linha do pré-flop do histórico dele; e divide as situações em partes de cadeias inteiras (um flop e os turns e rivers que saem dele, cada turn e river com os ranges do solve da rua anterior). Todas usam rake de 5% com teto de 3 bb. O último job junta tudo no artifact `posflop-<formato>`: `saida/<id>.jsonl` (os candidatos), `saida/<id>.ranges.json`, `situacoes/<id>.json` (a situação como foi resolvida), `manifesto.json` e `SHA256SUMS`.

Ranges provisórios: uma situação só sai sem a marca `ranges_provisorios` se a linha do pré-flop existe, chega ao flop com os mesmos dois jogadores e a rodada do pré-flop fechou pelo critério de parada (abaixo); turn e river herdam a marca do solve de origem, e o último job confere de novo cada candidato e recusa o artifact se algo não bater. O app não publica o que sai com a marca.

## Quantas rodadas (critério de parada)

Cada rodada mede a realização de equity no pós-flop com os ranges da rodada anterior e resolve o pré-flop de novo. É a parte cara: o conjunto de 26 flops (`solver/src/preflop/flops-26.json`) dá, no 6-max, 468 solves, perto de 65 h de runner estimadas por rodada com o fator 1,3 (perto de 47 h pelo tempo real das rodadas de dezembro de 2026); no 9-max, 130 solves, perto de 20 h estimadas (16 h reais). Para rodar só o necessário:

- A rodada 1 roda sempre: a realização da semente não é medida.
- A rodada N + 1 só roda se a N não convergiu. A rodada N converge quando, em cada nó curado, a mudança média por classe entre as soluções N e N − 1 (a maior diferença de frequência de uma ação, pesada por combos e pelo alcance) fica em até 0,02 e, entre as mãos que não são indiferentes (folga de mais de 0,05 bb entre o EV das duas melhores ações), a maior mudança fica em até 0,10 (`pontofixo::convergiu`). O job `preparar` recusa a rodada N + 1 quando a N convergiu, e o resumo do job `final` diz o que vem depois.
- A rodada 3 é a última: sem convergir, a solução final usa o R médio das rodadas 2 e 3, e não há rodada 4.
- Numa rodada N ≥ 2, a família cujos ranges mudaram no máximo 0,02 por classe reaproveita os solves da rodada anterior; só as que mudaram rodam de novo.

Assim cada formato usa de 1 a 3 rodadas: no máximo perto de 3 × 65 h no 6-max e 3 × 20 h no 9-max, e menos quando converge antes ou quando as famílias se repetem.

## Tabelas publicadas

As tabelas que o solver gera (ranges e EV por ação de cada nó, EV por posição, soluções e fatores de realização) são um resultado publicado deste projeto: saem como release pública do repositório, com a tag `tabelas-<formato>-r<N>-<commit curto>`, um `.zip` por artifact (`ranges-*`, `nivel3-*`, `solucao-*`), a licença dos dados e o `SHA256SUMS` dos arquivos.

Quem cria a release é o dono do repositório, na máquina dele, com o `gh` autenticado:

```
python -I solver/nuvem/publicar_release.py --repo <dono>/<repositório> --run <run-id> --sha <commit> --ensaio
python -I solver/nuvem/publicar_release.py --repo <dono>/<repositório> --run <run-id> --sha <commit>
```

O script confere a execução pela API (este workflow, disparada à mão, concluída com sucesso, do commit dado e com o commit no branch padrão), baixa só os artifacts finais, aceita só arquivos `.json` válidos com nomes simples, confere o manifesto (formato, rodada, commit e hash do código) e o critério de parada (a rodada convergiu ou é a amortecida da rodada 3) e só então cria a release com `gh release create`. Ele não executa nada do que baixa. Com `--ensaio`, monta tudo e imprime o comando sem publicar.

## Licença

Copyright (C) 2026 dudu-rssf

O código é distribuído sob a GNU Affero General Public License, versão 3 ou posterior (AGPL-3.0-or-later). O texto está em `LICENSE`. Aviso de licença, como a AGPL recomenda:

> This program is free software: you can redistribute it and/or modify it under the terms of the GNU Affero General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.
>
> This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU Affero General Public License for more details.
>
> You should have received a copy of the GNU Affero General Public License along with this program. If not, see <https://www.gnu.org/licenses/>.

Os dados publicados nas releases (as tabelas e os demais arquivos JSON gerados pelo solver) são distribuídos sob a Creative Commons Attribution 4.0 International (CC BY 4.0); o texto está em `LICENSE-dados.txt`. Atribuição sugerida: "Solver de pré-flop do LearnPoker (dudu-rssf)", com o link do repositório.

Código de terceiros: `solver/src/preflop/avaliador.rs` é uma cópia adaptada de `src/hand.rs` e `src/hand_table.rs` do [postflop-solver](https://github.com/b-inary/postflop-solver) (b-inary, AGPL-3.0-or-later, commit 9d1509f); as mudanças estão no cabeçalho do arquivo. O postflop-solver também é dependência do crate, no mesmo commit.
