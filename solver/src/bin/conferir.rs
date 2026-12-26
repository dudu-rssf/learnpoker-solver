//! Confere o solver em jogos de resposta conhecida (teoria de river polarizado contra bluff-catcher).
//! River, pote P, stack = P, IP só pode apostar o pote (all-in), OOP só dá check.
//! IP: metade nuts (KK, set), metade ar (65s); OOP: só bluff-catcher (QQ, set menor que KK, ganha do ar).
//! Equilíbrio sem rake: IP aposta todo nuts e blefa até a proporção 1 blefe : 2 valor;
//! OOP paga com frequência P/(P+B) = 50%; EV do OOP = (fração de ar que dá check) * P = 0,25 P.
use postflop_solver::*;

fn jogo(rake_rate: f64, rake_cap: f64) -> PostFlopGame {
    let card_config = CardConfig {
        range: ["QQ".parse().unwrap(), "KK,65s:0.75".parse().unwrap()],
        flop: flop_from_str("KsQh7d").unwrap(),
        turn: card_from_str("4c").unwrap(),
        river: card_from_str("2s").unwrap(),
    };
    let nada = BetSizeOptions::try_from(("", "")).unwrap();
    let pote = BetSizeOptions::try_from(("100%", "")).unwrap();
    let tree_config = TreeConfig {
        initial_state: BoardState::River,
        starting_pot: 1000,
        effective_stack: 1000,
        rake_rate,
        rake_cap,
        flop_bet_sizes: [nada.clone(), nada.clone()],
        turn_bet_sizes: [nada.clone(), nada.clone()],
        river_bet_sizes: [nada.clone(), pote],
        turn_donk_sizes: None,
        river_donk_sizes: None,
        add_allin_threshold: 0.0,
        force_allin_threshold: 0.0,
        merging_threshold: 0.0,
    };
    let mut game = PostFlopGame::with_config(card_config, ActionTree::new(tree_config).unwrap()).unwrap();
    game.allocate_memory(false);
    solve(&mut game, 10000, 0.01, false);
    game
}

fn media_ponderada(valores: &[f32], pesos: &[f32]) -> f32 {
    valores.iter().zip(pesos).map(|(v, w)| v * w).sum::<f32>() / pesos.iter().sum::<f32>()
}

fn main() {
    let mut falhas = 0;
    let mut confere = |nome: &str, obtido: f32, esperado: f32, tol: f32| {
        let ok = (obtido - esperado).abs() <= tol;
        if !ok { falhas += 1; }
        println!("{} {}: obtido {:.4}, esperado {:.4} (tolerância {})", if ok { "OK  " } else { "FALHA" }, nome, obtido, esperado, tol);
    };

    // 1) sem rake
    let mut g = jogo(0.0, 0.0);
    g.cache_normalized_weights();
    let ev_oop = media_ponderada(&g.expected_values(0), g.normalized_weights(0));
    confere("EV do OOP na raiz / pote", ev_oop / 1000.0, 0.25, 0.005);
    g.play(0); // OOP check
    g.cache_normalized_weights();
    let maos = holes_to_strings(g.private_cards(1)).unwrap();
    let n = maos.len();
    let est = g.strategy(); // ações do IP: [Check, AllIn]
    let w = g.normalized_weights(1).to_vec();
    let (mut aposta_kk, mut peso_kk, mut aposta_65, mut peso_65) = (0.0, 0.0, 0.0, 0.0);
    for h in 0..n {
        let aposta = est[n + h] * w[h];
        if maos[h].starts_with('K') { aposta_kk += aposta; peso_kk += w[h]; } else { aposta_65 += aposta; peso_65 += w[h]; }
    }
    confere("IP aposta com KK (fração)", aposta_kk / peso_kk, 1.0, 0.01);
    confere("IP blefa com 65s (fração)", aposta_65 / peso_65, 0.5, 0.02);
    confere("blefes / apostas do IP", aposta_65 / (aposta_kk + aposta_65), 1.0 / 3.0, 0.01);
    g.play(1); // IP all-in
    g.cache_normalized_weights();
    let est = g.strategy(); // ações do OOP: [Fold, Call]
    let n0 = g.private_cards(0).len();
    let paga = media_ponderada(&est[n0..2 * n0], g.normalized_weights(0));
    confere("OOP paga o all-in (frequência)", paga, 0.5, 0.02);

    // 2) com rake de 5% sem teto. Pela evaluation.rs da biblioteca, o rake sai de todo pote ganho,
    //    com ou sem showdown. Indiferença do blefe do IP: f*950 = (1-f)*1000 -> OOP larga f = 1000/1950 e paga 950/1950.
    //    Indiferença do OOP: q*1850 = (1-q)*1000 -> blefes/apostas q = 1000/2850.
    //    Com valor (KK) e ar (65s) de mesmo peso, o IP blefa com q/(1-q) do ar; o resto do ar dá check
    //    e perde para o QQ no showdown: EV do OOP = 0,5*(1 - q/(1-q)) * 950 / 1000 do pote.
    let mut g2 = jogo(0.05, 1.0e9);
    g2.cache_normalized_weights();
    let ev_oop_rake = media_ponderada(&g2.expected_values(0), g2.normalized_weights(0));
    let q = 1000.0f32 / 2850.0;
    confere("com rake: EV do OOP / pote", ev_oop_rake / 1000.0, 0.5 * (1.0 - q / (1.0 - q)) * 0.95, 0.005);
    g2.play(0);
    g2.cache_normalized_weights();
    let maos = holes_to_strings(g2.private_cards(1)).unwrap();
    let n = maos.len();
    let est = g2.strategy();
    let w = g2.normalized_weights(1).to_vec();
    let (mut a_kk, mut a_65, mut p_65) = (0.0, 0.0, 0.0);
    for h in 0..n {
        let a = est[n + h] * w[h];
        if maos[h].starts_with('K') { a_kk += a; } else { a_65 += a; p_65 += w[h]; }
    }
    confere("com rake: IP blefa com 65s (fração)", a_65 / p_65, q / (1.0 - q), 0.02);
    confere("com rake: blefes / apostas do IP", a_65 / (a_kk + a_65), q, 0.01);
    g2.play(1);
    g2.cache_normalized_weights();
    let est = g2.strategy();
    let n0 = g2.private_cards(0).len();
    confere("com rake: OOP paga o all-in (frequência)", media_ponderada(&est[n0..2 * n0], g2.normalized_weights(0)), 950.0 / 1950.0, 0.02);

    println!("\n{}", if falhas == 0 { "TUDO CONFERE".to_string() } else { format!("{} FALHA(S)", falhas) });
    std::process::exit(if falhas == 0 { 0 } else { 1 });
}
