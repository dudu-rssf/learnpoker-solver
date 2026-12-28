//! Escolhe os pontos de decisão e as mãos que ensinam.

use crate::acoes::{ir_para, listar_nos};
use crate::extrair::{fichas_no_inicio_da_rua, MaoNoPonto, OpcaoMao, Ponto};
use postflop_solver::PostFlopGame;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

/// A melhor opção ganha da segunda por pelo menos isto, em bb.
pub const LIMIAR_GAP_BB: f64 = 0.5;
/// E por pelo menos esta fração do pote no ponto: na precisão padrão, o EV de uma mão indiferente
/// já saiu errado em cerca de 1,4% do pote.
pub const LIMIAR_GAP_POTE: f64 = 0.015;
/// O solver também escolhe a melhor opção com pelo menos esta frequência.
pub const FREQ_MIN_MELHOR: f64 = 0.6;
/// Fração mínima do peso inicial da mão que chega ao ponto.
pub const ALCANCE_MIN: f64 = 0.5;
/// Mãos por ponto (por tipo de mão no river) no padrão do `gerar`: o das trilhas dos níveis.
pub const MAX_POR_PONTO: usize = 3;
/// Fração mínima do range do adversário que chega ao ponto. Numa linha que o equilíbrio quase não
/// faz, o range dele e os EVs são ruído, que mais precisão não resolve.
pub const FREQ_MIN_LINHA: f64 = 0.05;

/// Tipo da mão num ponto de river, pela equity de showdown contra o range com que o adversário chega
/// ao ponto (exata no river). É o que as trilhas de river escolhem (`maos` no item da trilha), para o
/// texto da família valer para toda mão do puzzle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TipoMao {
    /// Diante de uma aposta: ganha dos blefes e perde do valor (equity em `BLUFF_CATCHER`), e a
    /// melhor opção é pagar ou largar, não aumentar.
    BluffCatcher,
    /// Sem aposta para pagar: provavelmente na frente, mas não das melhores (equity em `VALOR_FINO`),
    /// e a melhor opção é o check ou uma aposta menor que a maior do nó. A mão cuja melhor opção é o
    /// maior tamanho é forte o bastante para cobrar caro, o contrário do que o texto da família ensina.
    ValorFino,
    /// Sem aposta para pagar: quase nunca ganha no showdown (equity abaixo de `SEM_SHOWDOWN_MAX`);
    /// só ganha o pote apostando.
    SemShowdown,
}

impl TipoMao {
    pub fn nome(self) -> &'static str {
        match self {
            TipoMao::BluffCatcher => "bluff-catcher",
            TipoMao::ValorFino => "valor-fino",
            TipoMao::SemShowdown => "sem-showdown",
        }
    }
}

/// Abaixo disto a mão não tem showdown. Nos rivers medidos em 25/12/2026 (river-kh7d2c5s3h, 1000
/// iterações) a equity do BTN depois do check vai de 0 a 0,1 no ar e começa em 0,3 nos pares.
pub const SEM_SHOWDOWN_MAX: f64 = 0.15;
/// Bluff-catcher: acima do "sem showdown" e abaixo de 0,5. Contra uma aposta de valor e blefe, a
/// equity de quem só ganha dos blefes é a fração de blefes da linha (perto de 20% a 40% nos tamanhos
/// da árvore); de 0,5 para cima a mão já ganha de boa parte do valor.
pub const BLUFF_CATCHER: (f64, f64) = (SEM_SHOWDOWN_MAX, 0.5);
/// Valor fino: na frente do range dele (equity de 0,5 ou mais), mas perdendo para pelo menos um
/// décimo dele (abaixo de 0,9). A equity sozinha não basta: perto do teto ficam mãos como dois pares
/// que querem a overbet, por isso `tipo_da_mao` também olha a melhor opção. Baixar o teto não
/// resolveria: em river-kh7d2c5stc o 7h5h de overbet tem 0,898, e o KsJc de aposta pequena, 0,869.
pub const VALOR_FINO: (f64, f64) = (0.5, 0.9);

