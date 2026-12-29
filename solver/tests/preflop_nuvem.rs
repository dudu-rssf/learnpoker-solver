//! Realização dividida em partes para a nuvem: divisão equilibrada, tetos e junção byte a byte.

use solver_learnpoker::preflop::arvore::ler_config;
use solver_learnpoker::preflop::classes::classe;
use solver_learnpoker::preflop::equity::carta;
use solver_learnpoker::preflop::flops::{flops_producao, subconjunto};
use solver_learnpoker::preflop::nuvem::{
    custo_notebook, dividir, juntar_partes, rainbow, rodar_parte, tarefas_da_rodada, tarefas_sem_spots, Limites, Tarefa,
};
use solver_learnpoker::preflop::pontofixo::{medir_spots, representantes, ParametrosLaco, SpotFamilia};
use solver_learnpoker::preflop::realizacao::ArvoreRealizacao;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn pasta(nome: &str) -> PathBuf {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(nome);
    let _ = std::fs::remove_dir_all(&p);
    p
}

fn flop(s: &str) -> [u8; 3] {
    let mut f = [carta(&s[0..2]).unwrap(), carta(&s[2..4]).unwrap(), carta(&s[4..6]).unwrap()];
    f.sort_unstable_by(|a, b| b.cmp(a));
    f
}

fn familias_6max() -> Vec<String> {
    representantes("6max").unwrap().iter().map(|(f, _)| f.to_string()).collect()
}

#[test]
fn custo_pela_textura() {
    assert!(rainbow(&flop("Kh7d2c")));
    assert!(!rainbow(&flop("9h8h6c")));
    assert!(!rainbow(&flop("As5s2d")));
    assert!(!rainbow(&flop("AhKhQh")));
    assert_eq!(custo_notebook("F4", &flop("Kh7d2c")).0, 15.63);
    assert_eq!(custo_notebook("F8", &flop("Kh7d2c")).0, 41.89);
    assert_eq!(custo_notebook("Q2", &flop("9h8h6c")).0, 0.49);
    // a média nos 15 flops bate com a projeção de 25/12 (pote simples 10,93 min, 3-bet 1,78)
    let f15 = subconjunto(15);
    let media = |fam: &str| f15.iter().map(|(f, _)| custo_notebook(fam, f).0).sum::<f64>() / 15.0;
    assert!((media("F4") - 10.93).abs() < 0.01, "{}", media("F4"));
    assert!((media("T1") - 1.78).abs() < 0.01, "{}", media("T1"));
}

/// A rodada do 6-max (18 famílias × 15 flops) em 20 partes no runner (2,5 vezes o notebook):
/// cada parte abaixo de 5 h e a diferença entre a maior e a menor abaixo do maior solve (LPT).
#[test]
fn divisao_6max_em_20() {
    let t = tarefas_sem_spots(&familias_6max(), &subconjunto(15), 2.5);
    assert_eq!(t.len(), 18 * 15);
    let total: f64 = t.iter().map(|x| x.minutos).sum();
    // 30,4 h de notebook por rodada (projeção de 25/12) vezes 2,5
    assert!((total / 60.0 - 76.0).abs() < 0.5, "{}", total / 60.0);
    let maior_solve = t.iter().map(|x| x.minutos).fold(0.0, f64::max);
    let partes = dividir(t.clone(), 20, &Limites::default()).unwrap();
    assert_eq!(partes.len(), 20);
    assert_eq!(partes.iter().map(|p| p.tarefas.len()).sum::<usize>(), 270);
    let (max, min) = (
        partes.iter().map(|p| p.minutos).fold(0.0, f64::max),
        partes.iter().map(|p| p.minutos).fold(f64::MAX, f64::min),
    );
    for p in &partes {
        println!("parte {}: {} solves, {:.2} h, {:.2} GB", p.indice, p.tarefas.len(), p.minutos / 60.0, p.memoria_gb);
        assert!(p.minutos <= 300.0);
        assert!(p.memoria_gb <= 14.0);
    }
    assert!(max - min <= maior_solve, "max {max} min {min}");
    // determinística: a mesma entrada (em outra ordem) dá a mesma divisão
    let mut t2 = t;
    t2.reverse();
    assert_eq!(dividir(t2, 20, &Limites::default()).unwrap(), partes);
}

