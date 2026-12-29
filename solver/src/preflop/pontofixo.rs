//! Laço de ponto fixo entre o pré-flop e a realização de equity.
//!
//! Rodada 0: o pré-flop com a semente de R. Rodada N ≥ 1: os ranges de cada família saem
//! da folha representante da solução N − 1, o postflop-solver mede R de novo sobre eles e o
//! pré-flop é resolvido com esse R. O laço para quando a mudança entre duas soluções seguidas
//! fica dentro do critério de parada (`convergiu`) nos nós curados; se chegar à última rodada sem convergir, R vira a média
//! das duas últimas e o pré-flop é resolvido uma vez mais (com aviso).
//!
//! Tudo é retomável: a solução de cada rodada guarda o hash das entradas e é lida de volta se o
//! hash confere; os solves pós-flop reaproveitam os brutos (`realizacao::medir_com`).

use super::arvore::{achar_folha, achar_id, achar_no, ler_config, montar_arvore, Acao, Arvore, Config, Filho, Tipo};
use super::cfr::{ev_por_acao, resolver_com, valores, Estrategia, Trava};
use super::classes::{n_combos, CLASSES, N_CLASSES};
use super::equity::{fnv1a64, gravar_atomico, EquityHu};
use super::equity3::Equity3;
use super::folhas::{constante, rake_allin, semente, Realizacao};
use super::jogo::{prob_folhas, JogoPreflop};
use super::realizacao::{arvore_da_familia, medir_com, ArvoreRealizacao, FatoresFamilia, SpotRealizacao};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const N: usize = N_CLASSES;

/// Abaixo deste alcance a estratégia de uma classe num nó não conta na mudança.
pub const ALCANCE_MIN: f64 = 0.005;
/// Critério de parada (decidido em 25/12/2026, no lugar do Δ do range por classe): em cada nó
/// curado, a mudança média ponderada por combos que chegam ao nó ≤ 0,02, e entre as mãos não
/// indiferentes (EV da melhor ação menos o da segunda > 0,05 bb) a maior mudança ≤ 0,10.
pub const MAX_MEDIA_NO: f64 = 0.02;
pub const MAX_DELTA_CLASSE: f64 = 0.10;
pub const EV_INDIFERENTE_BB: f64 = 0.05;
/// O Δ do range do critério antigo (só no relatório).
pub const MAX_DELTA_RANGE: f64 = 0.01;
/// Alarme de conservação (26/12/2026): acima deste |excesso de realização| a rodada não converge.
/// O excesso é a lacuna com o R da solução menos a lacuna da mesma estratégia com R = 1
/// (`excesso_realizacao`): a diferença tira o erro do card removal aproximado, que não vem do R
/// (uns 0,3 bb/100 no 6-max e mais no 9-max, com o bunching aos pares), e sobra o valor que o R
/// cria ou destrói. Com a divisão conservativa do flop fica perto de zero.
pub const MAX_EXCESSO_BB100: f64 = 1.0;

/// Caminho da raiz até a folha: (nó, ação) em ordem.
fn caminho(a: &Arvore, folha: usize) -> Vec<(usize, usize)> {
    fn busca(a: &Arvore, i: usize, folha: usize, pilha: &mut Vec<(usize, usize)>) -> bool {
        for (k, f) in a.nos[i].filhos.iter().enumerate() {
            pilha.push((i, k));
            let achou = match *f {
                Filho::Folha(x) => x == folha,
                Filho::No(j) => busca(a, j, folha, pilha),
            };
            if achou {
                return true;
            }
            pilha.pop();
        }
        false
    }
    let mut pilha = Vec::new();
    busca(a, 0, folha, &mut pilha);
    pilha
}

/// Alcance de cada jogador numa folha: o produto da própria estratégia no caminho, por classe.
pub fn alcances_da_folha(a: &Arvore, e: &Estrategia, folha: usize) -> Vec<Vec<f64>> {
    let mut alc = vec![vec![1.0; N]; a.n_jogadores()];
    for (i, k) in caminho(a, folha) {
        let p = a.nos[i].jogador;
        for h in 0..N {
            alc[p][h] *= f64::from(e.por_no[i][k * N + h]);
        }
    }
    alc
}

/// Ranges `[OOP, IP]` de quem vê o flop heads-up na folha: o peso de cada classe (de 0 a 1) é o
/// produto da estratégia do jogador no caminho. Erro se a folha não é um flop heads-up.
pub fn ranges_da_folha(a: &Arvore, e: &Estrategia, folha: usize) -> Result<[Vec<f64>; 2], String> {
    let f = &a.folhas[folha];
    let Tipo::Flop { jogadores, .. } = &f.tipo else {
        return Err(format!("a folha \"{}\" não vê o flop", f.linha));
    };
    if jogadores.len() != 2 {
        return Err(format!("a folha \"{}\" tem {} jogadores no flop", f.linha, jogadores.len()));
    }
    let mut alc = alcances_da_folha(a, e, folha);
    Ok([std::mem::take(&mut alc[jogadores[0]]), std::mem::take(&mut alc[jogadores[1]])])
}

/// Alcance do jogador da vez em cada nó (o produto da própria estratégia até ali).
pub fn alcance_nos(a: &Arvore, e: &Estrategia) -> Vec<Vec<f64>> {
    let mut out = vec![Vec::new(); a.nos.len()];
    fn rec(a: &Arvore, e: &Estrategia, i: usize, alc: &mut Vec<Vec<f64>>, out: &mut [Vec<f64>]) {
        let p = a.nos[i].jogador;
        out[i] = alc[p].clone();
        for (k, f) in a.nos[i].filhos.iter().enumerate() {
            if let Filho::No(j) = *f {
                let antes = alc[p].clone();
                for h in 0..N {
                    alc[p][h] *= f64::from(e.por_no[i][k * N + h]);
                }
                rec(a, e, j, alc, out);
                alc[p] = antes;
            }
        }
    }
    let mut alc = vec![vec![1.0; N]; a.n_jogadores()];
    rec(a, e, 0, &mut alc, &mut out);
    out
}

/// A maior mudança entre duas soluções nos nós curados.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mudanca {
    /// Maior |Δ freq| de uma ação para uma classe que chega ao nó (alcance ≥ 0,005 nas duas).
    pub max_classe: f64,
    pub no_pior: String,
    pub classe_pior: String,
    /// Maior |Δ| da frequência total de uma ação no range que chega ao nó (pesada por combos e
    /// pelo alcance de cada solução).
    pub max_range: f64,
    pub no_pior_range: String,
    /// A maior, entre os nós curados, mudança média por classe (a maior |Δ freq| de uma ação),
    /// pesada por combos × alcance médio das duas soluções, nas classes que chegam ao nó.
    #[serde(default)]
    pub max_media_no: f64,
    #[serde(default)]
    pub no_pior_media: String,
    /// Maior |Δ freq| entre as mãos não indiferentes na solução nova (sem EV, todas contam).
    #[serde(default)]
    pub max_classe_decidida: f64,
    #[serde(default)]
    pub no_pior_decidida: String,
    #[serde(default)]
    pub classe_pior_decidida: String,
}