/// O tipo da mão no ponto, ou nenhum (antes do river, ou mão fora das três faixas).
pub fn tipo_da_mao(p: &Ponto, m: &MaoNoPonto) -> Option<TipoMao> {
    let equity = m.equity?;
    let dentro = |(min, max): (f64, f64)| (min..max).contains(&equity);
    let enfrenta_aposta = p.aposta_rua_bb[1 - p.jogador] > p.aposta_rua_bb[p.jogador];
    if enfrenta_aposta {
        let (melhor, _) = melhor_e_gap(m)?;
        let paga_ou_larga = melhor.rotulo == "call" || melhor.rotulo == "fold";
        return (paga_ou_larga && dentro(BLUFF_CATCHER)).then_some(TipoMao::BluffCatcher);
    }
    if equity < SEM_SHOWDOWN_MAX {
        return Some(TipoMao::SemShowdown);
    }
    if !dentro(VALOR_FINO) {
        return None;
    }
    let (melhor, _) = melhor_e_gap(m)?;
    let maior = m.opcoes.iter().filter_map(|o| tamanho_da_aposta(&o.rotulo)).fold(f64::NEG_INFINITY, f64::max);
    let fina = melhor.rotulo == "check" || tamanho_da_aposta(&melhor.rotulo).is_some_and(|t| t < maior);
    fina.then_some(TipoMao::ValorFino)
}

/// O tamanho em bb de uma aposta pelo rótulo ("bet 9.0" → 9,0; "allin 86.6" → 86,6), ou nenhum.
fn tamanho_da_aposta(rotulo: &str) -> Option<f64> {
    match rotulo.split_once(' ') {
        Some(("bet" | "raise" | "allin", valor)) => valor.parse().ok(),
        _ => None,
    }
}

/// Recusa o caminho que não leva a uma decisão ou em que o jogador da vez já apostou na rua
/// (o app supõe que o call é a aposta inteira do vilão). Deixa o jogo na raiz.
pub fn conferir_ponto(jogo: &mut PostFlopGame, caminho: &[String]) -> Result<(), String> {
    let erro = |motivo: &str| format!("ponto [{}]: {motivo}", caminho.join(", "));
    let resultado = ir_para(jogo, caminho).map_err(|e| erro(&e)).and_then(|()| {
        if jogo.is_terminal_node() || jogo.is_chance_node() {
            return Err(erro("não é um ponto de decisão"));
        }
        let jogador = jogo.current_player();
        if jogo.total_bet_amount()[jogador] > fichas_no_inicio_da_rua(jogo) {
            return Err(erro("o jogador da vez já tem aposta na rua"));
        }
        Ok(())
    });
    jogo.back_to_root();
    resultado
}

/// Nós da rua inicial, com até 2 ações, em que o jogador da vez não tem aposta na rua.
pub fn pontos_padrao(jogo: &mut PostFlopGame) -> Vec<Vec<String>> {
    let mut nos = listar_nos(jogo, 2);
    nos.retain(|caminho| conferir_ponto(jogo, caminho).is_ok());
    nos
}

/// A melhor opção por EV e quanto ela ganha da segunda.
fn melhor_e_gap(m: &MaoNoPonto) -> Option<(&OpcaoMao, f64)> {
    let mut opcoes: Vec<&OpcaoMao> = m.opcoes.iter().collect();
    opcoes.sort_by(|a, b| b.ev_bb.total_cmp(&a.ev_bb));
    match opcoes[..] {
        [melhor, segunda, ..] => Some((melhor, melhor.ev_bb - segunda.ev_bb)),
        _ => None,
    }
}

