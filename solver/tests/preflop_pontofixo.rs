//! Laço de ponto fixo: ranges das folhas, mudança entre soluções, convergência e retomada.

use solver_learnpoker::preflop::arvore::{achar_folha, achar_id, achar_no, ler_config, montar_arvore, Arvore};
use solver_learnpoker::preflop::classes::{classe, n_combos};
use solver_learnpoker::preflop::equity::{caminho_equity_hu, carta, ler_equity_hu, EquityHu};
use solver_learnpoker::preflop::jogo::uniforme;
use solver_learnpoker::preflop::pontofixo::{
    convergiu, convergiu_com_alarme, folhas_representantes, gerar_curados, ler_curados, ler_solucao, mudanca, mudanca_com_ev, ranges_da_folha,
    rodar, ParametrosLaco, MAX_EXCESSO_BB100,
};
use solver_learnpoker::preflop::realizacao::ArvoreRealizacao;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn arvore(nome: &str) -> Arvore {
    montar_arvore(&ler_config(&raiz().join("preflop/config").join(nome)).unwrap()).unwrap()
}

fn hu() -> &'static EquityHu {
    static T: OnceLock<EquityHu> = OnceLock::new();
    T.get_or_init(|| ler_equity_hu(&caminho_equity_hu()).expect("rode `preflop-equity`"))
}

fn c(nome: &str) -> usize {
    classe(nome).unwrap()
}

fn flop(s: &str) -> [u8; 3] {
    let mut f = [carta(&s[0..2]).unwrap(), carta(&s[2..4]).unwrap(), carta(&s[4..6]).unwrap()];
    f.sort_unstable_by(|a, b| b.cmp(a));
    f
}

#[test]
fn ranges_da_folha_produto() {
    let a = arvore("teste-hu-20bb.json");
    let mut e = uniforme(&a);
    // SB abre com frequência crescente na classe; BB paga com frequência decrescente
    let raiz_sb = achar_no(&a, "", "SB").unwrap();
    let bb = achar_no(&a, "SB raise 2.5", "BB").unwrap();
    for h in 0..169 {
        let x = h as f32 / 168.0;
        e.por_no[raiz_sb][h] = 0.5 * (1.0 - x); // fold
        e.por_no[raiz_sb][169 + h] = 0.5 * (1.0 - x); // limp
        e.por_no[raiz_sb][2 * 169 + h] = x; // raise
        e.por_no[bb][h] = 0.2; // fold
        e.por_no[bb][169 + h] = 0.8 * (1.0 - x); // call
        e.por_no[bb][2 * 169 + h] = 0.8 * x; // 3-bet
    }
    let f = achar_folha(&a, "SB raise 2.5, BB call").unwrap();
    let [oop, ip] = ranges_da_folha(&a, &e, f).unwrap();
    // no heads-up o BB fala primeiro no flop
    for h in 0..169 {
        let x = f64::from(h as f32 / 168.0);
        assert!((oop[h] - f64::from(0.8 * (1.0 - h as f32 / 168.0))).abs() < 1e-7, "BB {h}");
        assert!((ip[h] - x).abs() < 1e-6, "SB {h}");
    }
    // o 3-bet pago: SB raise (x) e call (1/3); BB 3-bet (0,8 x)
    let f = achar_folha(&a, "SB raise 2.5, BB raise 7.5, SB call").unwrap();
    let [oop, ip] = ranges_da_folha(&a, &e, f).unwrap();
    let h = c("AKs");
    let x = f64::from(h as f32 / 168.0);
    assert!((oop[h] - 0.8 * x).abs() < 1e-6);
    assert!((ip[h] - x / 3.0).abs() < 1e-6);
    // folha de fold e pote a 3 não têm range de flop heads-up
    assert!(ranges_da_folha(&a, &e, achar_folha(&a, "SB raise 2.5").unwrap()).is_err());
    let seis = arvore("6max.json");
    let f3 = achar_folha(&seis, "UTG raise 2.5, HJ call, BB call").unwrap();
    assert!(ranges_da_folha(&seis, &uniforme(&seis), f3).is_err());
}

