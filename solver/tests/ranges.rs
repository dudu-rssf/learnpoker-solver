use postflop_solver::{card_from_str, Game, PostFlopGame, Range};
use serde_json::Value;
use solver_learnpoker::acoes::{ir_para, rotulo};
use solver_learnpoker::jogo::{montar, resolver};
use solver_learnpoker::ranges::ranges_no_ponto;
use solver_learnpoker::situacao::{ler_situacao, Situacao};
use std::path::Path;
use std::process::Command;

/// River pequeno: pote 100 bb, stack 100 bb, OOP só QQ (só tem check), IP KK e 65s com aposta do pote,
/// que é all-in: o IP aposta todos os KK e parte dos 65s.
fn river() -> Situacao {
    ler_situacao(Path::new("situacoes/exemplo-river.json")).unwrap()
}

fn resolvido(s: &Situacao) -> PostFlopGame {
    let mut jogo = montar(s).unwrap();
    resolver(&mut jogo, s);
    jogo
}

fn caminho(tokens: &[&str]) -> Vec<String> {
    tokens.iter().map(|t| t.to_string()).collect()
}

/// Frequência da ação no nó do caminho, pesada pelo range que o jogador da vez leva até lá, e o peso
/// que cada mão dele leva até depois da ação (peso no nó vezes a estratégia da mão). Calculada aqui,
/// à parte do `ranges_no_ponto`, a partir da estratégia do nó.
fn frequencia(jogo: &mut PostFlopGame, no: &[&str], acao: &str) -> (usize, f64, Vec<f64>) {
    ir_para(jogo, &caminho(no)).unwrap();
    let jogador = jogo.current_player();
    let a = jogo.available_actions().iter().position(|x| rotulo(x) == acao).unwrap();
    let estrategia = jogo.strategy();
    let pesos = jogo.weights(jogador).to_vec();
    let n = pesos.len();
    let depois: Vec<f64> = (0..n).map(|i| f64::from(pesos[i]) * f64::from(estrategia[a * n + i])).collect();
    let antes: f64 = pesos.iter().map(|&w| f64::from(w)).sum();
    (jogador, depois.iter().sum::<f64>() / antes, depois)
}

#[test]
fn soma_dos_pesos_bate_com_a_frequencia_das_acoes_no_caminho() {
    let s = river();
    let mut jogo = resolvido(&s);
    let (oop, freq_check, _) = frequencia(&mut jogo, &[], "check");
    let (ip, freq_bet, depois_ip) = frequencia(&mut jogo, &["check"], "allin 100.0");
    assert_eq!((oop, ip), (0, 1));
    // o OOP só tem check; o teste vale porque a aposta do IP é mista de verdade
    assert_eq!(freq_check, 1.0);
    assert!(freq_bet > 0.05 && freq_bet < 0.95, "bet {freq_bet}");

    let r = ranges_no_ponto(&mut jogo, &caminho(&["check", "allin 100.0"])).unwrap();
    // o alcance de cada um é a frequência das ações dele no caminho, antes de arredondar
    assert!((r.alcance[0] - freq_check).abs() < 1e-9, "OOP {} x {freq_check}", r.alcance[0]);
    assert!((r.alcance[1] - freq_bet).abs() < 1e-9, "IP {} x {freq_bet}", r.alcance[1]);
    confere_normalizados(&jogo, &r.pesos[1], &depois_ip);
}

/// Pesos gravados = peso no ponto dividido pelo maior peso do jogador, com 6 algarismos significativos.
fn confere_normalizados(jogo: &PostFlopGame, gravados: &[(String, f64)], depois: &[f64]) {
    let maior = depois.iter().cloned().fold(0.0, f64::max);
    let maos = jogo.private_cards(1).to_vec();
    for (i, &(c1, c2)) in maos.iter().enumerate() {
        let nome = postflop_solver::hole_to_string((c1, c2)).unwrap();
        let gravado = gravados.iter().find(|(m, _)| *m == nome).map_or(0.0, |(_, w)| *w);
        let esperado = depois[i] / maior;
        assert!((gravado - esperado).abs() <= 1e-5 * esperado + 1e-12, "{nome}: {gravado} x {esperado}");
    }
    assert!(gravados.iter().any(|(_, w)| *w == 1.0), "o maior peso vira 1");
}

