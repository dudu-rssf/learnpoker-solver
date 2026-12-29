//! Flops canônicos, subconjunto ponderado e fatores de realização pelo postflop-solver.

use solver_learnpoker::preflop::classes::{classe, CLASSES};
use solver_learnpoker::preflop::equity::carta;
use solver_learnpoker::preflop::flops::{
    combos_do_range, conjunto_do_json, equity_no_flop, flops_canonicos, flops_producao, impressao_conjunto, ler_conjunto, ler_flop,
    subconjunto, subconjunto_equilibrado, texto_flop, NOME_PRODUCAO, TOTAL_FLOPS,
};
use solver_learnpoker::preflop::realizacao::{
    medir, range_para_solver, rho_do_spot, ArvoreRealizacao, Bruto, FatoresFamilia, SomaClasses, SpotRealizacao,
};
use std::path::{Path, PathBuf};

// Ranges provisórios do `medir.rs` (só para medir; os de verdade saem do pré-flop).
const BB_DEFESA: &str = "99-22,AQs-A2s,AJo-A2o,KJs-K2s,KJo-K8o,QJs-Q4s,QJo-Q9o,JTs-J6s,JTo-J9o,T9s-T6s,T9o,98s-95s,98o,87s-85s,87o,76s-74s,76o,65s-63s,65o,54s-52s,43s";
const BTN_OPEN: &str = "22+,A2s+,A2o+,K2s+,K8o+,Q5s+,Q9o+,J7s+,J9o+,T7s+,T9o,96s+,98o,85s+,87o,75s+,64s+,54s";

fn flop(s: &str) -> [u8; 3] {
    let mut f = [carta(&s[0..2]).unwrap(), carta(&s[2..4]).unwrap(), carta(&s[4..6]).unwrap()];
    f.sort_unstable_by(|a, b| b.cmp(a));
    f
}

#[test]
fn canonicos() {
    let c = flops_canonicos();
    assert_eq!(c.len(), 1755);
    assert_eq!(c.iter().map(|x| x.1).sum::<u32>(), TOTAL_FLOPS);
    // um flop rainbow de três ranks diferentes tem 24 versões: são C(13, 3) = 286
    let mut por_peso = std::collections::BTreeMap::new();
    for (_, w) in &c {
        *por_peso.entry(*w).or_insert(0) += 1;
    }
    println!("flops por peso: {por_peso:?}");
    assert_eq!(por_peso[&24], 286);
}

fn ler_flops(n: usize) -> Vec<(String, f64)> {
    let caminho = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("preflop/config/flops-{n}.json"));
    let v: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(caminho).unwrap()).unwrap();
    v.iter().map(|x| (x["flop"].as_str().unwrap().to_string(), x["peso"].as_f64().unwrap())).collect()
}

#[test]
fn subconjunto_25() {
    confere_subconjunto(25);
}

/// Opção C (25/12/2026): 15 flops por família.
#[test]
fn subconjunto_15() {
    confere_subconjunto(15);
}

fn confere_subconjunto(n: usize) {
    let s = subconjunto(n);
    assert_eq!(s.len(), n);
    assert!((s.iter().map(|x| x.1).sum::<f64>() - 22_100.0).abs() < 1e-9);
    let arquivo = ler_flops(n);
    let nossos: Vec<(String, f64)> = s.iter().map(|(f, w)| (texto_flop(f), *w)).collect();
    assert_eq!(nossos, arquivo, "flops-{n}.json não bate com subconjunto({n}): rode `preflop-realizacao --listar-flops {n}`");
    let naipes = |f: &[u8; 3]| {
        let mut n = vec![f[0] % 4, f[1] % 4, f[2] % 4];
        n.sort_unstable();
        n.dedup();
        n.len()
    };
    let par = |f: &[u8; 3]| f[0] / 4 == f[1] / 4 || f[1] / 4 == f[2] / 4;
    assert!(s.iter().any(|(f, _)| par(f)), "sem flop com par");
    assert!(s.iter().any(|(f, _)| naipes(f) == 1), "sem monotone");
    assert!(s.iter().any(|(f, _)| naipes(f) == 2), "sem two-tone");
    assert!(s.iter().any(|(f, _)| naipes(f) == 3), "sem rainbow");
}