#[test]
fn mudanca_conta() {
    let a = arvore("teste-hu-20bb.json");
    let antes = uniforme(&a);
    let mut depois = antes.clone();
    let raiz_sb = 0;
    // AA no RFI do SB: fold 1/3 -> 0, raise 1/3 -> 2/3 (alcance 1)
    let aa = c("AA");
    depois.por_no[raiz_sb][aa] = 0.0;
    depois.por_no[raiz_sb][2 * 169 + aa] = 2.0 / 3.0;
    let m = mudanca(&a, &antes, &depois, &[raiz_sb]);
    assert!((m.max_classe - 1.0 / 3.0).abs() < 1e-6, "{m:?}");
    assert_eq!(m.no_pior, "hu-20bb:|SB");
    assert_eq!(m.classe_pior, "AA fold");
    // no range: 6 combos de 1326 mudam 1/3
    assert!((m.max_range - 6.0 / 1326.0 / 3.0).abs() < 1e-7, "{m:?}");
    assert!(!convergiu(&m));
    // uma classe que não chega ao nó não conta: 72o nunca abre, e muda no nó do 3-bet
    let o72 = c("72o");
    let mut a2 = antes.clone();
    a2.por_no[raiz_sb][o72] = 1.0;
    a2.por_no[raiz_sb][169 + o72] = 0.0;
    a2.por_no[raiz_sb][2 * 169 + o72] = 0.0;
    let mut d2 = a2.clone();
    let tres = achar_no(&a, "SB raise 2.5, BB raise 7.5", "SB").unwrap();
    d2.por_no[tres][o72] = 1.0;
    d2.por_no[tres][169 + o72] = 0.0;
    d2.por_no[tres][2 * 169 + o72] = 0.0;
    let m = mudanca(&a, &a2, &d2, &[raiz_sb, tres]);
    assert_eq!(m.max_classe, 0.0, "{m:?}");
    assert_eq!(m.max_range, 0.0);
    assert!(convergiu(&m));
    // mudança pequena em todas as classes: dentro do Δ por classe do critério antigo, fora no range
    let mut d3 = antes.clone();
    for h in 0..169 {
        d3.por_no[raiz_sb][h] -= 0.05;
        d3.por_no[raiz_sb][2 * 169 + h] += 0.05;
    }
    let m = mudanca(&a, &antes, &d3, &[raiz_sb]);
    assert!((m.max_classe - 0.05).abs() < 1e-6);
    assert!((m.max_range - 0.05).abs() < 1e-6);
    assert!(!convergiu(&m));
    let _ = n_combos(aa);
}

/// Critério de parada de 25/12 (no lugar do Δ do range por classe): média por nó ≤ 0,02 e, nas mãos não
/// indiferentes (folga de EV > 0,05 bb entre as duas melhores ações), a maior mudança ≤ 0,10.
#[test]
fn criterio_de_parada() {
    let a = arvore("teste-hu-20bb.json");
    let antes = uniforme(&a);
    let raiz_sb = 0;
    let (q5, aa) = (c("55"), c("AA"));
    // 55 troca 0,30 de fold para raise: muda muito, mas a média do nó é 6/1326 · 0,3
    let mut depois = antes.clone();
    depois.por_no[raiz_sb][q5] -= 0.30;
    depois.por_no[raiz_sb][2 * 169 + q5] += 0.30;
    let ev = |folga: f64| -> Vec<Vec<f64>> {
        // fold 0, limp −1, raise = folga (a classe 55); as outras classes com folga 1 bb
        let mut v = vec![vec![0.0; 169], vec![-1.0; 169], vec![1.0; 169]];
        v[2][q5] = folga;
        v
    };
    let mut evs = std::collections::BTreeMap::new();
    // 55 indiferente (folga 0,03 bb): não trava
    evs.insert(raiz_sb, ev(0.03));
    let m = mudanca_com_ev(&a, &antes, &depois, &[raiz_sb], &evs);
    assert!((m.max_classe - 0.30).abs() < 1e-6 && m.max_classe_decidida < 1e-6, "{m:?}");
    assert!((m.max_media_no - 6.0 / 1326.0 * 0.30).abs() < 1e-6, "{m:?}");
    assert!(convergiu(&m));
    // 55 com folga de 0,2 bb: a mudança conta e passa de 0,10
    evs.insert(raiz_sb, ev(0.2));
    let m = mudanca_com_ev(&a, &antes, &depois, &[raiz_sb], &evs);
    assert!((m.max_classe_decidida - 0.30).abs() < 1e-6, "{m:?}");
    assert_eq!(m.classe_pior_decidida, "55 fold");
    assert!(!convergiu(&m));
    // todas as classes mudam 0,03: nenhuma passa de 0,10, mas a média do nó passa de 0,02
    let mut d = antes.clone();
    for h in 0..169 {
        d.por_no[raiz_sb][h] -= 0.03;
        d.por_no[raiz_sb][2 * 169 + h] += 0.03;
    }
    let m = mudanca_com_ev(&a, &antes, &d, &[raiz_sb], &evs);
    assert!((m.max_media_no - 0.03).abs() < 1e-6 && m.max_classe_decidida <= 0.10, "{m:?}");
    assert_eq!(m.no_pior_media, "hu-20bb:|SB");
    assert!(!convergiu(&m));
    // 0,015 em todas: converge
    let mut d = antes.clone();
    for h in 0..169 {
        d.por_no[raiz_sb][h] -= 0.015;
        d.por_no[raiz_sb][2 * 169 + h] += 0.015;
    }
    assert!(convergiu(&mudanca_com_ev(&a, &antes, &d, &[raiz_sb], &evs)));
    let _ = aa;
}