/// Frequência total de cada ação no nó, pesada por combos e alcance.
fn freq_total(e: &Estrategia, i: usize, alc: &[f64]) -> Vec<f64> {
    let na = e.por_no[i].len() / N;
    let peso: Vec<f64> = (0..N).map(|h| n_combos(h) as f64 * alc[h]).collect();
    let tot: f64 = peso.iter().sum();
    (0..na)
        .map(|k| if tot > 0.0 { (0..N).map(|h| peso[h] * f64::from(e.por_no[i][k * N + h])).sum::<f64>() / tot } else { 0.0 })
        .collect()
}

pub fn mudanca(a: &Arvore, antes: &Estrategia, depois: &Estrategia, nos: &[usize]) -> Mudanca {
    mudanca_com_ev(a, antes, depois, nos, &BTreeMap::new())
}

/// EV da melhor ação menos o da segunda, por classe (NaN se a classe não chega ao nó).
pub fn folga_ev(ev: &[Vec<f64>], h: usize) -> f64 {
    let mut v: Vec<f64> = ev.iter().map(|x| x[h]).filter(|x| x.is_finite()).collect();
    if v.len() < 2 {
        return f64::NAN;
    }
    v.sort_by(|x, y| y.partial_cmp(x).unwrap());
    v[0] - v[1]
}

/// A mudança com o EV de cada ação na solução nova (`evs[nó][ação][classe]`, em bb, de
/// `cfr::ev_por_acao`): uma classe é indiferente no nó se a folga entre as duas melhores ações é
/// ≤ 0,05 bb; nó sem EV no mapa conta todas as classes como decididas.
pub fn mudanca_com_ev(
    a: &Arvore,
    antes: &Estrategia,
    depois: &Estrategia,
    nos: &[usize],
    evs: &BTreeMap<usize, Vec<Vec<f64>>>,
) -> Mudanca {
    let (alc_a, alc_d) = (alcance_nos(a, antes), alcance_nos(a, depois));
    let mut m = Mudanca {
        max_classe: 0.0,
        no_pior: String::new(),
        classe_pior: String::new(),
        max_range: 0.0,
        no_pior_range: String::new(),
        max_media_no: 0.0,
        no_pior_media: String::new(),
        max_classe_decidida: 0.0,
        no_pior_decidida: String::new(),
        classe_pior_decidida: String::new(),
    };
    for &i in nos {
        let na = a.nos[i].acoes.len();
        let (mut soma, mut peso) = (0.0, 0.0);
        for h in 0..N {
            if alc_a[i][h].min(alc_d[i][h]) < ALCANCE_MIN {
                continue;
            }
            let decidida = evs.get(&i).map_or(true, |ev| folga_ev(ev, h) > EV_INDIFERENTE_BB);
            let mut maior = (0.0, 0);
            for k in 0..na {
                let d = (f64::from(depois.por_no[i][k * N + h]) - f64::from(antes.por_no[i][k * N + h])).abs();
                if d > maior.0 {
                    maior = (d, k);
                }
            }
            let (d, k) = maior;
            let rotulo = || format!("{} {}", CLASSES[h], a.rotulo(a.nos[i].acoes[k]));
            if d > m.max_classe {
                m.max_classe = d;
                m.no_pior = a.id(i);
                m.classe_pior = rotulo();
            }
            if decidida && d > m.max_classe_decidida {
                m.max_classe_decidida = d;
                m.no_pior_decidida = a.id(i);
                m.classe_pior_decidida = rotulo();
            }
            let w = n_combos(h) as f64 * 0.5 * (alc_a[i][h] + alc_d[i][h]);
            soma += w * d;
            peso += w;
        }
        if peso > 0.0 && soma / peso > m.max_media_no {
            m.max_media_no = soma / peso;
            m.no_pior_media = a.id(i);
        }
        let (fa, fd) = (freq_total(antes, i, &alc_a[i]), freq_total(depois, i, &alc_d[i]));
        for k in 0..na {
            let d = (fd[k] - fa[k]).abs();
            if d > m.max_range {
                m.max_range = d;
                m.no_pior_range = format!("{} ({})", a.id(i), a.rotulo(a.nos[i].acoes[k]));
            }
        }
    }
    m
}

/// O critério de parada: média por nó ≤ 0,02 e a maior mudança das mãos não indiferentes ≤ 0,10.
pub fn convergiu(m: &Mudanca) -> bool {
    m.max_media_no <= MAX_MEDIA_NO && m.max_classe_decidida <= MAX_DELTA_CLASSE
}

/// O excesso de realização dentro do teto (`teto`, em produção `MAX_EXCESSO_BB100`). NaN não passa.
pub fn excesso_dentro(excesso_bb100: f64, teto: f64) -> bool {
    excesso_bb100.abs() <= teto
}

/// O critério de parada com o alarme de conservação: a estratégia parou de mudar e o R da
/// rodada não cria nem destrói mais que `teto` bb/100.
pub fn convergiu_com_alarme(m: &Mudanca, excesso_bb100: f64, teto: f64) -> bool {
    convergiu(m) && excesso_dentro(excesso_bb100, teto)
}

fn primeiro_raise(a: &Arvore, i: usize) -> Option<Acao> {
    a.nos[i].acoes.iter().copied().find(|x| matches!(x, Acao::Raise(_) | Acao::AllIn))
}

