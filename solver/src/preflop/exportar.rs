//! Exportação da solução do pré-flop: as tabelas de ranges (`<formato>.json`, só
//! os nós curados) e os ranges de cada folha de flop (`preflop/saida/<formato>-folhas.json`),
//! de onde `ler_situacao` tira os ranges de uma linha.

use super::arvore::{Acao, Arvore, Filho, Tipo};
use super::cfr::{ev_por_acao, Estrategia};
use super::classes::{n_combos, CLASSES, N_CLASSES};
use super::equity::EquityHu;
use super::equity3::Equity3;
use super::jogo::JogoPreflop;
use super::pontofixo::{alcance_nos, alcances_da_folha, SolucaoPreflop};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const N: usize = N_CLASSES;
/// Peso mínimo exportado (abaixo dele, 0) e 3 casas.
pub const PESO_MIN: f64 = 0.005;
pub const VERSAO_SOLVER: &str = "learnpoker-preflop 1 (DCFR 1,5/0/2, 169 classes), postflop-solver 9d1509f";

fn casas(x: f64, n: i32) -> f64 {
    let m = 10f64.powi(n);
    let v = (x * m).round() / m;
    if v == 0.0 {
        0.0 // sem "-0.0"
    } else {
        v
    }
}

fn peso(x: f64) -> f64 {
    if x < PESO_MIN {
        0.0
    } else {
        casas(x, 3)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limper {
    pub posicao: String,
    /// Descrição do perfil para a tela ("paga sempre contra o isolamento").
    pub perfil: String,
    /// O range de limp no formato de range ("22+,A2s+,...").
    pub range: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Premissas {
    pub stack_bb: f64,
    pub ante: f64,
    pub rake: String,
    pub fonte: String,
    pub versao_solver: String,
    pub realizacao: String,
    pub exploitability_bb100: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limper: Option<Limper>,
    /// Cenário de squeeze: o cold caller declarado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coldcaller: Option<ColdCaller>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColdCaller {
    /// Quem abre e quem paga (o cold caller travado).
    pub abre: String,
    pub posicao: String,
    /// Descrição do perfil para a tela.
    pub perfil: String,
    /// O range de cold call ("JJ-22,AQs-A2s,...").
    pub range: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AcaoRanges {
    pub id: String,
    pub rotulo: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valor_bb: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MaoNo {
    /// Frequência de cada ação (3 casas).
    pub freq: Vec<f64>,
    /// EV de cada ação em bb em relação ao fold do nó (fold = 0), 2 casas.
    pub ev_bb: Vec<f64>,
    /// Probabilidade de o jogador ter a classe ao chegar ao nó: o produto da própria estratégia
    /// ao longo da linha (1 no primeiro a falar), 3 casas, 0 abaixo de 0,005.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chegada: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoRanges {
    pub id: String,
    pub linha: String,
    pub jogador: String,
    pub acoes: Vec<AcaoRanges>,
    pub maos: BTreeMap<String, MaoNo>,
    /// Frequência de cada ação no range que chega ao nó: a média de `freq` pesada por combos ×
    /// `chegada` (os valores exportados).
    pub freq_total: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TabelaRanges {
    pub formato: String,
    pub premissas: Premissas,
    pub nos: Vec<NoRanges>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolhaRanges {
    pub linha: String,
    /// Na ordem do pós-flop (o primeiro é o OOP).
    pub jogadores: Vec<String>,
    /// 169 pesos de cada jogador, 3 casas, 0 abaixo de 0,005.
    pub pesos: Vec<Vec<f64>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolhasRanges {
    pub formato: String,
    pub hash_config: String,
    pub rodada: u32,
    pub folhas: Vec<FolhaRanges>,
}

/// Fichas (0,1 bb) em bb com o menor texto: 25 → "2.5", 100 → "10" (`sep` é o separador decimal).
fn bb_curto(fichas: i32, sep: char) -> String {
    if fichas % 10 == 0 {
        format!("{}", fichas / 10)
    } else {
        format!("{}{sep}{}", fichas / 10, (fichas % 10).abs())
    }
}

/// Uma ação do nó como o app a lê: id ("fold", "check", "call", "limp", "allin", "raise-2.5")
/// e rótulo ("Raise 2,5 bb", "All-in 100 bb"; sem valor, "Fold", "Call", "Limp").
fn acao_ranges(a: &Arvore, x: Acao) -> AcaoRanges {
    let (id, rotulo, valor_bb) = match x {
        Acao::Fold => ("fold".to_string(), "Fold".to_string(), None),
        Acao::Check => ("check".into(), "Check".into(), None),
        Acao::Call => ("call".into(), "Call".into(), None),
        Acao::Limp => ("limp".into(), "Limp".into(), None),
        Acao::Raise(v) => (format!("raise-{}", bb_curto(v, '.')), format!("Raise {} bb", bb_curto(v, ',')), Some(f64::from(v) / 10.0)),
        Acao::AllIn => ("allin".into(), format!("All-in {} bb", bb_curto(a.stack, ',')), Some(f64::from(a.stack) / 10.0)),
    };
    AcaoRanges { id, rotulo, valor_bb }
}

/// A linha da árvore ("SB limp 1.0, BB raise 10.0") na notação do app ("SB limp, BB raise 10"):
/// sem os folds, o raise com o menor número, limp e all-in sem valor.
pub fn linha_app(linha: &str) -> String {
    linha
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .filter_map(|t| {
            let p: Vec<&str> = t.split_whitespace().collect();
            match p.as_slice() {
                [_, "fold", ..] => None,
                [pos, "raise", v] => {
                    let f = (v.parse::<f64>().unwrap_or(0.0) * 10.0).round() as i32;
                    Some(format!("{pos} raise {}", bb_curto(f, '.')))
                }
                [pos, verbo @ ("limp" | "allin"), ..] => Some(format!("{pos} {verbo}")),
                _ => Some(t.to_string()),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A tabela dos nós dados (índices na árvore) a partir de uma solução.
pub fn tabela(
    a: &Arvore,
    sol: &SolucaoPreflop,
    hu: &EquityHu,
    tres: Option<&Equity3>,
    nos: &[usize],
    realizacao_texto: &str,
    limper: Option<Limper>,
) -> Result<TabelaRanges, String> {
    if sol.nos.len() != a.nos.len() || (0..a.nos.len()).any(|i| sol.nos[i] != a.id(i)) {
        return Err("a solução não é desta árvore (os ids dos nós não batem)".into());
    }
    let e = sol.estrategia();
    let r = sol.realizacao();
    let j = JogoPreflop::novo(a, hu, tres, &r)?;
    let alc = alcance_nos(a, &e);
    let mut out = Vec::with_capacity(nos.len());
    for &i in nos {
        let no = &a.nos[i];
        let na = no.acoes.len();
        let ev = ev_por_acao(&j, &e, i);
        let fold = no.acoes.iter().position(|&x| x == Acao::Fold);
        let mut maos = BTreeMap::new();
        let mut tot = vec![0.0; na];
        let mut soma_peso = 0.0;
        for h in 0..N {
            let freq: Vec<f64> = (0..na).map(|k| f64::from(e.por_no[i][k * N + h])).collect();
            let ev_bb: Vec<f64> = (0..na)
                .map(|k| {
                    if Some(k) == fold {
                        0.0
                    } else {
                        let base = fold.map_or(0.0, |f| ev[f][h]);
                        let v = ev[k][h] - base;
                        if v.is_finite() {
                            casas(v, 2)
                        } else {
                            0.0
                        }
                    }
                })
                .collect();
            // freqTotal com os números exportados (freq e chegada arredondados), para bater com a
            // média que o validador do app refaz
            let freq: Vec<f64> = freq.iter().map(|&x| casas(x, 3)).collect();
            let chegada = peso(alc[i][h]);
            let w = n_combos(h) as f64 * chegada;
            soma_peso += w;
            for k in 0..na {
                tot[k] += w * freq[k];
            }
            maos.insert(CLASSES[h].to_string(), MaoNo { freq, ev_bb, chegada: Some(chegada) });
        }
        let linha = linha_app(&no.linha);
        let jogador = a.config.posicoes[no.jogador].clone();
        out.push(NoRanges {
            id: format!("{}:{linha}|{jogador}", a.config.formato),
            linha,
            jogador,
            acoes: no.acoes.iter().map(|&x| acao_ranges(a, x)).collect(),
            maos,
            freq_total: tot.iter().map(|&x| casas(if soma_peso > 0.0 { x / soma_peso } else { 0.0 }, 3)).collect(),
        });
    }
    let c = &a.config;
    Ok(TabelaRanges {
        formato: c.formato.clone(),
        premissas: Premissas {
            stack_bb: c.stack_bb,
            ante: 0.0,
            rake: format!("{}% com teto de {} bb, sem rake sem flop", casas(c.rake.taxa * 100.0, 2), c.rake.teto_bb),
            fonte: "solver".into(),
            // o hash da config vai na saída dentro deste texto, para as chaves
            // ficarem as do formato da tabela
            versao_solver: format!("{VERSAO_SOLVER}; config {}", sol.hash_config),
            realizacao: realizacao_texto.into(),
            exploitability_bb100: casas(sol.soma_bb100, 3),
            limper,
            coldcaller: None,
        },
        nos: out,
    })
}

/// Os ranges de cada folha que vê o flop.
pub fn folhas(a: &Arvore, sol: &SolucaoPreflop) -> FolhasRanges {
    let e = sol.estrategia();
    let mut v = Vec::new();
    for (k, f) in a.folhas.iter().enumerate() {
        let Tipo::Flop { jogadores, .. } = &f.tipo else { continue };
        let alc = alcances_da_folha(a, &e, k);
        v.push(FolhaRanges {
            linha: f.linha.clone(),
            jogadores: jogadores.iter().map(|&p| a.config.posicoes[p].clone()).collect(),
            pesos: jogadores.iter().map(|&p| alc[p].iter().map(|&x| peso(x)).collect()).collect(),
        });
    }
    FolhasRanges { formato: a.config.formato.clone(), hash_config: sol.hash_config.clone(), rodada: sol.rodada_da_tabela(), folhas: v }
}

/// Uma ação de linha normalizada: posição, nome e valor (se houver).
fn tokens(linha: &str) -> Vec<(String, String, Option<f64>)> {
    linha
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| {
            let mut p = t.split_whitespace();
            let pos = p.next().unwrap_or("").to_string();
            let nome = p.next().unwrap_or("").to_string();
            let valor = p.next().and_then(|v| v.parse::<f64>().ok());
            (pos, nome, valor)
        })
        .filter(|(_, nome, _)| nome != "fold")
        .collect()
}

fn mesma_linha(a: &str, b: &str) -> bool {
    let (x, y) = (tokens(a), tokens(b));
    x.len() == y.len()
        && x.iter().zip(&y).all(|(p, q)| {
            p.0 == q.0 && p.1 == q.1 && match (p.2, q.2) {
                (Some(u), Some(v)) => (u - v).abs() < 1e-9,
                _ => true,
            }
        })
}

fn distancia(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut ant: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut atual = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let custo = usize::from(a[i - 1] != b[j - 1]);
            atual[j] = (ant[j] + 1).min(atual[j - 1] + 1).min(ant[j - 1] + custo);
        }
        ant = atual;
    }
    ant[b.len()]
}

fn texto_range(pesos: &[f64]) -> String {
    CLASSES
        .iter()
        .zip(pesos)
        .filter(|(_, &w)| w > 0.0)
        .map(|(c, &w)| if w >= 1.0 { c.to_string() } else { format!("{c}:{w}") })
        .collect::<Vec<_>>()
        .join(",")
}

/// A folha de uma linha (formato do histórico do app, com ou sem os folds).
pub fn folha_da_linha<'a>(f: &'a FolhasRanges, linha: &str) -> Result<&'a FolhaRanges, String> {
    if let Some(x) = f.folhas.iter().find(|x| mesma_linha(&x.linha, linha)) {
        return Ok(x);
    }
    let mut perto: Vec<(usize, &str)> = f.folhas.iter().map(|x| (distancia(&x.linha, linha), x.linha.as_str())).collect();
    perto.sort();
    let sugestoes: Vec<String> = perto.iter().take(3).map(|(_, l)| format!("\"{l}\"")).collect();
    Err(format!("a linha \"{linha}\" não chega ao flop no {} (as mais próximas: {})", f.formato, sugestoes.join(", ")))
}

/// Ranges `[OOP, IP]` da linha no formato do postflop-solver.
pub fn range_da_linha(f: &FolhasRanges, linha: &str) -> Result<[String; 2], String> {
    let x = folha_da_linha(f, linha)?;
    if x.jogadores.len() != 2 {
        return Err(format!("a linha \"{linha}\" vê o flop com {} jogadores; a situação é heads-up", x.jogadores.len()));
    }
    let r = [texto_range(&x.pesos[0]), texto_range(&x.pesos[1])];
    for (k, t) in r.iter().enumerate() {
        if t.is_empty() {
            return Err(format!("a linha \"{linha}\": o range do {} está vazio", x.jogadores[k]));
        }
    }
    Ok(r)
}

pub fn ler_folhas(caminho: &std::path::Path) -> Result<FolhasRanges, String> {
    let texto = std::fs::read_to_string(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    serde_json::from_str(&texto).map_err(|e| format!("{}: {e}", caminho.display()))
}

/// A tabela exportada (`<nome>.json`) leva `formato` igual ao nome do arquivo
/// ("6max", "6max-iso-HJ", ...) e o prefixo dos ids acompanha (id = `<formato>:<linha>|<jogador>`),
/// para o app aceitar vários arquivos sem ids repetidos.
pub fn com_nome_do_arquivo(mut t: TabelaRanges, nome: &str) -> TabelaRanges {
    let antigo = format!("{}:", t.formato);
    for n in &mut t.nos {
        if let Some(resto) = n.id.strip_prefix(&antigo) {
            n.id = format!("{nome}:{resto}");
        }
    }
    t.formato = nome.to_string();
    t
}

/// Abaixo deste alcance da linha, um nó depois de open e call não é exportado (o squeeze curado
/// também sai): a estratégia ali quase não é jogada e o CFR não a otimiza.
pub const ALCANCE_MIN_SQUEEZE: f64 = 0.03;

/// O nó vem depois de exatamente um open (raise) e um call, com os outros em fold: o squeeze de
/// quem fala depois do caller e a decisão do SB e do BB nessa linha.
pub fn eh_open_e_call(a: &Arvore, no: usize) -> bool {
    let partes: Vec<&str> = a.nos[no].linha.split(", ").collect();
    partes.len() == 2 && partes[0].contains(" raise ") && partes[1].ends_with(" call")
}

fn caminho_ate(a: &Arvore, alvo: usize) -> Vec<(usize, usize)> {
    fn busca(a: &Arvore, i: usize, alvo: usize, pilha: &mut Vec<(usize, usize)>) -> bool {
        if i == alvo {
            return true;
        }
        for (k, f) in a.nos[i].filhos.iter().enumerate() {
            if let Filho::No(j) = *f {
                pilha.push((i, k));
                if busca(a, j, alvo, pilha) {
                    return true;
                }
                pilha.pop();
            }
        }
        false
    }
    let mut pilha = Vec::new();
    busca(a, 0, alvo, &mut pilha);
    pilha
}

/// Alcance da linha até o nó: o produto, entre os jogadores que já agiram (os folds implícitos
/// também), da fração dos combos de cada um que toma o caminho (pesada por combos, sem card
/// removal entre eles).
pub fn alcance_da_linha(a: &Arvore, e: &Estrategia, no: usize) -> f64 {
    let mut alc = vec![vec![1.0f64; N]; a.n_jogadores()];
    let mut agiu = vec![false; a.n_jogadores()];
    for (i, k) in caminho_ate(a, no) {
        let p = a.nos[i].jogador;
        agiu[p] = true;
        for h in 0..N {
            alc[p][h] *= f64::from(e.por_no[i][k * N + h]);
        }
    }
    let total: f64 = (0..N).map(|h| n_combos(h) as f64).sum();
    (0..a.n_jogadores())
        .filter(|&p| agiu[p])
        .map(|p| (0..N).map(|h| n_combos(h) as f64 * alc[p][h]).sum::<f64>() / total)
        .product()
}

/// Os nós da tabela: os curados, menos os de open e call com a linha abaixo de 3%, mais todos os
/// nós de open e call (de qualquer posição) com a linha em 3% ou mais, na ordem da árvore.
pub fn nos_a_exportar(a: &Arvore, e: &Estrategia, curados: &[usize]) -> Vec<usize> {
    let passa = |i: usize| alcance_da_linha(a, e, i) >= ALCANCE_MIN_SQUEEZE;
    let mut v: Vec<usize> = curados.iter().copied().filter(|&i| !eh_open_e_call(a, i)).collect();
    for i in 0..a.nos.len() {
        if eh_open_e_call(a, i) && passa(i) && !v.contains(&i) {
            v.push(i);
        }
    }
    v
}

/// Os nós de quem fala depois do limp do limper do isolamento, na ordem da árvore.
pub fn nos_iso(a: &Arvore) -> Vec<usize> {
    let Some(l) = &a.config.limper else { return Vec::new() };
    let linha = format!("{} limp 1.0", l.posicao);
    (0..a.nos.len()).filter(|&i| a.nos[i].linha == linha && a.config.posicoes[a.nos[i].jogador] != l.posicao).collect()
}

/// Os nós de quem fala depois do open e do cold call declarado (squeeze e blinds), na ordem da
/// árvore.
pub fn nos_squeeze(a: &Arvore) -> Vec<usize> {
    let Ok(i) = super::jogo::no_coldcaller(a) else { return Vec::new() };
    let no = &a.nos[i];
    let Some(k) = no.acoes.iter().position(|&x| x == Acao::Call) else { return Vec::new() };
    let linha = format!("{}, {} call", no.linha, a.config.posicoes[no.jogador]);
    (0..a.nos.len()).filter(|&j| a.nos[j].linha == linha && matches!(no.filhos[k], Filho::No(_))).collect()
}

/// O cold caller declarado na config, para as premissas da tabela.
pub fn coldcaller_da_config(a: &Arvore) -> Option<ColdCaller> {
    a.config.coldcaller.as_ref().map(|c| ColdCaller {
        abre: c.abre.clone(),
        posicao: c.posicao.clone(),
        perfil: c.perfil.clone(),
        range: c.range.clone(),
    })
}

/// O limper declarado na config, para as premissas da tabela.
pub fn limper_da_config(a: &Arvore) -> Option<Limper> {
    a.config.limper.as_ref().map(|l| Limper { posicao: l.posicao.clone(), perfil: l.perfil.clone(), range: l.range.clone() })
}

/// EV de cada posição na raiz, em bb/100.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EvPosicao {
    pub formato: String,
    /// "solver" (o app recusa "teste" e arquivo sem procedência).
    pub fonte: String,
    pub hash_config: String,
    pub rodada: u32,
    /// Por posição, na ordem do pré-flop: (posição, bb/100), 1 casa.
    pub ev_bb100: Vec<(String, f64)>,
    /// A soma dos EVs mais o rake esperado com R = 1, da mesma estratégia (o resto do card removal
    /// aproximado: com o bunching aos pares, uns 0,2 bb/100 no 6-max; zero no heads-up).
    pub lacuna_conservacao_bb100: f64,
    /// A soma dos EVs com o R desta solução (os `ev_bb100`, sem arredondar) mais o rake esperado,
    /// o dos all-ins e o pós-flop do modelo (bb/100).
    pub lacuna_com_r_bb100: f64,
    /// `lacuna_com_r_bb100 − lacuna_conservacao_bb100`: o valor que o R cria ou destrói, sem o
    /// erro do card removal. Perto de zero com a divisão conservativa do flop (a rodada 1 do
    /// 6-max, antes dela, dava +134); acima de 1 bb/100 em módulo a rodada não converge e o
    /// `publicar_release.py` recusa a release.
    pub excesso_realizacao_bb100: f64,
}

pub fn ev_por_posicao(a: &Arvore, sol: &SolucaoPreflop, hu: &EquityHu, tres: Option<&Equity3>) -> Result<EvPosicao, String> {
    let r = sol.realizacao();
    let e = sol.estrategia();
    let j = JogoPreflop::novo(a, hu, tres, &r)?;
    let v = super::cfr::valores(&j, &e);
    let p = super::jogo::prob_folhas(&j, &e);
    let com_r = 100.0 * (v.iter().sum::<f64>() + super::pontofixo::rake_esperado(&j, &p));
    // a lacuna com R = 1 da mesma estratégia, refeita aqui (a conta é a da solução, `excesso_realizacao`)
    let lacuna = super::pontofixo::lacuna_conservacao(a, hu, tres, &e)?;
    Ok(EvPosicao {
        formato: a.config.formato.clone(),
        fonte: "solver".into(),
        hash_config: sol.hash_config.clone(),
        rodada: sol.rodada_da_tabela(),
        ev_bb100: a.config.posicoes.iter().zip(&v).map(|(p, x)| (p.clone(), casas(100.0 * x, 1))).collect(),
        lacuna_conservacao_bb100: casas(lacuna, 2),
        lacuna_com_r_bb100: casas(com_r, 2),
        excesso_realizacao_bb100: casas(com_r - lacuna, 2),
    })
}