/// O mesmo river com muitas mãos do IP que só perdem para o QQ: o equilíbrio aposta todos os KK e
/// metade disso em blefes, então pouco do range dele chega ao ponto, e com pesos pequenos por mão.
#[test]
fn ponto_de_alcance_baixo_guarda_os_pesos_e_o_alcance() {
    let mut s = river();
    s.ranges.ip = "KK,65s:0.75,JJ-88,66-55,33,AJs-A8s,AJo-A8o,JTs-J8s,T9s,T8s,98s".to_string();
    s.precisao = 0.0003;
    let mut jogo = resolvido(&s);
    let (_, freq_bet, depois_ip) = frequencia(&mut jogo, &["check"], "allin 100.0");
    assert!(freq_bet < 0.05, "o ponto precisa ser de alcance baixo: {freq_bet}");
    let r = ranges_no_ponto(&mut jogo, &caminho(&["check", "allin 100.0"])).unwrap();
    assert!((r.alcance[1] - freq_bet).abs() < 1e-9, "{} x {freq_bet}", r.alcance[1]);
    // pela teoria: 3 combos de KK por valor e metade disso em blefes
    let total: f64 = jogo.initial_weights(1).iter().map(|&w| f64::from(w)).sum();
    assert!((r.alcance[1] - 4.5 / total).abs() < 0.002, "{} x {}", r.alcance[1], 4.5 / total);
    confere_normalizados(&jogo, &r.pesos[1], &depois_ip);
    // nenhum blefe some no arredondamento: todo combo que o solver leva ao ponto está no texto
    let no_ponto = depois_ip.iter().filter(|&&w| w > 0.0).count();
    let range: Range = r.textos[1].parse().unwrap();
    assert_eq!(range.get_hands_weights(0).0.len(), no_ponto);
}

#[test]
fn texto_volta_ao_mesmo_range_e_deixa_o_board_de_fora() {
    let s = river();
    let mut jogo = resolvido(&s);
    let r = ranges_no_ponto(&mut jogo, &caminho(&["check", "allin 100.0"])).unwrap();
    let board: Vec<u8> = (0..5).map(|i| card_from_str(&s.board[2 * i..2 * i + 2]).unwrap()).collect();
    let morto = board.iter().fold(0u64, |m, &c| m | (1 << c));
    for j in 0..2 {
        let range: Range = r.textos[j].parse().unwrap();
        let (maos, pesos) = range.get_hands_weights(0);
        assert!(maos.iter().all(|&(a, b)| morto & ((1 << a) | (1 << b)) == 0), "mão com carta do board no texto");
        let mut lidos: Vec<(String, f64)> = maos
            .iter()
            .zip(&pesos)
            .map(|(&h, &w)| (postflop_solver::hole_to_string(h).unwrap(), f64::from(w)))
            .collect();
        let mut esperados = r.pesos[j].clone();
        lidos.sort_by(|a, b| a.0.cmp(&b.0));
        esperados.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(lidos.len(), esperados.len());
        for ((m1, w1), (m2, w2)) in lidos.iter().zip(&esperados) {
            assert_eq!(m1, m2);
            assert!((w1 - w2).abs() < 1e-6, "{m1}: {w1} x {w2}");
        }
    }
    // pote e stacks no ponto: o IP pôs os 100 bb na rua
    assert_eq!(r.apostas_bb, [0.0, 100.0]);
    assert_eq!(r.pote_bb, 200.0);
    assert_eq!(r.stack_bb, [100.0, 0.0]);
}

/// No river polarizado contra bluff-catcher, com aposta do pote, o IP blefa metade das vezes que
/// aposta por valor: todos os KK (3 combos fora do board) e metade dos 65s (peso 0,75 vira 0,375).
#[test]
fn river_polarizado_bate_com_a_teoria() {
    let mut s = river();
    s.precisao = 0.0003;
    let mut jogo = resolvido(&s);
    let r = ranges_no_ponto(&mut jogo, &caminho(&["check", "allin 100.0"])).unwrap();
    for (mao, peso) in &r.pesos[1] {
        let esperado = if mao.starts_with('K') { 1.0 } else { 0.375 };
        assert!((peso - esperado).abs() < 0.01, "{mao}: {peso} x {esperado}");
    }
    assert_eq!(r.pesos[1].len(), 3 + 4);
    // o QQ só tem check: os três combos fora do board, com peso inteiro
    assert_eq!(r.pesos[0].iter().map(|(_, w)| *w).collect::<Vec<_>>(), [1.0; 3]);
}

#[test]
fn recusa_ponto_em_que_a_mao_acabou() {
    let s = river();
    let mut jogo = resolvido(&s);
    let erro = ranges_no_ponto(&mut jogo, &caminho(&["check", "allin 100.0", "fold"])).unwrap_err();
    assert!(erro.contains("acabou"), "{erro}");
}

