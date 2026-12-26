//! Ranges dos dois jogadores num ponto de um jogo resolvido: a entrada de uma situação da rua seguinte.

use crate::acoes::ir_para;
use postflop_solver::{hole_to_string, Game, PostFlopGame, Range};

/// Algarismos significativos dos pesos gravados. Os pesos de cada jogador são divididos pelo maior
/// deles antes de gravar: multiplicar o range inteiro de um jogador por uma constante não muda o jogo,
/// e assim uma linha de alcance baixo não perde os combos pequenos no arredondamento.
const ALGARISMOS: i32 = 6;

#[derive(Debug, Clone, PartialEq)]
pub struct RangesNoPonto {
    /// Por jogador (0 OOP, 1 IP), as mãos que chegam ao ponto, na ordem das mãos do solver: peso
    /// inicial vezes a frequência de cada ação do jogador no caminho, dividido pelo maior desses pesos
    /// do jogador (o maior vira 1), com 6 algarismos significativos. Mãos com carta do board ficam de fora.
    pub pesos: [Vec<(String, f64)>; 2],
    /// Por jogador, quanto do range chega ao ponto: soma dos pesos no ponto sobre a soma na raiz, as
    /// duas só com as mãos que o board do ponto deixa, antes de normalizar e arredondar.
    pub alcance: [f64; 2],
    /// Os mesmos pesos no formato de range que uma situação aceita ("AhKh:0.532,QQ").
    pub textos: [String; 2],
    /// Total posto por OOP e IP na rua do ponto, em bb.
    pub apostas_bb: [f64; 2],
    /// Pote no ponto, com as apostas da rua, em bb.
    pub pote_bb: f64,
    /// Stack de cada um no ponto, em bb.
    pub stack_bb: [f64; 2],
}

fn significativos(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let escala = 10f64.powi(ALGARISMOS - 1 - x.log10().floor() as i32);
    (x * escala).round() / escala
}

/// Vai até o fim do caminho e lê o peso com que cada mão de cada jogador chega lá. O caminho pode
/// terminar num nó de decisão ou de carta, mas não depois do fim da mão. Deixa o jogo no ponto.
pub fn ranges_no_ponto(jogo: &mut PostFlopGame, caminho: &[String]) -> Result<RangesNoPonto, String> {
    if !jogo.is_solved() {
        return Err("o jogo ainda não foi resolvido".to_string());
    }
    ir_para(jogo, caminho)?;
    if jogo.is_terminal_node() {
        return Err(format!("[{}] não serve de ponto: a mão acabou", caminho.join(", ")));
    }
    let morto = jogo.current_board().iter().fold(0u64, |m, &c| m | (1 << c));
    let mut pesos: [Vec<(String, f64)>; 2] = [Vec::new(), Vec::new()];
    let mut textos = [String::new(), String::new()];
    let mut alcance = [0.0; 2];
    for jogador in 0..2 {
        let maos = jogo.private_cards(jogador).to_vec();
        let w = jogo.weights(jogador).to_vec();
        let iniciais = jogo.initial_weights(jogador).to_vec();
        let livre = |&(c1, c2): &(u8, u8)| morto & ((1u64 << c1) | (1u64 << c2)) == 0;
        let soma_ponto: f64 = maos.iter().zip(&w).filter(|(m, _)| livre(m)).map(|(_, &x)| f64::from(x)).sum();
        let soma_raiz: f64 = maos.iter().zip(&iniciais).filter(|(m, _)| livre(m)).map(|(_, &x)| f64::from(x)).sum();
        alcance[jogador] = soma_ponto / soma_raiz;
        let maior = maos.iter().zip(&w).filter(|(m, _)| livre(m)).map(|(_, &x)| f64::from(x)).fold(0.0, f64::max);
        let (mut cartas, mut valores) = (Vec::new(), Vec::new());
        for (m, &peso) in maos.iter().zip(&w) {
            if !livre(m) || peso <= 0.0 {
                continue;
            }
            let peso = significativos(f64::from(peso) / maior);
            pesos[jogador].push((hole_to_string(*m)?, peso));
            cartas.push(*m);
            valores.push(peso as f32);
        }
        if cartas.is_empty() {
            return Err(format!("[{}]: o range do {} chega vazio", caminho.join(", "), ["OOP", "IP"][jogador]));
        }
        textos[jogador] = Range::from_hands_weights(&cartas, &valores)?.to_string();
    }
    let inicio = crate::extrair::fichas_no_inicio_da_rua(jogo);
    let (pote_inicial, stack_inicial) = (jogo.tree_config().starting_pot, jogo.tree_config().effective_stack);
    let apostado = jogo.total_bet_amount();
    let bb = |fichas: i32| f64::from(fichas) / 10.0;
    Ok(RangesNoPonto {
        pesos,
        alcance,
        textos,
        apostas_bb: apostado.map(|a| bb(a - inicio)),
        pote_bb: bb(pote_inicial + apostado[0] + apostado[1]),
        stack_bb: apostado.map(|a| bb(stack_inicial - a)),
    })
}