/// Fração dos combos vivos (card removal, como o `normalized_weights` do solver) de uma classe que
/// acerta o board, na média ponderada de um conjunto de flops. `acerta(posto_do_board)` recebe a
/// contagem de cartas do board por posto.
fn fracao(flops: &[([u8; 3], f64)], combos: &[(u8, u8)], acerta: impl Fn(&[u8; 13]) -> bool) -> f64 {
    let (mut num, mut den) = (0.0, 0.0);
    for (f, w) in flops {
        let mut postos = [0u8; 13];
        for c in f {
            postos[(c / 4) as usize] += 1;
        }
        let vivos = combos.iter().filter(|(a, b)| !f.contains(a) && !f.contains(b)).count() as f64;
        den += w * vivos;
        if acerta(&postos) {
            num += w * vivos;
        }
    }
    num / den
}

/// O conjunto da produção: o arquivo lido, 26 flops distintos (a menos de naipe), pesos que somam
/// 22.100, cada posto 6 vezes nas 78 cartas e, contra todos os 22.100 flops, o set de cada par a no
/// máximo 1,5 ponto e o par de kicker de K8s, K7s, A5s e A8s a no máximo 2 pontos. O defeito dos 15
/// flops por textura: o 8 aparecia 1 vez em 45 cartas e o 4, 6; o set do 77 ia a 20% e o do 88 a
/// 3,4% (real 11,8%), e o R dos pares médios saía invertido, 77 acima de 88.
/// Os pesos são desiguais (ajustados para essas frações): o tamanho efetivo da amostra,
/// (Σw)²/Σw², tem de ficar em 23 ou mais.
#[test]
fn conjunto_da_producao() {
    let p = flops_producao();
    assert_eq!(p.len(), 26);
    let arquivo = ler_conjunto(&Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("src/preflop/{NOME_PRODUCAO}.json"))).unwrap();
    assert_eq!(p, arquivo);
    let soma = p.iter().map(|x| x.1).sum::<f64>();
    assert!((soma - 22_100.0).abs() < 1e-6);
    let efetivo = soma * soma / p.iter().map(|x| x.1 * x.1).sum::<f64>();
    println!("{NOME_PRODUCAO}: impressão {}", impressao_conjunto(&p));
    println!("tamanho efetivo {efetivo:.1}, maior peso {:.1}%", 100.0 * p.iter().map(|x| x.1).fold(0.0, f64::max) / soma);
    assert!(efetivo >= 23.0, "tamanho efetivo {efetivo:.1}");
    let mut cartas = [0u32; 13];
    for (f, _) in &p {
        for c in f {
            cartas[(c / 4) as usize] += 1;
        }
    }
    assert_eq!(cartas, [6; 13], "cartas por posto (2..A)");
    let todos: Vec<([u8; 3], f64)> = flops_canonicos().into_iter().map(|(f, w)| (f, f64::from(w))).collect();
    let posto = |c: char| "23456789TJQKA".find(c).unwrap() as u8;
    for r in 0..13u8 {
        let combos: Vec<(u8, u8)> = (0..4).flat_map(|a| (a + 1..4).map(move |b| (4 * r + a, 4 * r + b))).collect();
        let set = |fl: &[([u8; 3], f64)]| fracao(fl, &combos, |b| b[r as usize] > 0);
        let (real, nosso) = (set(&todos), set(&p));
        println!("set do par de posto {r}: {:.2}% (todos os flops {:.2}%)", 100.0 * nosso, 100.0 * real);
        assert!((nosso - real).abs() <= 0.015, "set do par de posto {r}: {:.2}% contra {:.2}%", 100.0 * nosso, 100.0 * real);
    }
    for nome in ["K8s", "K7s", "A5s", "A8s"] {
        let (alta, baixa) = (posto(nome.as_bytes()[0] as char), posto(nome.as_bytes()[1] as char));
        let combos: Vec<(u8, u8)> = (0..4).map(|s| (4 * alta + s, 4 * baixa + s)).collect();
        let kicker = |fl: &[([u8; 3], f64)]| fracao(fl, &combos, |b| b[baixa as usize] > 0 && b[alta as usize] == 0);
        let (real, nosso) = (kicker(&todos), kicker(&p));
        println!("par de kicker do {nome}: {:.2}% (todos os flops {:.2}%)", 100.0 * nosso, 100.0 * real);
        assert!((nosso - real).abs() <= 0.02, "par de kicker do {nome}: {:.2}% contra {:.2}%", 100.0 * nosso, 100.0 * real);
    }
}