fn parametros(pasta: &Path) -> ParametrosLaco {
    let mut p = ParametrosLaco::producao(raiz().join("preflop/config/teste-hu-20bb.json"), &raiz(), "hu-20bb");
    p.flops = vec![(flop("Kh7d2c"), 1.0), (flop("9h8h6c"), 2.0)];
    p.arvore_pos = Some(ArvoreRealizacao::sem_apostas());
    p.max_iter_pos = 200;
    p.max_iter = 5000;
    p.pasta_saida = pasta.join("saida");
    p.pasta_realizacao = pasta.join("realizacao/hu-20bb");
    p
}

fn pasta(nome: &str) -> PathBuf {
    let p = Path::new(env!("CARGO_TARGET_TMPDIR")).join(nome);
    let _ = std::fs::remove_dir_all(&p);
    p
}

/// Sem apostas no pós-flop, R não depende dos ranges (0,95 com o rake de 5%): a rodada 1 mede
/// R, a 2 mede o mesmo R e a solução não muda.
#[test]
fn converge_em_duas() {
    let dir = pasta("pontofixo-converge");
    let p = parametros(&dir);
    let r = rodar(&p, hu(), None, &mut |l| println!("{l}")).unwrap();
    assert!(r.convergiu, "{:?}", r.avisos);
    assert_eq!(r.solucoes.len(), 3, "r0, r1 e r2");
    let s1 = ler_solucao(&r.solucoes[1]).unwrap();
    let s2 = ler_solucao(&r.solucoes[2]).unwrap();
    assert_eq!(s1.convergiu, Some(false), "a semente (OOP 0,85) e R = 0,95 dão soluções diferentes");
    assert_eq!(s2.convergiu, Some(true));
    assert!(s2.mudanca.as_ref().unwrap().max_classe < 1e-3, "{:?}", s2.mudanca);
    assert!(s2.soma_bb100 <= 0.5);
    // heads-up: o card removal é exato e a soma fecha, com o R da rodada e o rake pós-flop (ρ)
    assert!(s2.lacuna_conservacao_bb100.abs() < 1e-4, "{}", s2.lacuna_conservacao_bb100);
    assert!(s2.lacuna_r1_bb100.abs() < 1e-4, "{}", s2.lacuna_r1_bb100);
    // a diferença é feita antes de gravar e os três números são lidos de volta do JSON um a um: o
    // último bit pode não fechar (0,3504336917377532 contra 0,35043369173775324)
    assert!((s2.excesso_realizacao_bb100 - (s2.lacuna_conservacao_bb100 - s2.lacuna_r1_bb100)).abs() < 1e-12);
    assert!(r.avisos.iter().all(|a| !a.contains("excesso")), "{:?}", r.avisos);
    // R medido = 0,95 em todas as famílias e classes
    for fam in ["HU-limp", "HU-limp-raise", "HU-raise", "HU-3bet"] {
        let t = std::fs::read_to_string(p.pasta_realizacao.join("r2").join(format!("{fam}.json"))).unwrap();
        let v: serde_json::Value = serde_json::from_str(&t).unwrap();
        for k in 0..2 {
            for x in v["r"][k].as_array().unwrap() {
                assert!((x.as_f64().unwrap() - 0.95).abs() < 1e-3, "{fam}: {x}");
            }
        }
        // ρ: os dois levam juntos 95% do pote (o rake de 5% abaixo do teto)
        assert!((v["rho"].as_f64().unwrap() - 0.95).abs() < 1e-3, "{fam}: ρ {}", v["rho"]);
        // o final/ diz a procedência, com os nomes que o app lê (fonte, hashConfig, rodada)
        let t = std::fs::read_to_string(p.pasta_realizacao.join("final").join(format!("{fam}.json"))).unwrap();
        let v: serde_json::Value = serde_json::from_str(&t).unwrap();
        assert_eq!(v["fonte"], "solver", "{fam}");
        assert_eq!(v["hashConfig"].as_str(), Some(s2.hash_config.as_str()), "{fam}");
        assert_eq!(v["rodada"], 2, "{fam}");
        // e o R é o da r2
        let r2: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(p.pasta_realizacao.join("r2").join(format!("{fam}.json"))).unwrap()).unwrap();
        assert_eq!(v["r"], r2["r"], "{fam}");
    }
    // a final é a cópia da r2
    assert!(std::fs::read(&r.final_).unwrap() == std::fs::read(p.pasta_saida.join("teste-hu-20bb-final.json")).unwrap());
    // os spots da r0 e da r1 foram gravados
    assert!(p.pasta_saida.join("teste-hu-20bb-r0-spots.json").exists());
    assert!(p.pasta_saida.join("teste-hu-20bb-r1-spots.json").exists());
}

