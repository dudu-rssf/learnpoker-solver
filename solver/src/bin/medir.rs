//! Mede tempo, memória e precisão do postflop-solver em situações típicas dos puzzles.
//! Premissas do desenho: cash 100bb, sem ante, rake 5% com teto de 3bb; apostas 33/75/125% e all-in.
//! Unidade: 1 ficha = 0,1 bb.
//! `medir --estimar <situacao.json>...` só estima a memória de cada situação (valida o arquivo, monta a
//! árvore e não aloca nada) e sai com erro se alguma pede mais que `LIMITE_SITUACAO_GB`.
use postflop_solver::*;
use solver_learnpoker::jogo::estimar_memoria;
use solver_learnpoker::situacao::ler_situacao;
use std::path::Path;
use std::time::Instant;

/// Teto de memória por situação da biblioteca de puzzles.
const LIMITE_SITUACAO_GB: f64 = 4.0;

/// Estima as situações dadas; devolve se todas cabem no teto.
fn estimar_situacoes(arquivos: &[String]) -> bool {
    let gb = |x: u64| x as f64 / 1024f64.powi(3);
    let mut cabem = true;
    for arquivo in arquivos {
        match ler_situacao(Path::new(arquivo)).and_then(|s| Ok((estimar_memoria(&s)?, s))) {
            Ok(((alocada, sem_compressao), s)) => {
                let acima = gb(alocada) > LIMITE_SITUACAO_GB;
                cabem &= !acima;
                println!(
                    "{}: {:.2} GB (sem compressão {:.2} GB){}",
                    s.id,
                    gb(alocada),
                    gb(sem_compressao),
                    if acima { format!(" ACIMA DE {LIMITE_SITUACAO_GB} GB") } else { String::new() }
                );
            }
            Err(e) => {
                cabem = false;
                println!("{arquivo}: erro: {e}");
            }
        }
    }
    cabem
}

struct Caso {
    nome: &'static str,
    oop: &'static str,
    ip: &'static str,
    flop: &'static str,
    turn: &'static str,
    pote: i32,
    stack: i32,
}