#[test]
fn conjunto_recusa_o_que_nao_serve() {
    assert_eq!(texto_flop(&ler_flop("Kh7d2c").unwrap()), "Kh7d2c");
    assert!(ler_flop("7dKh2c").unwrap_err().contains("fora da ordem"));
    assert!(ler_flop("KhKh2c").is_err());
    let dois = |a: &str, b: &str, wa: f64, wb: f64| format!(r#"[{{"flop": "{a}", "peso": {wa}}}, {{"flop": "{b}", "peso": {wb}}}]"#);
    assert!(conjunto_do_json(&dois("Kh7d2c", "9h8h6c", 11_050.0, 11_050.0)).is_ok());
    assert!(conjunto_do_json(&dois("Kh7d2c", "Ks7d2c", 11_050.0, 11_050.0)).unwrap_err().contains("repetido"));
    assert!(conjunto_do_json(&dois("Kh7d2c", "9h8h6c", 1.0, 1.0)).unwrap_err().contains("somam"));
    assert!(conjunto_do_json(&dois("Kh7d2c", "9h8h6c", 22_100.0, 0.0)).unwrap_err().contains("peso"));
}

#[test]
fn subconjunto_equity() {
    let oop = combos_do_range(BB_DEFESA).unwrap();
    let ip = combos_do_range(BTN_OPEN).unwrap();
    // equity de cada flop canônico e média ponderada sobre todos e sobre os 25
    let todos = flops_canonicos();
    let (mut num, mut den) = (0.0, 0.0);
    for (f, w) in &todos {
        num += f64::from(*w) * equity_no_flop(&oop, &ip, *f);
        den += f64::from(*w);
    }
    let total = num / den;
    for (nome, s) in [("25 por textura", subconjunto(25)), ("15 por textura", subconjunto(15)), (NOME_PRODUCAO, flops_producao())] {
        let sub = s.iter().map(|(f, w)| w * equity_no_flop(&oop, &ip, *f)).sum::<f64>() / 22_100.0;
        println!("equity do BB contra o BTN: todos os flops {total:.4}, {nome} {sub:.4}");
        assert!((sub - total).abs() <= 0.01, "{nome}: erro {:.4}", sub - total);
    }
    for n in [13, 26, 39] {
        let s = subconjunto_equilibrado(n);
        let sub = s.iter().map(|(f, w)| w * equity_no_flop(&oop, &ip, *f)).sum::<f64>() / 22_100.0;
        println!("equity do BB contra o BTN: todos os flops {total:.4}, equilibrado de {n} {sub:.4}");
        assert!((sub - total).abs() <= 0.01, "equilibrado de {n}: erro {:.4}", sub - total);
    }
}

/// Conta direta, par a par, para conferir a varredura de `equity_no_flop`.
fn equity_direta(r1: &[(u8, u8, f64)], r2: &[(u8, u8, f64)], f: [u8; 3]) -> f64 {
    use solver_learnpoker::preflop::avaliador::forca_bruta;
    let (mut num, mut den) = (0.0, 0.0);
    for t in 0..52u8 {
        for r in t + 1..52 {
            if f.contains(&t) || f.contains(&r) {
                continue;
            }
            let board = [f[0], f[1], f[2], t, r];
            for &(a, b, w1) in r1 {
                for &(c, d, w2) in r2 {
                    let cartas = [a, b, c, d];
                    let repetida = (0..4).any(|i| (i + 1..4).any(|j| cartas[i] == cartas[j])) || cartas.iter().any(|x| board.contains(x));
                    if repetida {
                        continue;
                    }
                    let u = |x: u8| x as usize;
                    let fh = forca_bruta([u(a), u(b), u(f[0]), u(f[1]), u(f[2]), u(t), u(r)]);
                    let fv = forca_bruta([u(c), u(d), u(f[0]), u(f[1]), u(f[2]), u(t), u(r)]);
                    let x = if fh > fv { 1.0 } else if fh == fv { 0.5 } else { 0.0 };
                    num += w1 * w2 * x;
                    den += w1 * w2;
                }
            }
        }
    }
    num / den
}

#[test]
fn equity_flop_confere() {
    let c = |s: &str| carta(s).unwrap();
    let aa = [(c("Ah"), c("Ad"), 1.0)];
    let kk = [(c("Kh"), c("Kd"), 1.0)];
    let f = flop("7c2s3d");
    let e = equity_no_flop(&aa, &kk, f);
    assert!((e - equity_direta(&aa, &kk, f)).abs() < 1e-12, "{e}");
    // ranges com cartas em comum entre os dois lados e pesos diferentes
    let r1 = [(c("Ah"), c("Kh"), 1.0), (c("Qs"), c("Qd"), 0.5), (c("7h"), c("6h"), 0.25), (c("Ac"), c("Ad"), 1.0)];
    let r2 = [(c("Ah"), c("Ad"), 1.0), (c("Kh"), c("Qh"), 0.7), (c("Qc"), c("Qh"), 1.0), (c("9h"), c("8h"), 0.3)];
    for fl in ["Th9c2h", "QhJh5d", "AsKd7c"] {
        let f = flop(fl);
        let e = equity_no_flop(&r1, &r2, f);
        let d = equity_direta(&r1, &r2, f);
        assert!((e - d).abs() < 1e-12, "{fl}: varredura {e}, direta {d}");
    }
}

fn uns(lista: &[&str]) -> Vec<f64> {
    let mut v = vec![0.0; 169];
    for c in lista {
        v[classe(c).unwrap()] = 1.0;
    }
    v
}

fn spot_teste(arvore: ArvoreRealizacao, taxa: f64, teto: f64) -> SpotRealizacao {
    SpotRealizacao {
        familia: "TESTE".into(),
        pote: 55,
        stack: 975,
        ranges: [uns(&["AA", "KK", "QJs", "76s", "A5o"]), uns(&["KK", "QQ", "AKo", "98s", "T9o"])],
        arvore,
        precisao: 0.005,
        max_iteracoes: 200,
        epsilon: 0.01,
        rake_taxa: taxa,
        rake_teto: teto,
        max_comprimida_gb: 9.0,
    }
}

fn pasta(nome: &str) -> PathBuf {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(nome);
    let _ = std::fs::remove_dir_all(&p);
    p
}

#[test]
fn r_sem_apostas() {
    let flops = vec![(flop("Kh7d2c"), 1.0), (flop("9h8h6c"), 2.0)];
    let m = medir(&spot_teste(ArvoreRealizacao::sem_apostas(), 0.0, 0.0), &flops, &pasta("r1")).unwrap();
    let r: &FatoresFamilia = &m.fatores;
    for j in 0..2 {
        for h in 0..169 {
            assert!((r.r[j][h] - 1.0).abs() <= 1e-3, "sem rake, {} {}: {}", j, CLASSES[h], r.r[j][h]);
        }
    }
    let m = medir(&spot_teste(ArvoreRealizacao::sem_apostas(), 0.05, 1e9), &flops, &pasta("r2")).unwrap();
    for j in 0..2 {
        for h in 0..169 {
            assert!((m.fatores.r[j][h] - 0.95).abs() <= 1e-3, "5%, {} {}: {}", j, CLASSES[h], m.fatores.r[j][h]);
        }
    }
}

#[test]
fn epsilon() {
    let mut w = vec![0.0; 169];
    w[classe("AA").unwrap()] = 1.0;
    w[classe("72o").unwrap()] = 0.3333;
    let texto = range_para_solver(&w, 0.01);
    let r: postflop_solver::Range = texto.parse().unwrap();
    for a in 0..52u8 {
        for b in 0..a {
            let x = r.get_weight_by_cards(a, b);
            assert!(x >= 0.01 - 1e-6, "{a} {b}: {x}");
        }
    }
    assert_eq!(r.get_weight_by_cards(carta("Ah").unwrap(), carta("Ad").unwrap()), 1.0);
    assert!((r.get_weight_by_cards(carta("7h").unwrap(), carta("2d").unwrap()) - 0.3333).abs() < 1e-6);
    assert_eq!(texto.split(',').count(), 169);
    // um peso que some no ε continua de fora do mínimo
    assert!(texto.contains("KK:0.01"));
}

#[test]
fn retomada() {
    let flops = vec![(flop("Kh7d2c"), 1.0), (flop("As5s2d"), 1.0)];
    let s = spot_teste(ArvoreRealizacao::sem_apostas(), 0.05, 30.0);
    let p = pasta("retomada");
    let a = medir(&s, &flops, &p).unwrap();
    assert_eq!((a.solves, a.ja_feitos), (2, 0));
    // um .tmp largado por uma execução interrompida não conta como pronto
    std::fs::write(p.join("TESTE-lixo.tmp"), b"{").unwrap();
    let b = medir(&s, &flops, &p).unwrap();
    assert_eq!((b.solves, b.ja_feitos), (0, 2));
    let ja = serde_json::to_string(&a.fatores).unwrap();
    let jb = serde_json::to_string(&b.fatores).unwrap();
    assert_eq!(ja.as_bytes(), jb.as_bytes());
    // mudar a entrada muda o hash: resolve de novo
    let mut s2 = s.clone();
    s2.epsilon = 0.02;
    let c = medir(&s2, &flops, &p).unwrap();
    assert_eq!((c.solves, c.ja_feitos), (2, 0));
    // bruto corrompido é refeito
    let algum = std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()).find(|x| x.extension().is_some_and(|e| e == "json")).unwrap();
    std::fs::write(&algum, b"{\"hash\": \"x\"").unwrap();
    let d = medir(&s, &flops, &p).unwrap();
    assert_eq!(d.solves + d.ja_feitos, 2);
}

