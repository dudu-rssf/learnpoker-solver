//! Monta o jogo do postflop-solver a partir de uma situação e o resolve.

use crate::situacao::{fichas, Rua, Situacao, PRECISAO_MAX};
use postflop_solver::{
    card_from_str, flop_from_str, solve, ActionTree, BetSizeOptions, BoardState, CardConfig,
    PostFlopGame, Range, TreeConfig, NOT_DEALT,
};

pub const MAX_ITERACOES: u32 = 2000;
/// Acima disto a memória é alocada comprimida.
const LIMITE_MEMORIA: u64 = 6 << 30;

/// Monta o jogo na raiz, com a memória já alocada.
pub fn montar(s: &Situacao) -> Result<PostFlopGame, String> {
    let mut jogo = construir(s)?;
    let (memoria, _) = jogo.memory_usage();
    jogo.allocate_memory(memoria > LIMITE_MEMORIA);
    Ok(jogo)
}

/// Memória que o solve vai pedir, em bytes: a que o `montar` aloca (comprimida acima de 6 GB) e
/// a sem compressão. Não aloca nada.
pub fn estimar_memoria(s: &Situacao) -> Result<(u64, u64), String> {
    let (memoria, comprimida) = construir(s)?.memory_usage();
    Ok((if memoria > LIMITE_MEMORIA { comprimida } else { memoria }, memoria))
}

/// Monta a árvore e o jogo sem alocar a memória do solve.
fn construir(s: &Situacao) -> Result<PostFlopGame, String> {
    // board já validado por `ler_situacao`: 3 a 5 cartas de 2 caracteres
    let carta = |i: usize| s.board.get(2 * i..2 * i + 2).map_or(Ok(NOT_DEALT), card_from_str);
    let (turn, river) = (carta(3)?, carta(4)?);
    let flop = s.board.get(..6).ok_or_else(|| format!("board \"{}\" sem flop", s.board))?;
    let oop: Range = s.ranges.oop.parse()?;
    let ip: Range = s.ranges.ip.parse()?;
    let card_config = CardConfig { range: [oop, ip], flop: flop_from_str(flop)?, turn, river };

    let a = &s.arvore;
    let tree_config = TreeConfig {
        initial_state: match (turn, river) {
            (NOT_DEALT, _) => BoardState::Flop,
            (_, NOT_DEALT) => BoardState::Turn,
            _ => BoardState::River,
        },
        starting_pot: fichas(s.pote_bb)?,
        effective_stack: fichas(s.stack_bb)?,
        rake_rate: s.rake.taxa,
        rake_cap: f64::from(fichas(s.rake.teto_bb)?),
        flop_bet_sizes: tamanhos(&a.flop)?,
        turn_bet_sizes: tamanhos(&a.turn)?,
        river_bet_sizes: tamanhos(&a.river)?,
        turn_donk_sizes: None,
        river_donk_sizes: None,
        add_allin_threshold: a.limiar_allin,
        force_allin_threshold: a.forcar_allin,
        merging_threshold: a.fusao,
    };

    PostFlopGame::with_config(card_config, ActionTree::new(tree_config)?)
}

/// Tamanhos de OOP e IP numa rua.
fn tamanhos(rua: &Rua) -> Result<[BetSizeOptions; 2], String> {
    let ler = |apostas: &str, aumentos: &str| BetSizeOptions::try_from((apostas, aumentos));
    Ok([ler(&rua.oop.apostas, &rua.oop.aumentos)?, ler(&rua.ip.apostas, &rua.ip.aumentos)?])
}

/// Resolve até a precisão da situação e devolve a exploitability, em fichas.
pub fn resolver(jogo: &mut PostFlopGame, s: &Situacao) -> f32 {
    resolver_ate(jogo, s, MAX_ITERACOES)
}

/// Como `resolver`, com outro teto de iterações. O alvo nunca passa de `PRECISAO_MAX`.
pub fn resolver_ate(jogo: &mut PostFlopGame, s: &Situacao, max_iteracoes: u32) -> f32 {
    let alvo = s.precisao.min(PRECISAO_MAX) * f64::from(jogo.tree_config().starting_pot);
    solve(jogo, max_iteracoes, alvo as f32, false)
}

/// A exploitability em % do pote inicial (fichas sobre fichas); erro se passa de `PRECISAO_MAX`
/// ou não é um número: os EVs ali são ruído maior do que o filtro supõe.
pub fn conferir_precisao(exploitability: f32, pote_inicial: i32) -> Result<f64, String> {
    let pct = 100.0 * f64::from(exploitability) / f64::from(pote_inicial);
    let max = 100.0 * PRECISAO_MAX;
    if pct.is_nan() || pct > max {
        return Err(format!(
            "o solve parou com exploitability de {pct:.3}% do pote, acima do máximo de {max:.1}%; nada gravado"
        ));
    }
    Ok(pct)
}