/// O alarme de conservação: com o teto abaixo de qualquer excesso (negativo: nem o zero passa) a
/// estratégia para de mudar na rodada 2, mas a rodada não converge; o aviso sai para cada solução,
/// a amortecida da última rodada inclusive.
#[test]
fn excesso_impede_convergir() {
    let dir = pasta("pontofixo-excesso");
    let mut p = parametros(&dir);
    p.max_excesso_bb100 = -1.0;
    p.ate_rodada = 2;
    p.max_rodadas = 2;
    let r = rodar(&p, hu(), None, &mut |l| println!("{l}")).unwrap();
    assert!(!r.convergiu, "{:?}", r.avisos);
    let s2 = ler_solucao(&r.solucoes[2]).unwrap();
    let m = s2.mudanca.clone().unwrap();
    assert!(convergiu(&m), "sem o alarme a rodada 2 convergiria: {m:?}");
    assert_eq!(s2.convergiu, Some(false));
    for nome in ["r0", "r1", "r2", "r2-amortecida"] {
        assert!(r.avisos.iter().any(|a| a.starts_with(&format!("{nome}: excesso de realização"))), "{nome}: {:?}", r.avisos);
    }
    assert!(r.final_.ends_with("teste-hu-20bb-r2-amortecida.json"), "{}", r.final_.display());
    // o critério com o teto da produção
    assert!(convergiu_com_alarme(&m, 0.99, MAX_EXCESSO_BB100));
    assert!(convergiu_com_alarme(&m, -0.99, MAX_EXCESSO_BB100));
    assert!(!convergiu_com_alarme(&m, 1.01, MAX_EXCESSO_BB100));
    assert!(!convergiu_com_alarme(&m, -1.01, MAX_EXCESSO_BB100));
    assert!(!convergiu_com_alarme(&m, f64::NAN, MAX_EXCESSO_BB100));
}