#[test]
fn nao_cabe() {
    let flops = vec![(flop("Kh7d2c"), 1.0)];
    let mut s = spot_teste(ArvoreRealizacao::sem_apostas(), 0.05, 30.0);
    s.max_comprimida_gb = 0.0;
    let p = pasta("nao-cabe");
    let e = match medir(&s, &flops, &p) {
        Err(e) => e,
        Ok(_) => panic!("deveria recusar o solve"),
    };
    assert!(e.starts_with("não cabe"), "{e}");
    // nada gravado: a próxima execução com memória suficiente resolve do zero
    assert!(std::fs::read_dir(&p).map(|d| d.count() == 0).unwrap_or(true));
}

/// Um lado do bruto com as somas espalhadas por três classes (só as somas contam para o ρ).
fn lado(parte: f64, peso: f64) -> SomaClasses {
    let mut c = SomaClasses { parte: vec![0.0; 169], eq: vec![0.0; 169], peso: vec![0.0; 169] };
    for (k, f) in [(0usize, 0.5), (40, 0.3), (168, 0.2)] {
        c.parte[k] = f * parte;
        c.peso[k] = f * peso;
    }
    c
}

fn bruto(oop: (f64, f64), ip: (f64, f64)) -> Bruto {
    Bruto {
        hash: String::new(),
        familia: "TESTE".into(),
        flop: String::new(),
        iteracoes: 0,
        exploitability_pct: 0.0,
        segundos: 0.0,
        memoria_gb: 0.0,
        memoria_comprimida_gb: 0.0,
        comprimida: false,
        pico_ram_gb: 0.0,
        oop: lado(oop.0, oop.1),
        ip: lado(ip.0, ip.1),
    }
}