fn main() {
    let situacoes: Vec<String> = std::env::args().skip(1).filter(|a| a.ends_with(".json")).collect();
    if !situacoes.is_empty() {
        if !std::env::args().any(|a| a == "--estimar") {
            eprintln!("medir: situações só com --estimar (o solve delas é o do gerar)");
            std::process::exit(2);
        }
        std::process::exit(if estimar_situacoes(&situacoes) { 0 } else { 1 });
    }
    // Ranges provisórias, só para medir (as de verdade saem do nosso solver de pré-flop).
    let bb_defesa = "99-22,AQs-A2s,AJo-A2o,KJs-K2s,KJo-K8o,QJs-Q4s,QJo-Q9o,JTs-J6s,JTo-J9o,T9s-T6s,T9o,98s-95s,98o,87s-85s,87o,76s-74s,76o,65s-63s,65o,54s-52s,43s";
    let btn_open = "22+,A2s+,A2o+,K2s+,K8o+,Q5s+,Q9o+,J7s+,J9o+,T7s+,T9o,96s+,98o,85s+,87o,75s+,64s+,54s";
    let btn_3bet = "TT+,AQs+,AKo,A5s-A4s,KQs,76s,65s";
    let sb_defesa_3bet = "JJ-99,AQs-AJs,AQo,KJs+,QJs,JTs,T9s,98s,A5s";
    let casos = [
        Caso { nome: "flop, pote simples BTN x BB, board seco", oop: bb_defesa, ip: btn_open, flop: "Kh7d2c", turn: "", pote: 55, stack: 975 },
        Caso { nome: "flop, pote simples BTN x BB, board conectado", oop: bb_defesa, ip: btn_open, flop: "9h8h6c", turn: "", pote: 55, stack: 975 },
        Caso { nome: "flop, pote 3-betado SB x BTN", oop: sb_defesa_3bet, ip: btn_3bet, flop: "Qs7h3d", turn: "", pote: 220, stack: 890 },
        Caso { nome: "turn, pote simples BTN x BB", oop: bb_defesa, ip: btn_open, flop: "Kh7d2c", turn: "5s", pote: 110, stack: 920 },
    ];
    // árvores candidatas: (nome, flop, turn, river) em "apostas|aumentos"
    let arvores = [
        ("A: flop 33/75/125, turn 50/100, river 50/100, raise 3x", "33%, 75%, 125%|3x", "50%, 100%|3x", "50%, 100%|3x"),
        ("B: flop 33/75, turn 66, river 75, raise 3x", "33%, 75%|3x", "66%|3x", "75%|3x"),
        ("C: flop 33/75, turn 50/100, river 75, raise 3x", "33%, 75%|3x", "50%, 100%|3x", "75%|3x"),
        ("D: flop 33, turn 75, river 75, raise 3x", "33%|3x", "75%|3x", "75%|3x"),
    ];
    let so_estimar = std::env::args().any(|a| a == "--estimar");
    let escolha: Option<usize> = std::env::args().find_map(|a| a.strip_prefix("--arvore=").and_then(|v| v.parse().ok()));
    let bs = |s: &str| { let (b, r) = s.split_once('|').unwrap(); BetSizeOptions::try_from((b, r)).unwrap() };
    for (ia, (nome_arv, f, t, r)) in arvores.iter().enumerate() {
    if let Some(e) = escolha { if e != ia { continue; } }
    println!("\n=== Árvore {}", nome_arv);
    for (i, c) in casos.iter().enumerate() {
        let card_config = CardConfig {
            range: [c.oop.parse().unwrap(), c.ip.parse().unwrap()],
            flop: flop_from_str(c.flop).unwrap(),
            turn: if c.turn.is_empty() { NOT_DEALT } else { card_from_str(c.turn).unwrap() },
            river: NOT_DEALT,
        };
        let tree_config = TreeConfig {
            initial_state: if c.turn.is_empty() { BoardState::Flop } else { BoardState::Turn },
            starting_pot: c.pote,
            effective_stack: c.stack,
            rake_rate: 0.05,
            rake_cap: 30.0,
            flop_bet_sizes: [bs(f), bs(f)],
            turn_bet_sizes: [bs(t), bs(t)],
            river_bet_sizes: [bs(r), bs(r)],
            turn_donk_sizes: None,
            river_donk_sizes: None,
            add_allin_threshold: 1.5,
            force_allin_threshold: 0.15,
            merging_threshold: 0.1,
        };
        let tree = ActionTree::new(tree_config).unwrap();
        let mut game = PostFlopGame::with_config(card_config, tree).unwrap();
        let (mem, mem_c) = game.memory_usage();
        let gb = |x: u64| x as f64 / 1024f64.powi(3);
        let comprimir = gb(mem) > 6.0;
        println!("[{}] {} | memoria {:.2} GB (comprimida {:.2} GB)", i + 1, c.nome, gb(mem), gb(mem_c));
        if so_estimar { continue; }
        if gb(mem_c) > 9.0 { println!("    pulado: não cabe na RAM"); continue; }
        game.allocate_memory(comprimir);
        let alvo = c.pote as f32 * 0.003; // 0,3% do pote
        let t0 = Instant::now();
        let expl = solve(&mut game, 2000, alvo, false);
        let seg = t0.elapsed().as_secs_f64();
        game.cache_normalized_weights();
        let acoes = game.available_actions();
        let w = game.normalized_weights(0);
        let ev = compute_average(&game.expected_values(0), w);
        let est = game.strategy();
        let n = game.private_cards(0).len();
        let freq: Vec<String> = acoes.iter().enumerate().map(|(k, a)| {
            let fr: f32 = (0..n).map(|h| est[k * n + h] * w[h]).sum::<f32>() / w.iter().sum::<f32>();
            format!("{:?} {:.0}%", a, 100.0 * fr)
        }).collect();
        println!("    {} | tempo {:.1} s | exploitability {:.3} bb ({:.2}% do pote) | EV medio OOP {:.2} bb", if comprimir {"comprimida"} else {"normal"}, seg, expl / 10.0, 100.0 * expl / c.pote as f32, ev / 10.0);
        println!("    OOP na raiz: {}", freq.join(", "));
    }
    }
}
