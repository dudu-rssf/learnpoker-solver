//! Mede o custo dos solves de realização (o gate antes das execuções longas):
//! F4, F8, T1 e Q1 em 3 flops, com ranges provisórios mais ε, a árvore padrão (no F8, a de limp,
//! com raise 4x) e a precisão padrão (0,5% do pote).
//! Imprime tempo, memória e iterações de cada solve e a projeção das opções A, B e C com 2 e 3
//! rodadas. Os brutos ficam em `preflop/dados/medicao-brutos/` (retomável).
//! Uso: `medir-realizacao [--familias F4,F8] [--flops Kh7d2c,9h8h6c]`.

use solver_learnpoker::preflop::arvore::{ler_config, montar_arvore, Arvore, Tipo, TipoPote};
use solver_learnpoker::preflop::classes::{classe, combos, N_CLASSES};
use solver_learnpoker::preflop::equity::carta;
use solver_learnpoker::preflop::realizacao::{arvore_da_familia, medir_com, pico_ram_gb, Bruto, SpotRealizacao};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

/// Ranges provisórios, só para medir (os de verdade saem do pré-flop). Com ε = 0,01 todas as
/// classes entram no solve, então o tamanho do jogo quase não depende deles.
struct Prov {
    familia: &'static str,
    descricao: &'static str,
    pote: i32,
    stack: i32,
    oop: &'static str,
    ip: &'static str,
}

const PROVISORIOS: [Prov; 4] = [
    Prov {
        familia: "F4",
        descricao: "pote simples, BTN raise 2.5, BB call",
        pote: 55,
        stack: 975,
        oop: "99-22,AQs-A2s,AJo-A2o,KJs-K2s,KJo-K8o,QJs-Q4s,QJo-Q9o,JTs-J6s,JTo-J9o,T9s-T6s,T9o,98s-95s,98o,87s-85s,87o,76s-74s,76o,65s-63s,65o,54s-52s,43s",
        ip: "22+,A2s+,A2o+,K2s+,K8o+,Q5s+,Q9o+,J7s+,J9o+,T7s+,T9o,96s+,98o,85s+,87o,75s+,64s+,54s",
    },
    Prov {
        familia: "F8",
        descricao: "pote de limp, SB limp, BB check",
        pote: 20,
        stack: 990,
        oop: "99-22,AJs-A2s,AJo-A2o,K2s+,K2o+,Q2s+,Q5o+,J2s+,J7o+,T2s+,T7o+,92s+,97o+,82s+,87o,72s+,76o,62s+,52s+,42s+,32s",
        ip: "TT-22,AJs-A2s,AQo-A2o,KQs-K2s,K2o+,Q2s+,Q2o+,J2s+,J2o+,T2s+,T2o+,92s+,92o+,82s+,82o+,72s+,72o+,62s+,62o+,52s+,52o+,42s+,42o+,32s,32o",
    },
    Prov {
        familia: "T1",
        descricao: "pote 3-betado, BTN raise 2.5, BB raise 10.0, BTN call",
        pote: 205,
        stack: 900,
        oop: "TT+,AQs+,AKo,AJo,KQo,A5s-A2s,KTs+,K9s,QJs,JTs,T9s,76s,65s,54s",
        ip: "99-22,AJs-A6s,AQo-AJo,KJs-K9s,KQo,QTs+,J9s+,T8s+,98s,87s,76s,65s",
    },
    Prov {
        familia: "Q1",
        descricao: "pote 4-betado, BTN raise 2.5, BB raise 10.0, BTN raise 23.0, BB call",
        pote: 465,
        stack: 770,
        oop: "QQ-JJ,AKs,AKo,AQs,A5s,KQs",
        ip: "KK+,QQ,AKs,AKo,A5s-A4s,KJs,QJs",
    },
];

const FLOPS: [&str; 3] = ["Kh7d2c", "9h8h6c", "As5s2d"];

fn pesos(range: &str) -> Vec<f64> {
    let r: postflop_solver::Range = range.parse().unwrap();
    (0..N_CLASSES)
        .map(|h| {
            let c = combos(h);
            c.iter().map(|&(a, b)| f64::from(r.get_weight_by_cards(a, b))).sum::<f64>() / c.len() as f64
        })
        .collect()
}