/// ρ com somas de peso diferentes nos dois lados (cada um dividido pela sua), na média ponderada
/// dos flops; o flop sem peso fica de fora; acima de 1 é limitado com aviso; sem peso nenhum, 1.
#[test]
fn rho_do_spot_conta() {
    let s = spot_teste(ArvoreRealizacao::sem_apostas(), 0.05, 1e9); // pote 55
    let f = |w: f64| (flop("Kh7d2c"), w);
    // flop 1: 60/2 + 72/4 = 48; flop 2: 10/0,5 + 90/3 = 50; flop 3 sem peso de um lado
    let brutos = vec![bruto((60.0, 2.0), (72.0, 4.0)), bruto((10.0, 0.5), (90.0, 3.0)), bruto((99.0, 0.0), (99.0, 1.0))];
    let mut avisos = Vec::new();
    let rho = rho_do_spot(&s, &[f(1.0), f(3.0), f(5.0)], &brutos, &mut avisos);
    let esperado = (48.0 / 55.0 + 3.0 * 50.0 / 55.0) / 4.0;
    assert!((rho - esperado).abs() < 1e-12, "{rho} contra {esperado}");
    assert!((rho - 0.9).abs() < 1e-12);
    assert!(avisos.is_empty(), "{avisos:?}");
    // acima do pote: limitado a 1, com aviso
    let rho = rho_do_spot(&s, &[f(1.0)], &[bruto((40.0, 1.0), (30.0, 1.0))], &mut avisos);
    assert_eq!(rho, 1.0);
    assert!(avisos.iter().any(|a| a.contains("fora de [0, 1]")), "{avisos:?}");
    // sem peso nenhum: 1, com aviso
    let mut avisos = Vec::new();
    assert_eq!(rho_do_spot(&s, &[f(1.0)], &[bruto((1.0, 0.0), (1.0, 0.0))], &mut avisos), 1.0);
    assert!(avisos.iter().any(|a| a.contains("sem peso")), "{avisos:?}");
}