/// A rodada do 6-max com o conjunto da produção cabe em 19 ou 20 partes de até 5 h com o fator do
/// workflow (1,3: as rodadas de 26 a 28/12/2026 levaram perto do tempo do notebook, razão perto de 1).
/// 19 é o que roda de uma vez no plano Free (20 jobs na conta; nas rodadas de dezembro a 20ª parte
/// esperou outra terminar).
#[test]
fn divisao_6max_producao_em_20() {
    let f = flops_producao();
    for n in [19, 20] {
        let t = tarefas_sem_spots(&familias_6max(), &f, 1.3);
        assert_eq!(t.len(), 18 * f.len());
        let partes = dividir(t, n, &Limites { fator_runner: 1.3, ..Limites::default() }).unwrap();
        assert_eq!(partes.len(), n);
        for p in &partes {
            println!("{n} partes, parte {}: {} solves, {:.2} h", p.indice, p.tarefas.len(), p.minutos / 60.0);
            assert!(p.minutos <= 300.0 && p.memoria_gb <= 14.0);
        }
    }
}

#[test]
fn poucas_partes_nao_bastam() {
    let t = tarefas_sem_spots(&familias_6max(), &subconjunto(15), 2.5);
    let e = dividir(t, 10, &Limites::default()).unwrap_err();
    assert!(e.contains("10 partes não bastam") && e.contains("pelo menos 16 partes"), "{e}");
}

#[test]
fn memoria_e_solve_grande() {
    let mut t = Tarefa::nova("F4", flop("Kh7d2c"), 2.5);
    t.memoria_gb = 15.0;
    let e = dividir(vec![t.clone()], 3, &Limites::default()).unwrap_err();
    assert!(e.starts_with("não cabe: F4 Kh7d2c"), "{e}");
    t.memoria_gb = 6.0;
    t.minutos = 301.0;
    let e = dividir(vec![t], 3, &Limites::default()).unwrap_err();
    assert!(e.contains("sozinho leva"), "{e}");
    // a memória de uma parte é a do maior solve (rodam um de cada vez), não a soma
    let a = Tarefa::nova("F8", flop("Kh7d2c"), 2.5);
    let b = Tarefa::nova("F4", flop("Kh7d2c"), 2.5);
    let p = dividir(vec![a, b], 1, &Limites::default()).unwrap();
    assert_eq!(p[0].memoria_gb, 7.60);
}

/// Árvore pequena para o teste da junção: sem apostas no flop e no turn, uma de 50% no river.
fn arvore_mini() -> ArvoreRealizacao {
    let nada = || (String::new(), String::new());
    ArvoreRealizacao {
        flop: nada(),
        turn: nada(),
        river: ("50%".into(), String::new()),
        limiar_allin: 0.0,
        forcar_allin: 0.0,
        fusao: 0.0,
    }
}

fn parametros(dir: &Path) -> ParametrosLaco {
    let config = raiz().join("preflop/config/teste-hu-20bb.json");
    let mut p = ParametrosLaco::producao(config, &raiz(), "teste");
    p.flops = vec![(flop("Kh7d2c"), 1.0), (flop("9h8h6c"), 2.0)];
    p.arvore_pos = Some(arvore_mini());
    p.max_iter_pos = 20;
    p.pasta_saida = dir.join("saida");
    p.pasta_realizacao = dir.join("realizacao/teste");
    p
}