/// Os nós curados: RFI de cada posição; cada resposta contra cada open; o opener contra cada
/// 3-bet; o 3-bettor contra o 4-bet; squeeze do BTN, do SB e do BB contra open mais call; BB
/// contra o limp do SB; SB contra o raise do BB depois do limp. Ids na ordem em que aparecem.
pub fn gerar_curados(a: &Arvore) -> Vec<String> {
    let pos = &a.config.posicoes;
    let n = pos.len();
    let mut ids: Vec<String> = Vec::new();
    let por = |i: usize, ids: &mut Vec<String>| {
        let id = a.id(i);
        if !ids.contains(&id) {
            ids.push(id);
        }
    };
    for p in pos.iter().take(n - 1) {
        if let Ok(i) = achar_no(a, "", p) {
            por(i, &mut ids);
        }
    }
    for x in 0..n - 1 {
        let Ok(i) = achar_no(a, "", &pos[x]) else { continue };
        let Some(open) = primeiro_raise(a, i) else { continue };
        let linha_open = format!("{} {}", pos[x], a.rotulo(open));
        for y in pos.iter().skip(x + 1) {
            let Ok(j) = achar_no(a, &linha_open, y) else { continue };
            por(j, &mut ids);
            let Some(tres) = primeiro_raise(a, j) else { continue };
            let linha3 = format!("{linha_open}, {y} {}", a.rotulo(tres));
            let Ok(k) = achar_no(a, &linha3, &pos[x]) else { continue };
            por(k, &mut ids);
            let Some(quatro) = primeiro_raise(a, k) else { continue };
            let linha4 = format!("{linha3}, {} {}", pos[x], a.rotulo(quatro));
            if let Ok(m) = achar_no(a, &linha4, y) {
                por(m, &mut ids);
            }
        }
    }
    for (abre, paga, squeeze) in [("HJ", "CO", "BTN"), ("CO", "BTN", "SB"), ("CO", "BTN", "BB")] {
        let Ok(i) = achar_no(a, "", abre) else { continue };
        let Some(open) = primeiro_raise(a, i) else { continue };
        if let Ok(j) = achar_no(a, &format!("{abre} {}, {paga} call", a.rotulo(open)), squeeze) {
            por(j, &mut ids);
        }
    }
    if let Ok(j) = achar_no(a, "SB limp", "BB") {
        por(j, &mut ids);
        if let Some(r) = primeiro_raise(a, j) {
            if let Ok(k) = achar_no(a, &format!("SB limp, BB {}", a.rotulo(r)), "SB") {
                por(k, &mut ids);
            }
        }
    }
    ids
}

/// Lê a lista de ids dos nós curados e devolve os índices na árvore.
pub fn ler_curados(a: &Arvore, caminho: &Path) -> Result<Vec<usize>, String> {
    let texto = std::fs::read_to_string(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    let ids: Vec<String> = serde_json::from_str(&texto).map_err(|e| format!("{}: {e}", caminho.display()))?;
    ids.iter().map(|id| achar_id(a, id).map_err(|e| format!("{}: {e}", caminho.display()))).collect()
}

/// A folha representante de cada família medida no formato (o par de posições que dá nome à
/// família). `None` nos formatos de teste: a representante é a folha heads-up mais provável.
pub fn representantes(formato: &str) -> Option<Vec<(&'static str, &'static str)>> {
    match formato {
        "6max" => Some(vec![
            ("F1", "UTG raise 2.5, BB call"),
            ("F2", "HJ raise 2.5, BB call"),
            ("F3", "CO raise 2.5, BB call"),
            ("F4", "BTN raise 2.5, BB call"),
            ("F5", "SB raise 3.0, BB call"),
            ("F6", "CO raise 2.5, BTN call"),
            ("F7", "UTG raise 2.5, CO call"),
            ("F8", "SB limp, BB check"),
            ("F9", "SB limp, BB raise 3.5, SB call"),
            ("T1", "BTN raise 2.5, BB raise 10.0, BTN call"),
            ("T2", "BTN raise 2.5, SB raise 10.0, BTN call"),
            ("T3", "UTG raise 2.5, BB raise 10.0, UTG call"),
            ("T4", "CO raise 2.5, BTN raise 8.5, CO call"),
            ("T5", "UTG raise 2.5, CO raise 8.5, UTG call"),
            ("T6", "SB raise 3.0, BB raise 9.0, SB call"),
            ("Q1", "BTN raise 2.5, BB raise 10.0, BTN raise 23.0, BB call"),
            ("Q2", "CO raise 2.5, BTN raise 8.5, CO raise 23.0, BTN call"),
            ("Q3", "SB raise 3.0, BB raise 9.0, SB raise 24.0, BB call"),
        ]),
        // as famílias do 6-max vêm da realização final do 6-max (a subárvore a partir do LJ é
        // a mesma); o 9-max mede só as cinco dele
        "9max" => Some(vec![
            ("E1", "UTG raise 2.5, BB call"),
            ("E2", "MP raise 2.5, BB call"),
            ("E3", "UTG raise 2.5, CO call"),
            ("E4", "UTG raise 2.5, BB raise 10.0, UTG call"),
            ("E5", "UTG raise 2.5, CO raise 8.5, UTG call"),
        ]),
        _ => None,
    }
}

/// As famílias de realização que aparecem na árvore.
pub fn familias_da_arvore(a: &Arvore) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for f in &a.folhas {
        if let Tipo::Flop { realizacao, .. } = &f.tipo {
            for (fam, _) in realizacao {
                if !v.contains(fam) {
                    v.push(fam.clone());
                }
            }
        }
    }
    v.sort();
    v
}

/// Folha representante de cada família medida: (família, folha).
pub fn folhas_representantes(a: &Arvore, e: &Estrategia) -> Result<Vec<(String, usize)>, String> {
    if let Some(lista) = representantes(&a.config.formato) {
        return lista
            .iter()
            .map(|(fam, linha)| {
                let f = achar_folha(a, linha)?;
                if a.folhas[f].familia() != Some(fam) {
                    return Err(format!("a folha \"{linha}\" é da família {:?}, não {fam}", a.folhas[f].familia()));
                }
                Ok((fam.to_string(), f))
            })
            .collect();
    }
    // a folha heads-up mais provável de cada família (alcances independentes, só para escolher)
    let pr = super::folhas::prior();
    let mut melhor: BTreeMap<String, (f64, usize)> = BTreeMap::new();
    for (k, f) in a.folhas.iter().enumerate() {
        let Tipo::Flop { jogadores, realizacao, .. } = &f.tipo else { continue };
        if jogadores.len() != 2 {
            continue;
        }
        let alc = alcances_da_folha(a, e, k);
        let p: f64 = alc.iter().map(|x| (0..N).map(|h| pr[h] * x[h]).sum::<f64>()).product();
        let fam = &realizacao[0].0;
        let atual = melhor.entry(fam.clone()).or_insert((-1.0, k));
        if p > atual.0 {
            *atual = (p, k);
        }
    }
    Ok(melhor.into_iter().map(|(fam, (_, k))| (fam, k)).collect())
}

/// O spot de realização de uma família: a linha, o pote e o stack da folha e os ranges.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpotFamilia {
    pub linha: String,
    pub pote_bb: f64,
    pub stack_bb: f64,
    /// 169 pesos de cada um, na ordem das classes, com 4 casas (as do range do postflop-solver).
    pub oop: Vec<f64>,
    pub ip: Vec<f64>,
}

fn quatro_casas(v: &[f64]) -> Vec<f64> {
    v.iter().map(|x| (x * 10_000.0).round() / 10_000.0).collect()
}

pub fn spot_da_folha(a: &Arvore, e: &Estrategia, folha: usize) -> Result<SpotFamilia, String> {
    let f = &a.folhas[folha];
    let [oop, ip] = ranges_da_folha(a, e, folha)?;
    let Tipo::Flop { jogadores, .. } = &f.tipo else { unreachable!() };
    Ok(SpotFamilia {
        linha: f.linha.clone(),
        pote_bb: f64::from(f.pote) / 10.0,
        stack_bb: f64::from(a.stack - f.investido[jogadores[0]]) / 10.0,
        oop: quatro_casas(&oop),
        ip: quatro_casas(&ip),
    })
}