/// ρ num spot com apostas: o jogo pós-flop é de soma constante em cada folha (o pote menos o
/// rake), então sem rake ρ = 1 qualquer que seja a estratégia; com 5% sem teto o rake sai do
/// pote final, maior que o do flop quando há aposta, e ρ fica abaixo de 0,95. Os fatores guardam o
/// ρ dos brutos.
#[test]
fn rho_com_apostas() {
    let flops = vec![(flop("9h8h6c"), 1.0)];
    // stack curto (SPR perto de 1): a árvore com apostas fica pequena; a soma constante vale para
    // qualquer estratégia, então poucas iterações bastam
    let spot = |taxa: f64, teto: f64| SpotRealizacao {
        stack: 80,
        max_iteracoes: 20,
        ..spot_teste(ArvoreRealizacao::p6(), taxa, teto)
    };
    let s0 = spot(0.0, 0.0);
    let sem_rake = medir(&s0, &flops, &pasta("rho-apostas-0")).unwrap();
    let mut avisos = Vec::new();
    let rho0 = rho_do_spot(&s0, &flops, &sem_rake.brutos, &mut avisos);
    println!("com apostas, sem rake: ρ = 1 {:+.3e}", rho0 - 1.0);
    assert!((rho0 - 1.0).abs() < 1e-6, "{rho0}");
    assert_eq!(sem_rake.fatores.rho, Some(rho0));
    let s = spot(0.05, 1e9);
    let com_rake = medir(&s, &flops, &pasta("rho-apostas-5")).unwrap();
    let rho5 = rho_do_spot(&s, &flops, &com_rake.brutos, &mut avisos);
    println!("com apostas, 5% sem teto: ρ = {rho5:.6}");
    assert!(rho5 < 0.95 - 1e-3 && rho5 > 0.5, "{rho5}");
    assert_eq!(com_rake.fatores.rho, Some(rho5));
    assert!(avisos.is_empty(), "{avisos:?}");
}