/// Classe da mão ("KsKd" → "KK", "AhKh" → "AKs", "AhKd" → "AKo").
fn classe(mao: &str) -> String {
    let c: Vec<char> = mao.chars().collect();
    let tipo = if c[0] == c[2] { "" } else if c[1] == c[3] { "s" } else { "o" };
    format!("{}{}{tipo}", c[0], c[2])
}

/// Até `MAX_POR_PONTO` mãos com uma resposta clara, uma por classe (a de maior gap): primeiro uma para cada melhor ação diferente,
/// depois as de maior gap que sobrarem. Duas mãos com a mesma melhor ação e os mesmos EVs (a 0,1 bb, como
/// são gravados) dariam o mesmo puzzle: fica só a primeira. No river a conta é feita para cada tipo de mão
/// (`tipo_da_mao`), com até `MAX_POR_PONTO` de cada, para cada trilha de river ter as mãos do seu tipo.
/// Nenhuma, se o adversário quase não leva o jogo até o ponto.
pub fn selecionar(p: &Ponto) -> Vec<MaoNoPonto> {
    selecionar_ate(p, MAX_POR_PONTO).into_iter().map(|(m, _)| m).collect()
}

/// Como `selecionar`, com até `max` mãos por grupo, cada uma com a ordem (de 1 em diante) em que foi
/// escolhida no grupo dela. A escolha com um `max` maior começa pelas mesmas mãos: as de ordem até 3 são
/// as de `selecionar`, e o conversor do app corta por ela (trilha dos níveis com 3, treino com mais).
pub fn selecionar_ate(p: &Ponto, max: usize) -> Vec<(MaoNoPonto, usize)> {
    if p.alcance_vilao.is_nan() || p.alcance_vilao < FREQ_MIN_LINHA {
        return Vec::new();
    }
    let pote = p.pote_inicio_rua_bb + p.aposta_rua_bb[0] + p.aposta_rua_bb[1];
    let gap_min = LIMIAR_GAP_BB.max(LIMIAR_GAP_POTE * pote);
    let mut grupos: BTreeMap<Option<TipoMao>, Vec<(&MaoNoPonto, &str, f64)>> = BTreeMap::new();
    for m in p.maos.iter().filter(|m| m.alcance >= ALCANCE_MIN) {
        let Some((melhor, gap)) = melhor_e_gap(m) else { continue };
        if gap >= gap_min && melhor.freq >= FREQ_MIN_MELHOR {
            grupos.entry(tipo_da_mao(p, m)).or_default().push((m, melhor.rotulo.as_str(), gap));
        }
    }
    grupos.into_values().flat_map(|g| escolher(g, max)).collect()
}

/// A escolha dentro de um grupo de mãos válidas.
fn escolher(mut validas: Vec<(&MaoNoPonto, &str, f64)>, max: usize) -> Vec<(MaoNoPonto, usize)> {
    validas.sort_by(|a, b| match b.2.total_cmp(&a.2) {
        Ordering::Equal => a.0.mao.cmp(&b.0.mao),
        ordem => ordem,
    });

    let mut classes = HashSet::new();
    validas.retain(|(m, _, _)| classes.insert(classe(&m.mao)));
    let mut decisoes = HashSet::new();
    validas.retain(|(m, acao, _)| {
        let evs: Vec<(String, i64)> =
            m.opcoes.iter().map(|o| (o.rotulo.clone(), (o.ev_bb * 10.0).round() as i64)).collect();
        decisoes.insert((acao.to_string(), evs))
    });

    let mut acoes: Vec<&str> = Vec::new();
    let (mut escolhidas, repetidas): (Vec<_>, Vec<_>) = validas.into_iter().partition(|&(_, acao, _)| {
        let nova = !acoes.contains(&acao);
        if nova {
            acoes.push(acao);
        }
        nova
    });
    escolhidas.extend(repetidas);
    escolhidas.into_iter().take(max).enumerate().map(|(i, (m, _, _))| (m.clone(), i + 1)).collect()
}
