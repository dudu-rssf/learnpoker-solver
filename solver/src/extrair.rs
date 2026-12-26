//! EV e frequência de cada opção, mão a mão, num ponto de decisão de um jogo resolvido.

use crate::acoes::{ir_para, rotulo};
use postflop_solver::{card_to_string, hole_to_string, Card, Game, PostFlopGame, NOT_DEALT};

/// Uma opção da mão no ponto.
#[derive(Debug, Clone, PartialEq)]
pub struct OpcaoMao {
    pub rotulo: String,
    /// Em bb, em relação ao fold (fold vale 0), com rake.
    pub ev_bb: f64,
    /// Frequência com que o solver escolhe a opção com esta mão.
    pub freq: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MaoNoPonto {
    /// Carta mais alta primeiro (ex.: "AhKd").
    pub mao: String,
    /// Peso da mão no ponto / peso inicial, de 0 a 1.
    pub alcance: f64,
    /// Na ordem das ações do nó.
    pub opcoes: Vec<OpcaoMao>,
    /// Equity de showdown contra o range com que o adversário chega ao ponto (empate vale metade), de
    /// 0 a 1. Só num jogo que começa no river, em que ela é exata; antes do river, `None`.
    pub equity: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ponto {
    pub caminho: Vec<String>,
    /// 0 OOP, 1 IP.
    pub jogador: usize,
    /// Flop da carta mais alta para a mais baixa, depois turn e river (ex.: "KsQh7d4c2s").
    pub board: String,
    pub pote_inicio_rua_bb: f64,
    /// Total apostado por OOP e IP nesta rua até o ponto.
    pub aposta_rua_bb: [f64; 2],
    pub stack_inicio_rua_bb: [f64; 2],
    /// Quanto do range do adversário chega ao ponto, de 0 a 1: o produto das frequências das ações
    /// dele no caminho, pesado pelo range. A mão do jogador da vez não entra na conta.
    pub alcance_vilao: f64,
    /// Só as mãos que chegam ao ponto e não colidem com o board.
    pub maos: Vec<MaoNoPonto>,
}

fn bb(fichas: f64) -> f64 {
    fichas / 10.0
}

/// Vai até o fim do caminho e lê, para cada mão do jogador da vez, o EV e a frequência de cada
/// ação. Deixa o jogo no ponto.
///
/// EV de uma ação = fichas que o jogador espera levar do pote até o fim da mão menos as fichas
/// que ainda põe a partir deste ponto, com rake. Nessa conta o fold vale 0 e não há correção a
/// fazer: internamente o solver mede o resultado como o que o jogador leva menos metade do pote
/// inicial e tudo o que ele pôs na mão; `expected_values_detail` devolve o fold como 0 e soma às
/// outras ações metade do pote inicial mais o que o jogador já pôs até o ponto, o que deixa
/// cada ação na mesma âncora do fold (conferido contra a conta direta em `tests/extrair.rs`).
pub fn extrair(jogo: &mut PostFlopGame, caminho: &[String]) -> Result<Ponto, String> {
    if !jogo.is_solved() {
        return Err("o jogo ainda não foi resolvido".to_string());
    }
    ir_para(jogo, caminho)?;
    if jogo.is_terminal_node() || jogo.is_chance_node() {
        let onde = if jogo.is_terminal_node() { "a mão acabou" } else { "é a vez de uma carta" };
        return Err(format!("[{}] não é um ponto de decisão: {onde}", caminho.join(", ")));
    }

    let inicio_rua = fichas_no_inicio_da_rua(jogo);
    let apostado = jogo.total_bet_amount();
    let config = jogo.tree_config();
    let pote_inicio_rua_bb = bb(f64::from(config.starting_pot + 2 * inicio_rua));
    let stack_bb = bb(f64::from(config.effective_stack - inicio_rua));
    let aposta_rua_bb = apostado.map(|a| bb(f64::from(a - inicio_rua)));

    let board_cartas = jogo.current_board();
    let jogador = jogo.current_player();
    jogo.cache_normalized_weights();
    let evs = jogo.expected_values_detail(jogador);
    let estrategia = jogo.strategy();
    let rotulos: Vec<String> = jogo.available_actions().iter().map(rotulo).collect();

    let cartas = jogo.private_cards(jogador);
    let n = cartas.len();
    let pesos = jogo.weights(jogador);
    let iniciais = jogo.initial_weights(jogador);
    let normalizados = jogo.normalized_weights(jogador);
    // no jogo que começa no turn ou no flop o solver tira a média sobre as cartas que faltam
    let equity = (jogo.card_config().river != NOT_DEALT).then(|| jogo.equity(jogador));
    let no_board = |c: Card| board_cartas.contains(&c);

    let mut maos = Vec::new();
    for (i, &(c1, c2)) in cartas.iter().enumerate() {
        // sem peso normalizado a mão não chega ao ponto (ou não há mão do rival compatível)
        // e o solver não tem EV para ela
        if no_board(c1) || no_board(c2) || normalizados[i] == 0.0 {
            continue;
        }
        let opcoes = rotulos
            .iter()
            .enumerate()
            .map(|(a, r)| OpcaoMao {
                rotulo: r.clone(),
                ev_bb: bb(f64::from(evs[a * n + i])),
                freq: f64::from(estrategia[a * n + i]),
            })
            .collect();
        maos.push(MaoNoPonto {
            mao: hole_to_string((c1, c2))?,
            alcance: f64::from(pesos[i]) / f64::from(iniciais[i]),
            opcoes,
            equity: equity.as_ref().map(|e| f64::from(e[i])),
        });
    }

    // as duas somas só com as mãos que o board do ponto deixa: carta não é ação do adversário
    let vilao = jogador ^ 1;
    let (chega, inicial) = jogo
        .private_cards(vilao)
        .iter()
        .zip(jogo.weights(vilao).iter().zip(jogo.initial_weights(vilao)))
        .filter(|(&(c1, c2), _)| !no_board(c1) && !no_board(c2))
        .fold((0.0, 0.0), |(a, b), (_, (&w, &i))| (a + f64::from(w), b + f64::from(i)));

    Ok(Ponto {
        caminho: caminho.to_vec(),
        jogador,
        board: texto_do_board(&board_cartas)?,
        pote_inicio_rua_bb,
        aposta_rua_bb,
        stack_inicio_rua_bb: [stack_bb; 2],
        alcance_vilao: chega / inicial,
        maos,
    })
}

/// Fichas que cada jogador já tinha posto além do pote inicial quando a rua do ponto começou
/// (iguais para os dois: uma rua nova só abre depois de check, check ou de um call).
/// Refaz o caminho desde a raiz e volta ao mesmo ponto.
pub(crate) fn fichas_no_inicio_da_rua(jogo: &mut PostFlopGame) -> i32 {
    let historico = jogo.history().to_vec();
    jogo.back_to_root();
    let mut inicio = 0;
    for &jogada in &historico {
        let era_carta = jogo.is_chance_node();
        jogo.play(jogada);
        if era_carta {
            inicio = jogo.total_bet_amount()[0];
        }
    }
    inicio
}

/// O solver guarda o flop em ordem crescente; o texto vai da carta mais alta para a mais baixa.
fn texto_do_board(cartas: &[Card]) -> Result<String, String> {
    let mut flop = cartas[..3].to_vec();
    flop.sort_unstable_by(|a, b| b.cmp(a));
    flop.iter().chain(&cartas[3..]).map(|&c| card_to_string(c)).collect()
}