fn spots() -> BTreeMap<String, SpotFamilia> {
    let range = |fortes: &[&str]| -> Vec<f64> {
        let mut w = vec![0.0; 169];
        for c in fortes {
            w[classe(c).unwrap()] = 1.0;
        }
        w
    };
    let mut m = BTreeMap::new();
    m.insert(
        "F4".to_string(),
        SpotFamilia {
            linha: "BTN raise 2.5, BB call".into(),
            pote_bb: 5.5,
            stack_bb: 17.5,
            oop: range(&["99", "88", "AJs", "KQo", "T9s", "76s"]),
            ip: range(&["AA", "KK", "AKs", "AQo", "JTs", "54s", "22"]),
        },
    );
    m.insert(
        "T1".to_string(),
        SpotFamilia {
            linha: "BTN raise 2.5, BB raise 10.0, BTN call".into(),
            pote_bb: 20.5,
            stack_bb: 10.0,
            oop: range(&["QQ", "AKs", "A5s"]),
            ip: range(&["JJ", "TT", "AQs", "KQs"]),
        },
    );
    m
}

/// Uma rodada mini (2 famílias × 2 flops) inteira e em 3 partes: os fatores gravados são os
/// mesmos bytes; juntar sem uma das partes falha e não grava nada.
#[test]
fn partes_juntam_byte_a_byte() {
    let c = ler_config(&raiz().join("preflop/config/teste-hu-20bb.json")).unwrap();
    let sp = spots();

    let dir_a = pasta("nuvem-inteira");
    let pa = parametros(&dir_a);
    let (_, solves, _) = medir_spots(&pa, &c, 1, &sp, &mut |l| println!("inteira: {l}")).unwrap();
    assert_eq!(solves, 4);

    let dir_b = pasta("nuvem-partes");
    let pb = parametros(&dir_b);
    let (tarefas, feitas) = tarefas_da_rodada(&pb, &c, &sp, 2.5);
    assert_eq!((tarefas.len(), feitas), (4, 0));
    let partes = dividir(tarefas, 3, &Limites::default()).unwrap();
    assert!(partes.iter().all(|p| !p.tarefas.is_empty()), "{partes:?}");
    let pastas: Vec<PathBuf> = partes.iter().map(|p| dir_b.join(format!("partes/parte-{}", p.indice))).collect();
    for (p, d) in partes.iter().zip(&pastas) {
        let feitos = rodar_parte(&pb, &c, &sp, p, d, &mut |l| println!("parte {}: {l}", p.indice)).unwrap();
        assert_eq!(feitos.len(), p.tarefas.len());
    }

    // sem a parte 3: erro com o que falta, nenhum fator gravado
    let e = juntar_partes(&pb, &c, 1, &sp, &pastas[..2], &mut |l| println!("{l}")).unwrap_err();
    assert!(e.starts_with("faltam "), "{e}");
    assert!(!pb.pasta_realizacao.join("r1").exists());

    juntar_partes(&pb, &c, 1, &sp, &[dir_b.join("partes")], &mut |l| println!("junta: {l}")).unwrap();
    for fam in ["F4", "T1"] {
        let a = std::fs::read(pa.pasta_realizacao.join(format!("r1/{fam}.json"))).unwrap();
        let b = std::fs::read(pb.pasta_realizacao.join(format!("r1/{fam}.json"))).unwrap();
        assert!(a == b, "{fam}: os fatores das partes diferem dos da rodada inteira");
    }
    // depois de juntar, nada falta: o plano da mesma rodada fica vazio
    let (tarefas, feitas) = tarefas_da_rodada(&pb, &c, &sp, 2.5);
    assert_eq!((tarefas.len(), feitas), (0, 4));
}

/// O fator do runner pede ao menos 0,5 (o workflow confere o mesmo).
#[test]
fn fator_minimo() {
    use solver_learnpoker::preflop::nuvem::fator_runner;
    assert_eq!(fator_runner("2.5"), Ok(2.5));
    assert_eq!(fator_runner("0.5"), Ok(0.5));
    for ruim in ["0.4", "0", "-1", "abc", "NaN", "inf", "100"] {
        assert!(fator_runner(ruim).is_err(), "{ruim}");
    }
}
