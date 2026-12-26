//! Escolhe os pontos de decisão e as mãos que ensinam.

use crate::acoes::{ir_para, listar_nos};
use crate::extrair::{fichas_no_inicio_da_rua, MaoNoPonto, OpcaoMao, Ponto};
use postflop_solver::PostFlopGame;
use std::cmp::Ordering;
use std::collections::HashSet;

/// A melhor opção ganha da segunda por pelo menos isto, em bb.
pub const LIMIAR_GAP_BB: f64 = 0.5;
/// E por pelo menos esta fração do pote no ponto: na precisão padrão, o EV de uma mão indiferente
/// já saiu errado em cerca de 1,4% do pote.
pub const LIMIAR_GAP_POTE: f64 = 0.015;
/// O solver também escolhe a melhor opção com pelo menos esta frequência.
pub const FREQ_MIN_MELHOR: f64 = 0.6;
/// Fração mínima do peso inicial da mão que chega ao ponto.
pub const ALCANCE_MIN: f64 = 0.5;
pub const MAX_POR_PONTO: usize = 3;
/// Fração mínima do range do adversário que chega ao ponto. Numa linha que o equilíbrio quase não
/// faz, o range dele e os EVs são ruído, que mais precisão não resolve.
pub const FREQ_MIN_LINHA: f64 = 0.05;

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
/// depois as de maior gap que sobrarem. Nenhuma, se o adversário quase não leva o jogo até o ponto.
pub fn selecionar(p: &Ponto) -> Vec<MaoNoPonto> {
    if p.alcance_vilao.is_nan() || p.alcance_vilao < FREQ_MIN_LINHA {
        return Vec::new();
    }
    let pote = p.pote_inicio_rua_bb + p.aposta_rua_bb[0] + p.aposta_rua_bb[1];
    let gap_min = LIMIAR_GAP_BB.max(LIMIAR_GAP_POTE * pote);
    let mut validas: Vec<(&MaoNoPonto, &str, f64)> = p
        .maos
        .iter()
        .filter(|m| m.alcance >= ALCANCE_MIN)
        .filter_map(|m| {
            let (melhor, gap) = melhor_e_gap(m)?;
            (gap >= gap_min && melhor.freq >= FREQ_MIN_MELHOR).then_some((m, melhor.rotulo.as_str(), gap))
        })
        .collect();
    validas.sort_by(|a, b| match b.2.total_cmp(&a.2) {
        Ordering::Equal => a.0.mao.cmp(&b.0.mao),
        ordem => ordem,
    });

    let mut classes = HashSet::new();
    validas.retain(|(m, _, _)| classes.insert(classe(&m.mao)));

    let mut acoes: Vec<&str> = Vec::new();
    let (mut escolhidas, repetidas): (Vec<_>, Vec<_>) = validas.into_iter().partition(|&(_, acao, _)| {
        let nova = !acoes.contains(&acao);
        if nova {
            acoes.push(acao);
        }
        nova
    });
    escolhidas.extend(repetidas);
    escolhidas.into_iter().take(MAX_POR_PONTO).map(|(m, _, _)| m.clone()).collect()
}
