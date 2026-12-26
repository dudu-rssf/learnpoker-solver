//! Rótulos de ação e navegação pela árvore por caminhos de texto.

use postflop_solver::{card_from_str, card_to_string, Action, Card, PostFlopGame};

/// Nome da ação; o valor é o total apostado pelo jogador na rua, em bb.
pub fn rotulo(acao: &Action) -> String {
    let bb = |fichas: i32| f64::from(fichas) / 10.0;
    match *acao {
        Action::None => "none".to_string(),
        Action::Fold => "fold".to_string(),
        Action::Check => "check".to_string(),
        Action::Call => "call".to_string(),
        Action::Bet(x) => format!("bet {:.1}", bb(x)),
        Action::Raise(x) => format!("raise {:.1}", bb(x)),
        Action::AllIn(x) => format!("allin {:.1}", bb(x)),
        Action::Chance(carta) => nome_da_carta(carta),
    }
}

fn nome_da_carta(carta: Card) -> String {
    card_to_string(carta).expect("o solver só dá cartas de 0 a 51")
}

/// Vai da raiz até o fim do caminho: cada token é o rótulo de uma ação ou,
/// num nó de chance, a carta que sai.
pub fn ir_para(jogo: &mut PostFlopGame, caminho: &[String]) -> Result<(), String> {
    jogo.back_to_root();
    for token in caminho {
        let (jogada, opcoes) = if jogo.is_chance_node() {
            let possiveis = jogo.possible_cards();
            let pode = |c: &Card| possiveis & (1 << c) != 0;
            let jogada = card_from_str(token).ok().filter(pode).map(usize::from);
            (jogada, (0..52).filter(pode).map(nome_da_carta).collect::<Vec<_>>())
        } else {
            // num nó terminal a lista vem vazia
            let opcoes: Vec<String> = jogo.available_actions().iter().map(rotulo).collect();
            (opcoes.iter().position(|o| o == token), opcoes)
        };
        let Some(jogada) = jogada else {
            let opcoes = if opcoes.is_empty() { "nenhuma, a mão acabou".to_string() } else { opcoes.join(", ") };
            return Err(format!("\"{token}\" não está disponível; opções: {opcoes}"));
        };
        jogo.play(jogada);
    }
    Ok(())
}

/// Caminhos dos nós de decisão da rua inicial com até `prof_max` ações, a raiz primeiro.
/// Deixa o jogo na raiz.
pub fn listar_nos(jogo: &mut PostFlopGame, prof_max: usize) -> Vec<Vec<String>> {
    jogo.back_to_root();
    let mut nos = Vec::new();
    visitar(jogo, prof_max, &mut Vec::new(), &mut nos);
    jogo.back_to_root();
    nos
}

/// Busca em profundidade a partir do nó atual, que é de decisão.
fn visitar(jogo: &mut PostFlopGame, prof_max: usize, caminho: &mut Vec<String>, nos: &mut Vec<Vec<String>>) {
    nos.push(caminho.clone());
    if caminho.len() == prof_max {
        return;
    }
    let historico = jogo.history().to_vec();
    for (i, acao) in jogo.available_actions().iter().enumerate() {
        jogo.apply_history(&historico);
        jogo.play(i);
        // nó de chance é o fim da rua inicial
        if !jogo.is_terminal_node() && !jogo.is_chance_node() {
            caminho.push(rotulo(acao));
            visitar(jogo, prof_max, caminho, nos);
            caminho.pop();
        }
    }
}