fn flop(s: &str) -> [u8; 3] {
    let mut f = [carta(&s[0..2]).unwrap(), carta(&s[2..4]).unwrap(), carta(&s[4..6]).unwrap()];
    f.sort_unstable_by(|a, b| b.cmp(a));
    f
}

fn valor(args: &[String], nome: &str) -> Option<String> {
    args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1).cloned())
}

/// Pares de posição distintos que vêm ao flop heads-up, por tipo de pote (opção B).
fn pares(a: &Arvore, so_cedo_9max: bool) -> [BTreeSet<String>; 4] {
    let mut s: [BTreeSet<String>; 4] = Default::default();
    for f in &a.folhas {
        if let Tipo::Flop { jogadores, pote_tipo, .. } = &f.tipo {
            if jogadores.len() != 2 {
                continue;
            }
            let nomes: Vec<&str> = jogadores.iter().map(|&p| a.config.posicoes[p].as_str()).collect();
            if so_cedo_9max && !nomes.iter().any(|n| matches!(*n, "UTG" | "UTG+1" | "MP")) {
                continue;
            }
            // o par e quem deu o último aumento (o papel muda o range)
            let ultimo = f.linha.rsplit(", ").find(|t| t.contains("raise") || t.contains("allin")).unwrap_or("");
            let chave = format!("{}|{}", nomes.join("-"), ultimo.split(' ').next().unwrap_or(""));
            let k = match pote_tipo {
                TipoPote::Simples => 0,
                TipoPote::Limp => 1,
                TipoPote::TresBet => 2,
                TipoPote::QuatroBet => 3,
            };
            s[k].insert(chave);
        }
    }
    s
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // um range provisório mal escrito derruba a medição no meio: conferir todos antes
    for p in &PROVISORIOS {
        for r in [p.oop, p.ip] {
            if let Err(e) = r.parse::<postflop_solver::Range>() {
                eprintln!("range provisório de {} inválido: {e}", p.familia);
                std::process::exit(1);
            }
        }
    }
    let so_fams: Option<Vec<String>> = valor(&args, "--familias").map(|v| v.split(',').map(String::from).collect());
    let flops: Vec<&str> = match valor(&args, "--flops") {
        Some(v) => v.split(',').map(|s| Box::leak(s.to_string().into_boxed_str()) as &str).collect(),
        None => FLOPS.to_vec(),
    };
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let pasta = raiz.join("preflop/dados/medicao-brutos");
    let fl: Vec<([u8; 3], f64)> = flops.iter().map(|f| (flop(f), 1.0)).collect();
    let mut linhas = Vec::new();
    let mut por_familia: Vec<(&str, Vec<Bruto>)> = Vec::new();
    let mut pulados: Vec<String> = Vec::new();
    let t0 = Instant::now();
    println!("Medição dos solves de realização: árvore padrão (flop 33%, turn 75%, river 75%, raise 3x, all-in; no pote de limp F8, raise 4x), precisão 0,5% do pote, ε = 0,01, rake 5% com teto de 3 bb");
    for p in &PROVISORIOS {
        if so_fams.as_ref().is_some_and(|f| !f.iter().any(|x| x == p.familia)) {
            continue;
        }
        let spot = SpotRealizacao {
            familia: p.familia.into(),
            pote: p.pote,
            stack: p.stack,
            ranges: [pesos(p.oop), pesos(p.ip)],
            arvore: arvore_da_familia(p.familia),
            precisao: 0.005,
            max_iteracoes: 1000,
            epsilon: 0.01,
            rake_taxa: 0.05,
            rake_teto: 30.0,
            max_comprimida_gb: 9.0,
        };
        println!("\n{} ({}): pote {:.1} bb, stack {:.1} bb", p.familia, p.descricao, f64::from(p.pote) / 10.0, f64::from(p.stack) / 10.0);
        // um flop por vez: o que não cabe na memória é pulado e registrado, os outros seguem
        let mut brutos = Vec::new();
        let mut flops_ok = Vec::new();
        for f in &fl {
            match medir_com(&spot, std::slice::from_ref(f), &pasta, &mut |l| println!("  {l}")) {
                Ok(m) => {
                    brutos.extend(m.brutos);
                    flops_ok.push(*f);
                }
                Err(e) if e.starts_with("não cabe") => {
                    println!("  pulado: {e}");
                    pulados.push(e);
                }
                Err(e) => {
                    eprintln!("erro: {e}");
                    std::process::exit(1);
                }
            }
        }
        if brutos.is_empty() {
            continue;
        }
        let m = solver_learnpoker::preflop::realizacao::Medida {
            fatores: solver_learnpoker::preflop::realizacao::juntar(&spot, &flops_ok, &brutos),
            solves: 0,
            ja_feitos: 0,
            brutos,
        };
        for b in &m.brutos {
            linhas.push(format!(
                "{} {} | {:.1} s ({:.2} min) | {} iterações | exploitability {:.3}% do pote | memória {:.2} GB, comprimida {:.2} GB{} | pico do processo {:.2} GB",
                b.familia,
                b.flop,
                b.segundos,
                b.segundos / 60.0,
                b.iteracoes,
                b.exploitability_pct,
                b.memoria_gb,
                b.memoria_comprimida_gb,
                if b.comprimida { " (usou a comprimida)" } else { "" },
                b.pico_ram_gb
            ));
        }
        // R médio pesado pelo range (só para ver se a conta faz sentido)
        let w = |r: &[f64], x: &[f64]| {
            let (mut a, mut s) = (0.0, 0.0);
            for h in 0..N_CLASSES {
                let c = combos(h).len() as f64 * x[h];
                a += c * r[h];
                s += c;
            }
            a / s
        };
        println!(
            "  R médio pesado pelo range: OOP {:.3}, IP {:.3} (AA OOP {:.3}, IP {:.3})",
            w(&m.fatores.r[0], &spot.ranges[0]),
            w(&m.fatores.r[1], &spot.ranges[1]),
            m.fatores.r[0][classe("AA").unwrap()],
            m.fatores.r[1][classe("AA").unwrap()]
        );
        por_familia.push((p.familia, m.brutos));
    }
    println!("\n=== Solves");
    for l in &linhas {
        println!("{l}");
    }
    let media = |fam: &str| -> Option<f64> {
        por_familia.iter().find(|(f, _)| *f == fam).map(|(_, b)| b.iter().map(|x| x.segundos).sum::<f64>() / b.len() as f64 / 3600.0)
    };
    let max_mem = |fam: &str| -> Option<(f64, f64)> {
        por_familia.iter().find(|(f, _)| *f == fam).map(|(_, b)| {
            (b.iter().map(|x| x.memoria_gb).fold(0.0, f64::max), b.iter().map(|x| x.memoria_comprimida_gb).fold(0.0, f64::max))
        })
    };
    let (Some(ts), Some(tl), Some(t3), Some(t4)) = (media("F4"), media("F8"), media("T1"), media("Q1")) else {
        println!("\n(projeção só com as quatro famílias medidas)");
        return;
    };
    println!("\n=== Tempo médio por solve (3 flops)");
    println!("pote simples (F4) {:.2} min | limp (F8) {:.2} min | 3-bet (T1) {:.2} min | 4-bet (Q1) {:.2} min", ts * 60.0, tl * 60.0, t3 * 60.0, t4 * 60.0);
    for fam in ["F4", "F8", "T1", "Q1"] {
        let (m, mc) = max_mem(fam).unwrap();
        println!("memória máxima {fam}: {m:.2} GB ({mc:.2} GB comprimida)");
    }

    // contagem de famílias: A (18 no 6-max e 5 no 9-max) e B (todos os pares de posição)
    let cfg = |n: &str| montar_arvore(&ler_config(&raiz.join("preflop/config").join(n)).unwrap()).unwrap();
    let (seis, nove) = (cfg("6max.json"), cfg("9max.json"));
    let p6 = pares(&seis, false);
    let p9 = pares(&nove, true);
    let b_cont: Vec<usize> = (0..4).map(|k| p6[k].len() + p9[k].len()).collect();
    // por rodada, em horas: (simples, limp, 3-bet, 4-bet)
    let rodada = |n: [usize; 4], flops: f64| flops * (n[0] as f64 * ts + n[1] as f64 * tl + n[2] as f64 * t3 + n[3] as f64 * t4);
    // A: 6-max F1-F7, F8-F9, T1-T6, Q1-Q3; 9-max E1-E3 (simples), E4-E5 (3-bet)
    let a6 = [7, 2, 6, 3];
    let a9 = [3, 0, 2, 0];
    let pre = 1.0; // pré-flop por rodada: 15 min no 6-max e 45 min no 9-max (estimativa, a medir)
    let fixo = 2.2 - 0.0; // medição e tabelas de equity (estimativa do plano)
    let sens = 40.0 * ts + 5.0 * (12.0 / 60.0) + 0.5; // sensibilidade: 15 + 25 solves de F4/par, 5 da árvore B, pré-flop
    println!("\n=== Projeção (horas de máquina)");
    println!("pares de posição heads-up no flop (opção B): simples {}, limp {}, 3-bet {}, 4-bet {}", b_cont[0], b_cont[1], b_cont[2], b_cont[3]);
    let total = |n6: [usize; 4], n9: [usize; 4], flops: f64, rodadas: f64| -> (f64, f64, f64) {
        let r6 = rodada(n6, flops) * rodadas;
        let r9 = rodada(n9, flops) * rodadas;
        (r6, r9, r6 + r9 + pre * rodadas + sens + fixo)
    };
    let b6 = [p6[0].len(), p6[1].len(), p6[2].len(), p6[3].len()];
    let b9 = [p9[0].len(), p9[1].len(), p9[2].len(), p9[3].len()];
    for (nome, n6, n9, flops) in [("A", a6, a9, 25.0), ("B", b6, b9, 25.0), ("C", a6, a9, 15.0)] {
        for rod in [2.0, 3.0] {
            let (r6, r9, t) = total(n6, n9, flops, rod);
            println!(
                "opção {nome}, {rod:.0} rodadas: realização 6-max {r6:.1} h + 9-max {r9:.1} h + pré-flop {:.1} h + sensibilidade {sens:.1} h + medição e equity {fixo:.1} h = {t:.1} h",
                pre * rod
            );
        }
    }
    let (_, _, a2) = total(a6, a9, 25.0, 2.0);
    let mem_pulados = pulados
        .iter()
        .filter_map(|e| e.split(" GB comprimida").next()?.rsplit('(').next()?.trim().parse::<f64>().ok())
        .fold(0.0, f64::max);
    let mem_max = ["F4", "F8", "T1", "Q1"].iter().map(|f| max_mem(f).unwrap().1).fold(mem_pulados, f64::max);
    for p in &pulados {
        println!("pulado (não cabe na memória da máquina): {p}");
    }
    let passa = a2 <= 1.5 * 62.0 && mem_max <= 9.0;
    println!(
        "\nGate: opção A com 2 rodadas {a2:.1} h contra o limite de {:.1} h (1,5 x 62 h); maior memória comprimida {mem_max:.2} GB contra 9 GB: {}",
        1.5 * 62.0,
        if passa { "PASSA" } else { "NÃO PASSA (parar antes das execuções longas)" }
    );
    // decisão de 25/12/2026: opção C (15 flops) e árvore de limp no F8 e no F9
    let (_, _, c2) = total(a6, a9, 15.0, 2.0);
    println!(
        "Opção C (decidida em 25/12): 2 rodadas {c2:.1} h contra {:.1} h; memória {mem_max:.2} GB contra 9 GB: {}",
        1.5 * 62.0,
        if c2 <= 1.5 * 62.0 && mem_max <= 9.0 { "PASSA" } else { "NÃO PASSA" }
    );
    println!("tempo desta medição: {:.1} min; pico de memória do processo {:.2} GB", t0.elapsed().as_secs_f64() / 60.0, pico_ram_gb());
}