fn max_delta(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max)
}

/// A solução do pré-flop de uma rodada, como fica gravada em `saida/<formato>-r<N>.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SolucaoPreflop {
    pub formato: String,
    pub rodada: u32,
    /// Hash de tudo o que entra no solve (config, R, m, iterações, alvo). Sem o tempo do solve:
    /// a mesma entrada dá os mesmos bytes, mesmo resolvida de novo (o tempo vai só para o log).
    pub hash: String,
    pub hash_config: String,
    pub amortecida: bool,
    pub iteracoes: u32,
    pub soma_bb100: f64,
    pub ganho_br_bb100: Vec<f64>,
    /// Soma dos EVs da raiz mais o rake esperado (dos all-ins e o pós-flop do modelo, `1 − ρ` do
    /// pote de cada folha de flop), com o R desta solução e esta estratégia (bb/100). Com a
    /// divisão conservativa do flop sobra o erro do card removal aproximado com mais de dois
    /// jogadores (o bunching aos pares, em `cfr.rs`; zero no heads-up). Até 26/12/2026 era
    /// medida com R = 1. O rake usa a probabilidade das folhas vista do jogador 0 (`prob_folhas`).
    pub lacuna_conservacao_bb100: f64,
    /// A mesma lacuna, da mesma estratégia, com R = 1 (só o card removal aproximado).
    pub lacuna_r1_bb100: f64,
    /// `lacuna_conservacao_bb100 − lacuna_r1_bb100`: o valor que o R cria ou destrói. Acima de
    /// `MAX_EXCESSO_BB100` em módulo a rodada não converge e a release não sai.
    pub excesso_realizacao_bb100: f64,
    /// De onde veio o R de cada família.
    pub realizacao: BTreeMap<String, String>,
    /// O R usado, `[OOP, IP]` por família, o ρ de cada família e o m do pote a 3 (a exportação
    /// refaz o jogo com eles). Família sem ρ: 1.
    pub r_familias: BTreeMap<String, [Vec<f64>; 2]>,
    /// Obrigatório: uma solução de antes da divisão conservativa (sem ρ) é de outro jogo e a
    /// exportação a recusa em vez de refazer o jogo com ρ = 1.
    pub rho_familias: BTreeMap<String, f64>,
    pub m_multiway: f64,
    pub mudanca: Option<Mudanca>,
    pub convergiu: Option<bool>,
    /// Cenário contra perfil declarado (iso, squeeze): a rodada do R final da mesa que ele usou
    /// (o `rodada` dos fatores do `final/` da mesa). O cenário resolve só a rodada 0 dele, mas as
    /// tabelas dizem a rodada da mesa (`rodada_da_tabela`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rodada_base: Option<u32>,
    /// O conjunto de flops do laço que gravou a solução ("26 flops (flops-26, impressão <hex>)"); a
    /// impressão também entra no `hash_config`. Num cenário é o do laço do cenário, o mesmo da mesa
    /// quando os dois rodam com o código da produção.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conjunto_flops: Option<String>,
    /// Id de cada nó e a estratégia (`acao * 169 + classe`).
    pub nos: Vec<String>,
    pub estrategia: Vec<Vec<f32>>,
}

impl SolucaoPreflop {
    pub fn estrategia(&self) -> Estrategia {
        Estrategia { por_no: self.estrategia.clone() }
    }

    /// A rodada que as tabelas exportadas dizem: a do R final da mesa num cenário, a própria
    /// nos outros.
    pub fn rodada_da_tabela(&self) -> u32 {
        self.rodada_base.unwrap_or(self.rodada)
    }

    pub fn realizacao(&self) -> Realizacao {
        Realizacao { por_familia: self.r_familias.clone(), rho: self.rho_familias.clone(), m_multiway: self.m_multiway }
    }
}