#[test]
fn retoma() {
    let dir = pasta("pontofixo-retoma");
    let p = parametros(&dir);
    let a = rodar(&p, hu(), None, &mut |_| {}).unwrap();
    assert!(a.solves_preflop >= 3 && a.solves_pos > 0);
    let final_a = std::fs::read(&a.final_).unwrap();
    // de novo: nada a resolver
    let b = rodar(&p, hu(), None, &mut |_| {}).unwrap();
    assert_eq!((b.solves_preflop, b.solves_pos), (0, 0));
    assert_eq!(b.ja_feitos_pos, a.solves_pos + a.ja_feitos_pos);
    assert!(std::fs::read(&b.final_).unwrap() == final_a, "a final mudou sem nada a resolver");
    // interrompida antes de gravar a r2: só o pré-flop da r2 é refeito, com os mesmos bytes
    std::fs::remove_file(&a.solucoes[2]).unwrap();
    std::fs::write(a.solucoes[2].with_extension("tmp"), b"{").unwrap();
    let c = rodar(&p, hu(), None, &mut |_| {}).unwrap();
    assert_eq!((c.solves_preflop, c.solves_pos), (1, 0));
    assert!(std::fs::read(&c.final_).unwrap() == final_a, "a r2 resolvida de novo não deu os mesmos bytes");
}

/// O conjunto de flops entra no hash da config: a mesma config com outro conjunto não reaproveita a
/// solução gravada (nem a r0) e a solução diz o conjunto.
#[test]
fn conjunto_de_flops_no_hash_da_config() {
    let dir = pasta("pontofixo-conjunto");
    let mut p = parametros(&dir);
    p.ate_rodada = 0;
    p.nome_flops = "teste-a".into();
    let a = rodar(&p, hu(), None, &mut |_| {}).unwrap();
    let sa = ler_solucao(&a.final_).unwrap();
    assert!(sa.conjunto_flops.as_deref().unwrap().starts_with("2 flops (teste-a, impressão "), "{:?}", sa.conjunto_flops);
    p.flops = vec![(flop("Kh7d2c"), 2.0), (flop("9h8h6c"), 1.0)];
    p.nome_flops = "teste-b".into();
    let b = rodar(&p, hu(), None, &mut |_| {}).unwrap();
    let sb = ler_solucao(&b.final_).unwrap();
    assert_ne!(sa.hash_config, sb.hash_config, "só os pesos mudaram, e o hash tem de mudar");
    assert_eq!(b.solves_preflop, 1, "a r0 do outro conjunto é resolvida de novo");
}

#[test]
fn curados() {
    for nome in ["6max", "9max"] {
        let a = arvore(&format!("{nome}.json"));
        let caminho = raiz().join(format!("preflop/config/nos-curados-{nome}.json"));
        let arquivo: Vec<String> = serde_json::from_str(&std::fs::read_to_string(&caminho).unwrap()).unwrap();
        assert_eq!(arquivo, gerar_curados(&a), "{nome}: rode `preflop-resolver --config preflop/config/{nome}.json --curados`");
        let nos = ler_curados(&a, &caminho).unwrap();
        println!("{nome}: {} nós curados", nos.len());
        for id in &arquivo {
            achar_id(&a, id).unwrap();
        }
    }
    let a = arvore("6max.json");
    let ids = gerar_curados(&a);
    for id in [
        "6max:|UTG",
        "6max:|SB",
        "6max:UTG raise 2.5|HJ",
        "6max:SB raise 3.0|BB",
        "6max:CO raise 2.5, BTN raise 8.5|CO",
        "6max:BTN raise 2.5, BB raise 10.0, BTN raise 23.0|BB",
        "6max:HJ raise 2.5, CO call|BTN",
        "6max:CO raise 2.5, BTN call|SB",
        "6max:CO raise 2.5, BTN call|BB",
        "6max:SB limp 1.0|BB",
        "6max:SB limp 1.0, BB raise 3.5|SB",
    ] {
        assert!(ids.iter().any(|x| x == id), "falta {id}");
    }
    assert_eq!(ids.len(), 5 + 15 + 15 + 15 + 3 + 2);
}

#[test]
fn representantes() {
    for nome in ["6max", "9max"] {
        let a = arvore(&format!("{nome}.json"));
        let r = folhas_representantes(&a, &uniforme(&a)).unwrap();
        assert_eq!(r.len(), if nome == "6max" { 18 } else { 5 });
    }
    // nos formatos de teste, uma folha por família
    let a = arvore("teste-hu-20bb.json");
    let r = folhas_representantes(&a, &uniforme(&a)).unwrap();
    let fams: Vec<&str> = r.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(fams, ["HU-3bet", "HU-limp", "HU-limp-raise", "HU-raise"]);
}