#[test]
fn gerar_ranges_no_ponto_imprime_o_json() {
    let saida = Command::new(env!("CARGO_BIN_EXE_gerar"))
        .args(["--ranges-no-ponto", "situacoes/exemplo-turn.json", r#"["check","bet 6.0","call"]"#])
        .args(["--max-iteracoes", "300"])
        .output()
        .unwrap();
    assert!(saida.status.success(), "{}", String::from_utf8_lossy(&saida.stderr));
    let v: Value = serde_json::from_slice(&saida.stdout).unwrap();
    assert_eq!(v["situacao"], "exemplo-turn");
    assert_eq!(v["caminho"], serde_json::json!(["check", "bet 6.0", "call"]));
    // rua fechada: apostas iguais, o próximo é a carta do river
    assert_eq!(v["apostas_bb"], serde_json::json!([6.0, 6.0]));
    assert_eq!(v["pote_bb"], 21.1);
    assert!(v["exploitability_pct_pote"].as_f64().unwrap() <= 0.3);
    let alcance = v["alcance"].as_array().unwrap();
    assert!(alcance.iter().all(|a| (0.0..=1.0).contains(&a.as_f64().unwrap())), "{alcance:?}");
    for j in ["oop", "ip"] {
        let range: Range = v["ranges"][j].as_str().unwrap().parse().unwrap();
        assert!(!range.is_empty(), "{j}");
    }
}

#[test]
fn gerar_ranges_em_grava_os_ranges_no_mesmo_solve() {
    let dir = std::env::temp_dir().join(format!("ranges-em-{}", std::process::id()));
    let saida = Command::new(env!("CARGO_BIN_EXE_gerar"))
        .args(["situacoes/exemplo-turn.json", "--saida"])
        .arg(&dir)
        .args(["--max-iteracoes", "300", "--ranges-em", r#"["check","bet 6.0","call"]"#])
        .output()
        .unwrap();
    assert!(saida.status.success(), "{}", String::from_utf8_lossy(&saida.stderr));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("exemplo-turn.ranges.json")).unwrap()).unwrap();
    let lista = v.as_array().unwrap();
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0]["caminho"], serde_json::json!(["check", "bet 6.0", "call"]));
    assert_eq!(lista[0]["pote_bb"], 21.1);
    // presa ao solve: a impressão e a marca da situação que foi resolvida
    let s = ler_situacao(Path::new("situacoes/exemplo-turn.json")).unwrap();
    assert_eq!(lista[0]["impressao"], s.impressao.as_str());
    assert_eq!(lista[0]["ranges_provisorios"], s.ranges_provisorios);
    for j in ["oop", "ip"] {
        let range: Range = lista[0]["ranges"][j].as_str().unwrap().parse().unwrap();
        assert!(!range.is_empty(), "{j}");
    }
    // os candidatos continuam saindo no mesmo solve
    assert!(dir.join("exemplo-turn.jsonl").exists());
    // caminho que não existe é recusado antes de resolver, sem gravar
    let saida = Command::new(env!("CARGO_BIN_EXE_gerar"))
        .args(["situacoes/exemplo-turn.json", "--saida"])
        .arg(&dir)
        .args(["--ranges-em", r#"["check","bet 7.0"]"#])
        .output()
        .unwrap();
    assert!(!saida.status.success());
    assert!(String::from_utf8_lossy(&saida.stderr).contains("--ranges-em"));
    assert!(!dir.join("exemplo-turn.ranges.json").exists());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn gerar_recusa_antes_do_solve_o_caminho_de_ranges_que_acaba_a_mao() {
    let dir = std::env::temp_dir().join(format!("ranges-em-fim-{}", std::process::id()));
    // o fold acaba a mão: antes, o erro só vinha depois do solve (de 6 a 19 min num flop) e levava junto
    // os candidatos, que já estavam prontos
    for (args, nome) in [
        (vec!["situacoes/exemplo-turn.json", "--saida", dir.to_str().unwrap(), "--ranges-em", r#"["check","bet 6.0","fold"]"#], "--ranges-em"),
        (vec!["--ranges-no-ponto", "situacoes/exemplo-turn.json", r#"["check","bet 6.0","fold"]"#], "acabou"),
    ] {
        let saida = Command::new(env!("CARGO_BIN_EXE_gerar")).args(&args).output().unwrap();
        assert!(!saida.status.success());
        let erro = String::from_utf8_lossy(&saida.stderr);
        assert!(erro.contains(nome) && erro.contains("acabou") && erro.contains("rua seguinte"), "{erro}");
        // nada resolvido: o resumo do solve não sai
        assert!(!String::from_utf8_lossy(&saida.stdout).contains("exploitability"), "{args:?}");
    }
    std::fs::remove_dir_all(&dir).ok();
}