pub fn ler_solucao(caminho: &Path) -> Result<SolucaoPreflop, String> {
    let texto = std::fs::read_to_string(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    serde_json::from_str(&texto).map_err(|e| format!("{}: {e}", caminho.display()))
}

/// Soma dos EVs da raiz mais o rake esperado dos all-ins, com R = 1, em bb/100 (só o card
/// removal aproximado: com R = 1 e ρ = 1 não há rake pós-flop).
pub fn lacuna_conservacao(a: &Arvore, hu: &EquityHu, tres: Option<&Equity3>, e: &Estrategia) -> Result<f64, String> {
    lacuna_conservacao_modelo(a, hu, tres, e, true)
}

/// A lacuna com R = 1 e o bunching ligado ou desligado (`false`: o modelo de pares de antes,
/// `JogoPreflop::sem_bunching`; os testes medem que o critério reprova sem ele).
pub fn lacuna_conservacao_modelo(a: &Arvore, hu: &EquityHu, tres: Option<&Equity3>, e: &Estrategia, bunching: bool) -> Result<f64, String> {
    lacuna_conservacao_com(a, hu, tres, e, &constante(a, 1.0, 1.0), bunching)
}

/// A lacuna com o R `r` e a com R = 1, da mesma estratégia (bb/100): `(lacuna_r, lacuna_r1)`.
/// O excesso de realização é `lacuna_r − lacuna_r1`.
pub fn excesso_realizacao(a: &Arvore, hu: &EquityHu, tres: Option<&Equity3>, e: &Estrategia, r: &Realizacao) -> Result<(f64, f64), String> {
    Ok((lacuna_conservacao_com(a, hu, tres, e, r, true)?, lacuna_conservacao(a, hu, tres, e)?))
}

/// A conferência de conservação com o R `r` (o da rodada, desde 26/12/2026): soma dos EVs da raiz
/// mais o rake esperado, o dos all-ins e o pós-flop do modelo (`1 − ρ` do pote em cada folha de
/// flop), em bb/100. Com a divisão conservativa do flop sobra só o card removal aproximado;
/// positiva e grande quer dizer que o jogo cria valor (com o R aplicado a cada lado sozinho, a
/// rodada 1 do 6-max dava +134).
pub fn lacuna_conservacao_com(
    a: &Arvore,
    hu: &EquityHu,
    tres: Option<&Equity3>,
    e: &Estrategia,
    r: &Realizacao,
    bunching: bool,
) -> Result<f64, String> {
    let j = JogoPreflop::novo(a, hu, tres, r)?;
    let j = if bunching { j } else { j.sem_bunching() };
    let soma: f64 = valores(&j, e).iter().sum();
    let p = prob_folhas(&j, e);
    Ok(100.0 * (soma + rake_esperado(&j, &p)))
}

/// Rake esperado do jogo com a probabilidade `p` de cada folha (bb por mão): o dos all-ins e o
/// pós-flop do modelo, `(1 − ρ) · pote` em cada folha de flop.
pub fn rake_esperado(j: &JogoPreflop, p: &[f64]) -> f64 {
    let a = j.arvore;
    a.folhas
        .iter()
        .enumerate()
        .zip(p)
        .map(|((k, f), pr)| match f.tipo {
            Tipo::AllIn { .. } => pr * rake_allin(&a.config, f.pote) / 10.0,
            Tipo::Flop { .. } => pr * (1.0 - j.rho_folha(k)) * f64::from(f.pote) / 10.0,
            Tipo::Fold { .. } => 0.0,
        })
        .sum()
}

#[derive(Debug, Clone)]
pub struct ParametrosLaco {
    pub config: PathBuf,
    /// Última rodada desta execução (0: só o pré-flop com a semente e os spots dele).
    pub ate_rodada: u32,
    /// Na rodada `max_rodadas` sem convergir, R vira a média das duas últimas. Antes dela,
    /// uma execução que para sem convergir grava os spots da próxima rodada (para rodar a
    /// realização em partes na nuvem e continuar daqui).
    pub max_rodadas: u32,
    pub max_iter: u32,
    pub alvo_bb100: f64,
    pub flops: Vec<([u8; 3], f64)>,
    /// Nome do conjunto de flops (`flops::NOME_PRODUCAO` na produção): vai na solução e no texto
    /// das tabelas. Quem troca `flops` troca o nome junto.
    pub nome_flops: String,
    /// Árvore pós-flop de todas as famílias (None: `arvore_da_familia`).
    pub arvore_pos: Option<ArvoreRealizacao>,
    pub precisao_pos: f64,
    pub max_iter_pos: u32,
    pub epsilon: f64,
    pub max_comprimida_gb: f64,
    /// `preflop/saida`.
    pub pasta_saida: PathBuf,
    /// `preflop/realizacao/<formato>`.
    pub pasta_realizacao: PathBuf,
    /// Pastas com o R das famílias que esta config não mede, procuradas em ordem (o 9-max usa o
    /// final do 6-max; os cenários de isolamento não medem nada e usam o final do formato).
    pub base: Vec<PathBuf>,
    pub m_multiway: f64,
    /// Um spot cujos ranges mudaram no máximo isto por classe fica com os da rodada anterior
    /// (os solves pós-flop são reaproveitados).
    pub tolerancia_spot: f64,
    /// Teto do |excesso de realização| (bb/100): `MAX_EXCESSO_BB100` na produção (os testes
    /// baixam para ver o alarme disparar).
    pub max_excesso_bb100: f64,
}

impl ParametrosLaco {
    /// Padrões da produção: o conjunto de flops `flops::NOME_PRODUCAO`, a árvore padrão e a de limp, precisão
    /// pós-flop 0,5% do pote, ε 0,01. Alvo do pré-flop 0,05 bb/100 (o mínimo aceitável é 0,5): com 0,5 a frequência total de uma ação muda até 0,04 de um
    /// solve para outro mais preciso, acima do Δ do range do critério antigo; com 0,05 fica em 0,006 e o
    /// solve do 6-max leva menos de 1 min (medido em 25/12/2026).
    pub fn producao(config: PathBuf, raiz: &Path, formato: &str) -> Self {
        let iso = ler_config(&config).map(|c| c.cenario()).unwrap_or(false);
        let r = |f: &str| raiz.join("preflop/realizacao").join(f).join("final");
        let nome = nome_da_config(&config);
        let base = match (formato, iso) {
            ("9max", true) => vec![r("9max"), r("6max")],
            ("9max", false) | ("6max", true) => vec![r("6max")],
            _ => Vec::new(),
        };
        ParametrosLaco {
            config,
            ate_rodada: 3,
            max_rodadas: 3,
            max_iter: 20_000,
            alvo_bb100: 0.05,
            flops: super::flops::flops_producao(),
            nome_flops: super::flops::NOME_PRODUCAO.to_string(),
            arvore_pos: None,
            precisao_pos: 0.005,
            max_iter_pos: 1000,
            epsilon: 0.01,
            max_comprimida_gb: 9.0,
            pasta_saida: raiz.join("preflop/saida"),
            pasta_realizacao: raiz.join("preflop/realizacao").join(&nome),
            base,
            m_multiway: 1.0,
            tolerancia_spot: 0.02,
            max_excesso_bb100: MAX_EXCESSO_BB100,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ResultadoLaco {
    /// Caminho da solução de cada rodada (e da amortecida, se houve).
    pub solucoes: Vec<PathBuf>,
    pub final_: PathBuf,
    pub convergiu: bool,
    pub solves_preflop: usize,
    pub solves_pos: usize,
    pub ja_feitos_pos: usize,
    pub avisos: Vec<String>,
}

/// O nome da config sem a extensão ("6max", "6max-iso-HJ"): dá o nome das saídas.
pub fn nome_da_config(config: &Path) -> String {
    config.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn hash_realizacao(r: &Realizacao) -> Vec<u8> {
    let mut v = Vec::new();
    for (fam, [o, i]) in &r.por_familia {
        v.extend_from_slice(fam.as_bytes());
        for x in o.iter().chain(i) {
            v.extend_from_slice(&x.to_bits().to_le_bytes());
        }
        // ρ de cada família (1 sem ρ medido), desde a divisão conservativa
        v.extend_from_slice(&r.rho(fam).to_bits().to_le_bytes());
    }
    v.extend_from_slice(&r.m_multiway.to_bits().to_le_bytes());
    v
}

fn ler_fatores(caminho: &Path) -> Result<FatoresFamilia, String> {
    let texto = std::fs::read_to_string(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    serde_json::from_str(&texto).map_err(|e| format!("{}: {e}", caminho.display()))
}

fn copiar(de: &Path, para: &Path) -> Result<(), String> {
    let dados = std::fs::read(de).map_err(|e| format!("{}: {e}", de.display()))?;
    gravar_atomico(para, &dados)
}

fn gravar_json<T: Serialize>(caminho: &Path, v: &T) -> Result<(), String> {
    let texto = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    gravar_atomico(caminho, texto.as_bytes())
}

struct Contexto<'a> {
    p: &'a ParametrosLaco,
    a: Arvore,
    hu: &'a EquityHu,
    tres: Option<&'a Equity3>,
    hash_config: String,
    nome: String,
    curados: Vec<usize>,
    travas: Vec<Trava>,
    rodada_base: Option<u32>,
    conjunto_flops: String,
}

impl Contexto<'_> {
    fn caminho_solucao(&self, nome: &str) -> PathBuf {
        self.p.pasta_saida.join(format!("{}-{nome}.json", self.nome))
    }

    /// Resolve o pré-flop com R (ou lê a solução gravada com o mesmo hash).
    fn solucao(
        &self,
        nome: &str,
        rodada: u32,
        r: &Realizacao,
        origem: &BTreeMap<String, String>,
        amortecida: bool,
        log: &mut dyn FnMut(&str),
        res: &mut ResultadoLaco,
    ) -> Result<(SolucaoPreflop, PathBuf), String> {
        let caminho = self.caminho_solucao(nome);
        // v3: a folha de flop com a divisão conservativa (26/12/2026); uma solução v2 com o mesmo
        // R é de outro jogo e não pode ser reaproveitada
        let mut desc = format!("preflop-v3|{}|{}|{}|", self.hash_config, self.p.max_iter, self.p.alvo_bb100).into_bytes();
        desc.extend(hash_realizacao(r));
        let hash = format!("{:016x}", fnv1a64(&desc));
        if let Ok(mut s) = ler_solucao(&caminho) {
            if s.hash == hash {
                log(&format!("{nome}: já resolvido ({} iterações, {:.3} bb/100)", s.iteracoes, s.soma_bb100));
                // o hash não inclui a rodada do R da mesa (num cenário): o mesmo R pode vir de
                // uma rodada nova da mesa, e a solução passa a dizer essa rodada
                if s.rodada_base != self.rodada_base {
                    log(&format!("{nome}: rodada do R da mesa {:?} -> {:?}", s.rodada_base, self.rodada_base));
                    s.rodada_base = self.rodada_base;
                    gravar_json(&caminho, &s)?;
                    s = ler_solucao(&caminho)?;
                }
                self.alarme(nome, &s, log, res);
                return Ok((s, caminho));
            }
        }
        let j = JogoPreflop::novo(&self.a, self.hu, self.tres, r)?;
        log(&format!("{nome}: resolvendo o pré-flop ({} nós, até {} iterações, alvo {} bb/100)", self.a.nos.len(), self.p.max_iter, self.p.alvo_bb100));
        let (e, rel) = resolver_com(&j, self.p.max_iter, self.p.alvo_bb100, &self.travas, &mut |t, soma| {
            log(&format!("  iteração {t}: soma {soma:.3} bb/100"));
        });
        let (lacuna, lacuna_r1) = excesso_realizacao(&self.a, self.hu, self.tres, &e, r)?;
        res.solves_preflop += 1;
        let s = SolucaoPreflop {
            formato: self.a.config.formato.clone(),
            rodada,
            hash,
            hash_config: self.hash_config.clone(),
            amortecida,
            iteracoes: rel.iteracoes,
            soma_bb100: rel.soma_bb100,
            ganho_br_bb100: rel.ganho_br_por_jogador_bb100.clone(),
            lacuna_conservacao_bb100: lacuna,
            lacuna_r1_bb100: lacuna_r1,
            excesso_realizacao_bb100: lacuna - lacuna_r1,
            realizacao: origem.clone(),
            r_familias: r.por_familia.clone(),
            rho_familias: r.rho.clone(),
            m_multiway: r.m_multiway,
            mudanca: None,
            convergiu: None,
            rodada_base: self.rodada_base,
            conjunto_flops: Some(self.conjunto_flops.clone()),
            nos: (0..self.a.nos.len()).map(|i| self.a.id(i)).collect(),
            estrategia: e.por_no,
        };
        log(&format!(
            "{nome}: {} iterações, {:.1} s, soma {:.3} bb/100, lacuna de conservação {:+.3} bb/100 com o R da rodada e {:+.3} com R = 1: excesso de realização {:+.3} bb/100",
            s.iteracoes, rel.segundos, s.soma_bb100, s.lacuna_conservacao_bb100, s.lacuna_r1_bb100, s.excesso_realizacao_bb100
        ));
        gravar_json(&caminho, &s)?;
        // o que segue usa a solução como foi lida do arquivo (o f64 do serde_json pode não voltar
        // igual no último bit), para a retomada dar os mesmos bytes
        let s = ler_solucao(&caminho)?;
        self.alarme(nome, &s, log, res);
        Ok((s, caminho))
    }

    /// O alarme de conservação de toda solução (as rodadas, a amortecida e a rodada 0 de um
    /// cenário): excesso acima do teto vai para o log e para os avisos. A rodada não converge
    /// (`convergiu_com_alarme`) e o `publicar_release.py` recusa a release.
    fn alarme(&self, nome: &str, s: &SolucaoPreflop, log: &mut dyn FnMut(&str), res: &mut ResultadoLaco) {
        if !excesso_dentro(s.excesso_realizacao_bb100, self.p.max_excesso_bb100) {
            let msg = format!(
                "{nome}: excesso de realização {:+.3} bb/100 (lacuna {:+.3} com o R e {:+.3} com R = 1), acima de {}: o R está criando ou destruindo valor",
                s.excesso_realizacao_bb100, s.lacuna_conservacao_bb100, s.lacuna_r1_bb100, self.p.max_excesso_bb100
            );
            log(&msg);
            res.avisos.push(msg);
        }
    }

    /// Spots das famílias medidas a partir de uma solução; reaproveita os anteriores que não
    /// mudaram mais que a tolerância.
    fn spots(
        &self,
        e: &Estrategia,
        anteriores: Option<&BTreeMap<String, SpotFamilia>>,
        log: &mut dyn FnMut(&str),
    ) -> Result<BTreeMap<String, SpotFamilia>, String> {
        let mut out = BTreeMap::new();
        for (fam, folha) in folhas_representantes(&self.a, e)? {
            let novo = spot_da_folha(&self.a, e, folha)?;
            let s = match anteriores.and_then(|m| m.get(&fam)) {
                Some(v) if v.linha == novo.linha
                    && v.pote_bb == novo.pote_bb
                    && v.stack_bb == novo.stack_bb
                    && max_delta(&v.oop, &novo.oop).max(max_delta(&v.ip, &novo.ip)) <= self.p.tolerancia_spot =>
                {
                    log(&format!("  {fam}: ranges mudaram no máximo {:.4} por classe, ficam os da rodada anterior", max_delta(&v.oop, &novo.oop).max(max_delta(&v.ip, &novo.ip))));
                    v.clone()
                }
                _ => novo,
            };
            out.insert(fam, s);
        }
        Ok(out)
    }

    /// Mede R de cada família com os spots e grava `rN/<família>.json`.
    fn medir_rodada(
        &self,
        rodada: u32,
        spots: &BTreeMap<String, SpotFamilia>,
        log: &mut dyn FnMut(&str),
        res: &mut ResultadoLaco,
    ) -> Result<BTreeMap<String, FatoresFamilia>, String> {
        let (out, solves, ja) = medir_spots(self.p, &self.a.config, rodada, spots, log)?;
        res.solves_pos += solves;
        res.ja_feitos_pos += ja;
        Ok(out)
    }
}

/// O spot do postflop-solver de uma família com os parâmetros do laço.
pub fn spot_realizacao(p: &ParametrosLaco, c: &Config, fam: &str, s: &SpotFamilia) -> SpotRealizacao {
    SpotRealizacao {
        familia: fam.to_string(),
        pote: (s.pote_bb * 10.0).round() as i32,
        stack: (s.stack_bb * 10.0).round() as i32,
        ranges: [s.oop.clone(), s.ip.clone()],
        arvore: p.arvore_pos.clone().unwrap_or_else(|| arvore_da_familia(fam)),
        precisao: p.precisao_pos,
        max_iteracoes: p.max_iter_pos,
        epsilon: p.epsilon,
        rake_taxa: c.rake.taxa,
        rake_teto: c.rake.teto_bb * 10.0,
        max_comprimida_gb: p.max_comprimida_gb,
    }
}

/// A realização de uma rodada inteira: resolve (ou reaproveita dos brutos) cada família × flop
/// e grava `realizacao/<config>/r<rodada>/<família>.json`. Devolve os fatores, os solves feitos e
/// os reaproveitados.
pub fn medir_spots(
    p: &ParametrosLaco,
    c: &Config,
    rodada: u32,
    spots: &BTreeMap<String, SpotFamilia>,
    log: &mut dyn FnMut(&str),
) -> Result<(BTreeMap<String, FatoresFamilia>, usize, usize), String> {
    let mut out = BTreeMap::new();
    let (mut solves, mut ja) = (0, 0);
    let brutos = p.pasta_realizacao.join("brutos");
    for (fam, s) in spots {
        let spot = spot_realizacao(p, c, fam, s);
        let m = medir_com(&spot, &p.flops, &brutos, &mut |l| log(&format!("  {l}")))?;
        solves += m.solves;
        ja += m.ja_feitos;
        for aviso in &m.fatores.avisos {
            log(&format!("  aviso {fam}: {aviso}"));
        }
        gravar_json(&p.pasta_realizacao.join(format!("r{rodada}")).join(format!("{fam}.json")), &m.fatores)?;
        out.insert(fam.clone(), m.fatores);
    }
    Ok((out, solves, ja))
}

/// R da rodada: as famílias medidas com os fatores dados, as outras da base ou da semente.
fn montar_r(
    a: &Arvore,
    medidas: &BTreeMap<String, FatoresFamilia>,
    nomes_medidos: &[String],
    base: &BTreeMap<String, FatoresFamilia>,
    m: f64,
    rotulo: &str,
) -> Result<(Realizacao, BTreeMap<String, String>), String> {
    let mut r = semente(a);
    r.m_multiway = m;
    let mut origem = BTreeMap::new();
    // o ρ vem junto com o R: sem ele a folha não sabe quanto do pote dividir
    let rho = |f: &FatoresFamilia, fam: &str| -> Result<f64, String> {
        f.rho.ok_or_else(|| format!("os fatores da família {fam} não têm ρ (medidos antes da divisão conservativa): meça a família de novo com este código"))
    };
    for fam in familias_da_arvore(a) {
        if let Some(f) = medidas.get(&fam) {
            r.por_familia.insert(fam.clone(), f.r.clone());
            r.rho.insert(fam.clone(), rho(f, &fam)?);
            origem.insert(fam, rotulo.to_string());
        } else if nomes_medidos.contains(&fam) {
            origem.insert(fam, "semente".to_string());
        } else if let Some(f) = base.get(&fam) {
            r.por_familia.insert(fam.clone(), f.r.clone());
            r.rho.insert(fam.clone(), rho(f, &fam)?);
            origem.insert(fam, "base".to_string());
        } else {
            return Err(format!("a família {fam} não é medida neste formato e falta na base"));
        }
    }
    Ok((r, origem))
}

/// Roda o laço até `ate_rodada` ou até convergir.
pub fn rodar(p: &ParametrosLaco, hu: &EquityHu, tres: Option<&Equity3>, log: &mut dyn FnMut(&str)) -> Result<ResultadoLaco, String> {
    let texto = std::fs::read_to_string(&p.config).map_err(|e| format!("{}: {e}", p.config.display()))?;
    let c = ler_config(&p.config)?;
    let a = montar_arvore(&c)?;
    let travas = super::jogo::travas(&a)?;
    let caminho_curados = p.config.with_file_name(format!("nos-curados-{}.json", nome_da_config(&p.config)));
    let curados = if caminho_curados.exists() {
        ler_curados(&a, &caminho_curados)?
    } else {
        gerar_curados(&a).iter().map(|id| achar_id(&a, id)).collect::<Result<_, _>>()?
    };
    let nome = nome_da_config(&p.config);

    // famílias medidas aqui e base das outras
    // os cenários contra perfil declarado não medem nada: usam o R final da mesa
    let nomes_medidos: Vec<String> = match (representantes(&c.formato), c.cenario()) {
        (_, true) => Vec::new(),
        (Some(l), false) => l.iter().map(|(f, _)| f.to_string()).collect(),
        (None, false) => familias_da_arvore(&a),
    };
    let mut base = BTreeMap::new();
    // num cenário, a rodada do R final da mesa (a primeira pasta da base é o final/ da mesa)
    let mut rodadas_mesa = std::collections::BTreeSet::new();
    for fam in familias_da_arvore(&a) {
        if nomes_medidos.contains(&fam) {
            continue;
        }
        if let Some((k, c)) = p.base.iter().map(|d| d.join(format!("{fam}.json"))).enumerate().find(|(_, c)| c.exists()) {
            let f = ler_fatores(&c)?;
            if k == 0 {
                rodadas_mesa.insert(f.rodada);
            }
            base.insert(fam.clone(), f);
        }
    }
    let rodada_base = match (c.cenario(), rodadas_mesa.len()) {
        (false, _) | (true, 0) => None,
        (true, 1) => rodadas_mesa.into_iter().next().flatten(),
        (true, _) => return Err(format!("o R final da mesa mistura rodadas ({rodadas_mesa:?}) em {}", p.base[0].display())),
    };
    // o conjunto de flops entra no hash da config: a mesma config com outro conjunto mede outro R, e o
    // app distingue as tabelas pelo hash (`premissas.versaoSolver`, "...; config <hash>")
    let impressao = super::flops::impressao_conjunto(&p.flops);
    let mut chave = texto.into_bytes();
    chave.extend_from_slice(format!("\nflops {impressao}").as_bytes());
    let ctx = Contexto {
        p,
        hash_config: format!("{:016x}", fnv1a64(&chave)),
        conjunto_flops: format!("{} flops ({}, impressão {impressao})", p.flops.len(), p.nome_flops),
        nome: nome.clone(),
        a,
        hu,
        tres,
        curados,
        travas,
        rodada_base,
    };
    let a = &ctx.a;
    let mut res = ResultadoLaco::default();

    let (r0, origem0) = montar_r(a, &BTreeMap::new(), &nomes_medidos, &base, p.m_multiway, "")?;
    let (mut sol, cam) = ctx.solucao("r0", 0, &r0, &origem0, false, log, &mut res)?;
    res.solucoes.push(cam.clone());
    res.final_ = cam;
    let mut spots_ant: Option<BTreeMap<String, SpotFamilia>> = None;
    let mut fatores: Vec<BTreeMap<String, FatoresFamilia>> = Vec::new();
    let mut pasta_r_final: Option<PathBuf> = None;
    for n in 1..=p.ate_rodada {
        let spots = ctx.spots(&sol.estrategia(), spots_ant.as_ref(), log)?;
        gravar_json(&p.pasta_saida.join(format!("{nome}-r{}-spots.json", n - 1)), &spots)?;
        log(&format!("rodada {n}: realização de {} famílias em {} flops", spots.len(), p.flops.len()));
        let f = ctx.medir_rodada(n, &spots, log, &mut res)?;
        let (r, origem) = montar_r(a, &f, &nomes_medidos, &base, p.m_multiway, &format!("r{n}"))?;
        let (mut nova, cam) = ctx.solucao(&format!("r{n}"), n, &r, &origem, false, log, &mut res)?;
        // EV de cada ação nos nós curados, na solução nova, para separar as mãos indiferentes
        let j = JogoPreflop::novo(a, ctx.hu, ctx.tres, &r)?;
        let e_nova = nova.estrategia();
        let evs: BTreeMap<usize, Vec<Vec<f64>>> = ctx.curados.iter().map(|&i| (i, ev_por_acao(&j, &e_nova, i))).collect();
        let m = mudanca_com_ev(a, &sol.estrategia(), &e_nova, &ctx.curados, &evs);
        // a mudança como volta do JSON: o serde_json (sem float_roundtrip) não devolve todo f64 no
        // último bit, e a comparação com a gravada regravaria a solução numa retomada sem nada a
        // resolver (com o motor de 26/12/2026, o teste `retoma` pegou isso)
        let m: Mudanca = serde_json::from_str(&serde_json::to_string(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        // o alarme de conservação: com o R desta rodada o jogo não pode criar (nem destruir) valor;
        // o aviso já saiu em `solucao`
        let ok = convergiu_com_alarme(&m, nova.excesso_realizacao_bb100, p.max_excesso_bb100);
        log(&format!(
            "rodada {n}: maior média por nó {:.4} ({}), maior mudança das mãos não indiferentes {:.4} ({} {}); maior por classe {:.4} ({} {}), do range {:.4} ({}): {}",
            m.max_media_no,
            m.no_pior_media,
            m.max_classe_decidida,
            m.no_pior_decidida,
            m.classe_pior_decidida,
            m.max_classe,
            m.no_pior,
            m.classe_pior,
            m.max_range,
            m.no_pior_range,
            if ok { "convergiu" } else { "não convergiu" }
        ));
        if nova.mudanca.as_ref() != Some(&m) || nova.convergiu != Some(ok) {
            nova.mudanca = Some(m);
            nova.convergiu = Some(ok);
            gravar_json(&cam, &nova)?;
            nova = ler_solucao(&cam)?;
        }
        res.solucoes.push(cam.clone());
        res.final_ = cam;
        fatores.push(f);
        pasta_r_final = Some(p.pasta_realizacao.join(format!("r{n}")));
        spots_ant = Some(spots);
        sol = nova;
        if ok {
            res.convergiu = true;
            break;
        }
    }
    let ultima = res.solucoes.len() as u32 - 1;
    if !res.convergiu && ultima < p.max_rodadas && !nomes_medidos.is_empty() {
        // os spots da próxima rodada, com a mesma regra de reaproveitamento do laço
        let spots = ctx.spots(&sol.estrategia(), spots_ant.as_ref(), log)?;
        gravar_json(&p.pasta_saida.join(format!("{nome}-r{ultima}-spots.json")), &spots)?;
        log(&format!("spots da rodada {} gravados: {nome}-r{ultima}-spots.json", ultima + 1));
    } else if !res.convergiu && p.ate_rodada > 0 {
        if fatores.len() >= 2 {
            // depois da última rodada sem convergir, R = média das duas últimas
            let (ult, pen) = (&fatores[fatores.len() - 1], &fatores[fatores.len() - 2]);
            let mut media = BTreeMap::new();
            for (fam, f) in ult {
                let mut g = f.clone();
                let o = &pen[fam];
                for k in 0..2 {
                    for h in 0..N {
                        g.r[k][h] = 0.5 * (f.r[k][h] + o.r[k][h]);
                    }
                }
                g.rho = match (f.rho, o.rho) {
                    (Some(x), Some(y)) => Some(0.5 * (x + y)),
                    _ => None,
                };
                g.avisos.push(format!("R = média das rodadas {} e {}", p.ate_rodada - 1, p.ate_rodada));
                media.insert(fam.clone(), g);
            }
            let rotulo = format!("média r{} e r{}", p.ate_rodada - 1, p.ate_rodada);
            let (r, origem) = montar_r(a, &media, &nomes_medidos, &base, p.m_multiway, &rotulo)?;
            let nome = format!("r{}-amortecida", p.ate_rodada);
            let (_, cam) = ctx.solucao(&nome, p.ate_rodada, &r, &origem, true, log, &mut res)?;
            res.avisos.push(format!("{} rodadas sem convergir: a solução final usa R = {rotulo}", p.ate_rodada));
            res.solucoes.push(cam.clone());
            res.final_ = cam;
            for (fam, f) in &media {
                gravar_json(&p.pasta_realizacao.join(&nome).join(format!("{fam}.json")), f)?;
            }
            pasta_r_final = Some(p.pasta_realizacao.join(&nome));
        } else {
            res.avisos.push(format!("{} rodada(s) sem convergir: a solução final é a da última", p.ate_rodada));
        }
    }
    // a solução final copiada byte a byte, e o R dela (o 9-max lê o R final do 6-max como base)
    copiar(&res.final_, &ctx.caminho_solucao("final"))?;
    if let Some(pasta) = pasta_r_final {
        // com a procedência: a config da mesa e a rodada da solução final (o app confere)
        let rodada_final = ler_solucao(&res.final_)?.rodada;
        for fam in &nomes_medidos {
            let mut f = ler_fatores(&pasta.join(format!("{fam}.json")))?;
            f.fonte = Some("solver".into());
            f.hash_config = Some(ctx.hash_config.clone());
            f.rodada = Some(rodada_final);
            gravar_json(&p.pasta_realizacao.join("final").join(format!("{fam}.json")), &f)?;
        }
    }
    for aviso in &res.avisos {
        log(&format!("aviso: {aviso}"));
    }
    Ok(res)
}
