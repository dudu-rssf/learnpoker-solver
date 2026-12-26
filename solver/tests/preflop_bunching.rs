//! Bunching (o card removal entre os adversários) e o all-in a 3, contra o modelo exato a 3
//! jogadores: a distribuição conjunta das três mãos (`trios` de `equity-3.bin`, sem carta
//! repetida), em que todos veem a mesma probabilidade de cada folha e a soma dos EVs é menos o
//! rake por construção.
//!
//! Configs: `teste-3max-pushfold-10bb.json` (BTN, SB e BB a 10 bb, só push ou fold, com rake) e
//! `teste-3max-100bb.json` (a árvore do 6-max com 3 jogadores). R = 1 e m = 1 em tudo (o exato
//! não tem realização).
//!
//! Referência do push/fold a 3: `tests/dados/3max-pushfold-exato.json`, o equilíbrio do jogo
//! exato resolvido pelo DCFR em Python de `preflop/investigacao/lacuna` (`exato3pf.py`).
//!
//! Precisa das tabelas `equity-hu.bin` e `equity-3.bin` (`preflop-equity` e `preflop-equity --tres`).

use solver_learnpoker::preflop::arvore::{achar_folha, achar_no, ler_config, montar_arvore, Arvore, Filho, Tipo};
use solver_learnpoker::preflop::cfr::{resolver, valores, Estrategia, JogoAbstrato};
use solver_learnpoker::preflop::classes::{classe, n_combos};
use solver_learnpoker::preflop::equity::{caminho_equity_hu, ler_equity_hu, EquityHu};
use solver_learnpoker::preflop::equity3::{caminho_equity3, idx, ler_equity3, Equity3};
use solver_learnpoker::preflop::folhas::{constante, rake_allin};
use solver_learnpoker::preflop::jogo::{uniforme, JogoPreflop};
use solver_learnpoker::preflop::pontofixo::{lacuna_conservacao, lacuna_conservacao_modelo};
use std::path::Path;
use std::sync::OnceLock;

const N: usize = 169;

fn arvore(nome: &str) -> Arvore {
    let caminho = Path::new(env!("CARGO_MANIFEST_DIR")).join("preflop/config").join(nome);
    montar_arvore(&ler_config(&caminho).unwrap()).unwrap()
}

fn hu() -> &'static EquityHu {
    static T: OnceLock<EquityHu> = OnceLock::new();
    T.get_or_init(|| ler_equity_hu(&caminho_equity_hu()).expect("rode `preflop-equity`"))
}

fn tres() -> &'static Equity3 {
    static T: OnceLock<Equity3> = OnceLock::new();
    T.get_or_init(|| ler_equity3(&caminho_equity3()).expect("rode `preflop-equity --tres`"))
}

fn exato() -> &'static Exato3 {
    static T: OnceLock<Exato3> = OnceLock::new();
    T.get_or_init(|| Exato3::novo(tres()))
}

// ---------- o jogo exato a 3 ----------

/// `j[(h·N + x)·N + y]`: probabilidade conjunta das três classes (h, x, y) sem carta repetida
/// (simétrica nas três); `je` = `j` vezes a equity a 3 de h.
struct Exato3 {
    j: Vec<f64>,
    je: Vec<f64>,
}

impl Exato3 {
    fn novo(e3: &Equity3) -> Self {
        let total: f64 = e3.trios.iter().map(|&t| f64::from(t)).sum();
        let j: Vec<f64> = e3.trios.iter().map(|&t| f64::from(t) / total).collect();
        let je = (0..N * N * N).map(|i| j[i] * f64::from(e3.eq[i][0])).collect();
        Exato3 { j, je }
    }

    /// `m[h·N + x] = Σ_y t[h][x][y] b(y)`.
    fn m(t: &[f64], b: &[f64]) -> Vec<f64> {
        let mut m = vec![0.0; N * N];
        for (hx, out) in m.iter_mut().enumerate() {
            let lin = &t[hx * N..(hx + 1) * N];
            *out = lin.iter().zip(b).map(|(p, q)| p * q).sum();
        }
        m
    }

    /// Vetor da folha para o jogador `p` (sobre a mão dele), com os alcances dos outros dois:
    /// `Σ_{x,y} J(h,x,y) π_a(x) π_b(y) · pagamento(h,x,y)`, já com a probabilidade de h.
    fn folha(&self, a: &Arvore, k: usize, p: usize, alc: &[Vec<f64>]) -> Vec<f64> {
        let f = &a.folhas[k];
        let (o1, o2) = match p {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        let (pa, pb) = (&alc[o1], &alc[o2]);
        let inv = f64::from(f.investido[p]) / 10.0;
        let pote = f64::from(f.pote) / 10.0;
        let mb = Self::m(&self.j, pb);
        let s0: Vec<f64> = (0..N).map(|h| (0..N).map(|x| pa[x] * mb[h * N + x]).sum()).collect();
        let (ativos, k_pote): (Vec<usize>, f64) = match &f.tipo {
            Tipo::Fold { vencedor } => {
                let c = if *vencedor == p { pote - inv } else { -inv };
                return s0.iter().map(|s| c * s).collect();
            }
            Tipo::AllIn { jogadores } => (jogadores.clone(), pote - rake_allin(&a.config, f.pote) / 10.0),
            Tipo::Flop { jogadores, .. } => (jogadores.clone(), pote),
        };
        if !ativos.contains(&p) {
            return s0.iter().map(|s| -inv * s).collect();
        }
        let eq = |h: usize, v: usize| hu().eq_f64(h, v);
        match ativos.len() {
            2 if ativos.contains(&o1) => {
                (0..N).map(|h| (0..N).map(|x| pa[x] * mb[h * N + x] * (k_pote * eq(h, x) - inv)).sum()).collect()
            }
            2 => {
                let ma = Self::m(&self.j, pa);
                (0..N).map(|h| (0..N).map(|y| pb[y] * ma[h * N + y] * (k_pote * eq(h, y) - inv)).sum()).collect()
            }
            _ => {
                let me = Self::m(&self.je, pb);
                (0..N).map(|h| (0..N).map(|x| pa[x] * (k_pote * me[h * N + x] - inv * mb[h * N + x])).sum()).collect()
            }
        }
    }

    /// (EV, valor da melhor resposta) do jogador `p` na raiz, em bb por mão.
    fn ev_e_br(&self, a: &Arvore, e: &Estrategia, p: usize) -> (f64, f64) {
        fn rec(ex: &Exato3, a: &Arvore, e: &Estrategia, p: usize, f: Filho, alc: &mut Vec<Vec<f64>>) -> (Vec<f64>, Vec<f64>) {
            match f {
                Filho::Folha(k) => {
                    let v = ex.folha(a, k, p, alc);
                    (v.clone(), v)
                }
                Filho::No(i) => {
                    let no = &a.nos[i];
                    let s = &e.por_no[i];
                    let (mut fixa, mut br) = (vec![0.0; N], vec![f64::NEG_INFINITY; N]);
                    if no.jogador != p {
                        br = vec![0.0; N];
                    }
                    for (ac, &fi) in no.filhos.iter().enumerate() {
                        if no.jogador == p {
                            let (vf, vb) = rec(ex, a, e, p, fi, alc);
                            for h in 0..N {
                                fixa[h] += f64::from(s[ac * N + h]) * vf[h];
                                br[h] = br[h].max(vb[h]);
                            }
                        } else {
                            let antes = alc[no.jogador].clone();
                            for h in 0..N {
                                alc[no.jogador][h] *= f64::from(s[ac * N + h]);
                            }
                            let (vf, vb) = rec(ex, a, e, p, fi, alc);
                            alc[no.jogador] = antes;
                            for h in 0..N {
                                fixa[h] += vf[h];
                                br[h] += vb[h];
                            }
                        }
                    }
                    (fixa, br)
                }
            }
        }
        let mut alc = vec![vec![1.0; N]; 3];
        let (f, b) = rec(self, a, e, p, Filho::No(0), &mut alc);
        (f.iter().sum(), b.iter().sum())
    }
}

fn r1(a: &Arvore) -> solver_learnpoker::preflop::folhas::Realizacao {
    constante(a, 1.0, 1.0)
}

/// Estratégia que depende da mão (a do teste `conservacao` de `preflop_folhas.rs`).
fn artificial(a: &Arvore) -> Estrategia {
    let mut e = uniforme(a);
    for (i, no) in a.nos.iter().enumerate() {
        let na = no.acoes.len();
        for h in 0..N {
            let x = (h as f32 + 0.5) / N as f32;
            for k in 0..na {
                e.por_no[i][k * N + h] = if k == 0 { x } else { (1.0 - x) / (na - 1) as f32 };
            }
        }
    }
    e
}

/// Resolve com o motor (R = 1) até `alvo` bb/100.
fn resolvida(a: &Arvore, max_iter: u32, alvo: f64) -> Estrategia {
    let r = r1(a);
    let j = JogoPreflop::novo(a, hu(), Some(tres()), &r).unwrap();
    let (e, rel) = resolver(&j, max_iter, alvo, &[]);
    println!("{}: {} iterações, {:.4} bb/100, {:.1} s", a.config.formato, rel.iteracoes, rel.soma_bb100, rel.segundos);
    assert!(rel.soma_bb100 <= alvo, "{rel:?}");
    e
}

fn freq_total(a: &Arvore, e: &Estrategia, i: usize, chegada: &[f64]) -> Vec<f64> {
    let na = a.nos[i].acoes.len();
    let w: Vec<f64> = (0..N).map(|h| n_combos(h) as f64 * chegada[h]).collect();
    let tot: f64 = w.iter().sum();
    (0..na).map(|k| (0..N).map(|h| f64::from(e.por_no[i][k * N + h]) * w[h]).sum::<f64>() / tot).collect()
}

/// Alcance próprio do jogador da vez em cada nó (produto da estratégia dele no caminho).
fn chegada(a: &Arvore, e: &Estrategia) -> Vec<Vec<f64>> {
    let mut out = vec![Vec::new(); a.nos.len()];
    fn rec(a: &Arvore, e: &Estrategia, i: usize, alc: &mut Vec<Vec<f64>>, out: &mut [Vec<f64>]) {
        let no = &a.nos[i];
        out[i] = alc[no.jogador].clone();
        for (k, &f) in no.filhos.iter().enumerate() {
            if let Filho::No(c) = f {
                let antes = alc[no.jogador].clone();
                for h in 0..N {
                    alc[no.jogador][h] *= f64::from(e.por_no[i][k * N + h]);
                }
                rec(a, e, c, alc, out);
                alc[no.jogador] = antes;
            }
        }
    }
    let mut alc = vec![vec![1.0; N]; a.n_jogadores()];
    rec(a, e, 0, &mut alc, &mut out);
    out
}

// ---------- all-in a 3 ----------

/// No all-in a 3 cada um leva a equity a 3 do pote líquido (antes: eq_hu contra um só × o pote
/// inteiro, e a soma das partes passava do pote).
#[test]
fn allin_a_tres_divide_o_pote() {
    let a = arvore("teste-3max-pushfold-10bb.json");
    let r = r1(&a);
    let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
    let f = achar_folha(&a, "BTN allin 10.0, SB call, BB call").unwrap();
    let liquido = f64::from(a.folhas[f].pote) / 10.0 - rake_allin(&a.config, a.folhas[f].pote) / 10.0;
    // pote 30 bb, rake 5% (1,5 bb, abaixo do teto de 3)
    assert!((liquido - 28.5).abs() < 1e-12);
    let maos = ["AA", "KK", "QQ"];
    let mut alc = vec![vec![0.0; N]; 3];
    for (p, m) in maos.iter().enumerate() {
        alc[p][classe(m).unwrap()] = 1.0;
    }
    let mut soma = 0.0;
    for (p, m) in maos.iter().enumerate() {
        let h = classe(m).unwrap();
        let mut out = vec![0.0; N];
        j.valor_folha(f, p, &alc, &mut out);
        // tira a probabilidade das outras duas classes dada a de p (o que a folha já pondera)
        let norma: f64 = {
            let t = &tres().trios;
            let os: Vec<usize> = (0..3).filter(|&o| o != p).map(|o| classe(maos[o]).unwrap()).collect();
            let tot: f64 = (0..N * N).map(|k| f64::from(t[h * N * N + k])).sum();
            f64::from(t[idx(h, os[0], os[1])]) / tot
        };
        let parte = out[h] / norma + 10.0;
        let os: Vec<usize> = (0..3).filter(|&o| o != p).map(|o| classe(maos[o]).unwrap()).collect();
        let eq3 = f64::from(tres().eq[idx(h, os[0], os[1])][0]);
        assert!((parte - liquido * eq3).abs() < 1e-3, "{m}: parte {parte} contra {}", liquido * eq3);
        soma += parte;
    }
    assert!((soma - liquido).abs() < 1e-3, "soma das partes {soma} contra o pote líquido {liquido}");
}

/// Com a estratégia uniforme (não depende da mão) o card removal não muda nada: a soma dos EVs
/// mais o rake fecha a zero também no push/fold a 3 (com o bug do all-in a 3 passava de 1.000 bb/100).
#[test]
fn allin_a_tres_conserva() {
    let a = arvore("teste-3max-pushfold-10bb.json");
    let lac = lacuna_conservacao(&a, hu(), Some(tres()), &uniforme(&a)).unwrap();
    println!("3max push/fold uniforme: lacuna {lac:+.6} bb/100");
    assert!(lac.abs() < 1e-3, "{lac}");
}

// ---------- bunching ----------

/// Lacuna de conservação ≤ 0,5 bb/100 no equilíbrio do motor, nas duas configs a 3 (modelo de
/// pares, sem bunching: +1,21 a 100 bb e +1,95 no push/fold, medido no protótipo em Python).
#[test]
fn bunching_lacuna_pequena() {
    for (nome, max_iter) in [("teste-3max-pushfold-10bb.json", 2000), ("teste-3max-100bb.json", 4000)] {
        let a = arvore(nome);
        let e = resolvida(&a, max_iter, 0.01);
        let lac = lacuna_conservacao(&a, hu(), Some(tres()), &e).unwrap();
        let r = r1(&a);
        let sem = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap().sem_bunching();
        let soma_sem: f64 = valores(&sem, &e).iter().sum();
        let com = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
        let soma_com: f64 = valores(&com, &e).iter().sum();
        println!("{nome}: lacuna {lac:+.4} bb/100 (soma dos EVs com bunching {:+.4}, sem {:+.4} bb/100)", 100.0 * soma_com, 100.0 * soma_sem);
        assert!(lac.abs() <= 0.5, "{nome}: lacuna {lac}");
    }
}

/// EV por posição do motor a menos de 0,3 bb/100 do jogo exato, com a mesma estratégia (a do
/// equilíbrio do motor e a artificial que depende da mão).
#[test]
fn bunching_ev_por_posicao_contra_exato() {
    let ex = exato();
    for (nome, max_iter) in [("teste-3max-pushfold-10bb.json", 2000), ("teste-3max-100bb.json", 4000)] {
        let a = arvore(nome);
        let r = r1(&a);
        for (rotulo, e) in [("equilíbrio", resolvida(&a, max_iter, 0.01)), ("artificial", artificial(&a))] {
            let modelo = valores(&JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap(), &e);
            let pares = valores(&JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap().sem_bunching(), &e);
            for p in 0..3 {
                let (x, _) = ex.ev_e_br(&a, &e, p);
                println!(
                    "{nome} {rotulo} {}: motor {:+.3} | exato {:+.3} | pares {:+.3} bb/100",
                    a.config.posicoes[p],
                    100.0 * modelo[p],
                    100.0 * x,
                    100.0 * pares[p]
                );
                assert!((100.0 * (modelo[p] - x)).abs() < 0.3, "{nome} {rotulo} {}: {} contra {}", a.config.posicoes[p], 100.0 * modelo[p], 100.0 * x);
            }
        }
    }
}

/// Push/fold a 3 igual ao exato: a frequência total de cada nó a até 0,003 do equilíbrio do jogo
/// exato (o modelo de pares erra 0,009) e a melhor resposta no jogo exato ganha pouco contra a
/// estratégia do motor (soma ≤ 0,03 bb/100; pares: 0,059).
#[test]
fn pushfold_3_igual_ao_exato() {
    let a = arvore("teste-3max-pushfold-10bb.json");
    let e = resolvida(&a, 4000, 0.002);
    let texto = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/dados/3max-pushfold-exato.json")).unwrap();
    let refx: serde_json::Value = serde_json::from_str(&texto).unwrap();
    let ex = exato();
    let ganhos: Vec<f64> = (0..3)
        .map(|p| {
            let (v, b) = ex.ev_e_br(&a, &e, p);
            100.0 * (b - v)
        })
        .collect();
    let soma: f64 = ganhos.iter().sum();
    println!("ganho de melhor resposta no jogo exato: {ganhos:.4?} (soma {soma:.4} bb/100)");
    assert!(soma <= 0.03, "{soma}");
    let ch = chegada(&a, &e);
    let mut pior: f64 = 0.0;
    for no in refx["nos"].as_array().unwrap() {
        let i = achar_no(&a, no["linha"].as_str().unwrap(), no["posicao"].as_str().unwrap()).unwrap();
        let fx: Vec<f64> = no["freq_total"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        let fm = freq_total(&a, &e, i, &ch[i]);
        let d = fx.iter().zip(&fm).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
        println!("{}: motor {fm:.4?} | exato {fx:.4?}", a.id(i));
        pior = pior.max(d);
    }
    assert!(pior <= 0.003, "maior diferença de frequência total {pior}");
}

// ---------- 6-max ----------

/// Iterações do solve do 6-max no teste (semente de R, travas da config): perto de 0,48 bb/100;
/// na máquina de referência, 125 s com bunching e 68 s sem (25/12/2026).
const ITER_6MAX: u32 = 300;
/// O critério de aceite do bunching no 6-max: |lacuna de conservação| ≤ 0,5 bb/100.
const LACUNA_MAX_BB100: f64 = 0.5;

/// O critério do 6-max com uma estratégia real (resolvida, não a artificial): com o bunching a
/// lacuna fica ≤ 0,5 bb/100 (r0 de produção: +0,1675; aqui +0,159). O mesmo teste com o bunching
/// desligado (`sem_bunching`, o modelo de pares de antes) tem de reprovar (r0: +4,43; aqui +4,40): resolvido e medido
/// sem bunching, que é o que o motor faria se o bunching se perdesse, e a estratégia com bunching
/// medida sem ele. Assim o teste pega o bunching desligado e um erro nos caminhos que só existem
/// com 4 jogadores ou mais (o produto de g e o c com vários que deram fold).
#[test]
fn bunching_lacuna_6max() {
    use solver_learnpoker::preflop::folhas::semente;
    use solver_learnpoker::preflop::jogo::travas;
    let a = arvore("6max.json");
    let r = semente(&a);
    let tv = travas(&a).unwrap();
    let mut lacunas = Vec::new();
    for bunch in [true, false] {
        let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
        let j = if bunch { j } else { j.sem_bunching() };
        let (e, rel) = resolver(&j, ITER_6MAX, 0.0, &tv);
        let com = lacuna_conservacao_modelo(&a, hu(), Some(tres()), &e, true).unwrap();
        let sem = lacuna_conservacao_modelo(&a, hu(), Some(tres()), &e, false).unwrap();
        println!(
            "6max resolvido {} bunching ({} iterações, {:.3} bb/100, {:.1} s): lacuna com bunching {com:+.4}, sem {sem:+.4} bb/100",
            if bunch { "com" } else { "sem" },
            rel.iteracoes,
            rel.soma_bb100,
            rel.segundos
        );
        lacunas.push((bunch, com, sem));
    }
    let (_, com_com, com_sem) = lacunas[0];
    let (_, _, sem_sem) = lacunas[1];
    assert!(com_com.abs() <= LACUNA_MAX_BB100, "com bunching: lacuna {com_com} bb/100");
    assert!(sem_sem.abs() > LACUNA_MAX_BB100, "sem bunching o critério tinha de reprovar: {sem_sem} bb/100");
    assert!(com_sem.abs() > LACUNA_MAX_BB100, "a estratégia com bunching medida sem ele tinha de reprovar: {com_sem} bb/100");
}

// ---------- custo e 6-max (medição, `--ignored`) ----------

/// Custo do bunching no 6-max (semente de R, travas da config, parâmetros de produção):
/// tempo de uma travessia completa (os 6 jogadores, como numa iteração) e o solve inteiro, com e
/// sem bunching. Com `SOLUCAO_R0=<caminho de 6max-r0.json>`, mede também a lacuna e o EV por
/// posição dessa estratégia nos dois modelos; com `SALVAR_ESTRATEGIA=<arquivo>`, grava a estratégia
/// resolvida com bunching (para o Monte Carlo exato de `mc6.py`). `cargo test --release --test preflop_bunching
/// custo_6max -- --ignored --nocapture`.
#[test]
#[ignore]
fn custo_6max() {
    use solver_learnpoker::preflop::folhas::semente;
    use solver_learnpoker::preflop::jogo::travas;
    use solver_learnpoker::preflop::pontofixo::{ler_solucao, ParametrosLaco};
    use std::time::Instant;
    let a = arvore("6max.json");
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR"));
    let p = ParametrosLaco::producao(raiz.join("preflop/config/6max.json"), raiz, "6max");
    let r = semente(&a);
    let tv = travas(&a).unwrap();
    for bunch in [false, true] {
        let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
        let j = if bunch { j } else { j.sem_bunching() };
        let e = uniforme(&a);
        let t0 = Instant::now();
        let reps = 5;
        for _ in 0..reps {
            std::hint::black_box(valores(&j, &e));
        }
        let trav = t0.elapsed().as_secs_f64() / f64::from(reps);
        let (e_sol, rel) = resolver(&j, p.max_iter, p.alvo_bb100, &tv);
        println!(
            "6max bunching {bunch}: travessia {:.3} s; solve {} iterações, {:.1} s ({:.3} s por iteração com as conferências), {:.4} bb/100",
            trav,
            rel.iteracoes,
            rel.segundos,
            rel.segundos / f64::from(rel.iteracoes),
            rel.soma_bb100
        );
        if bunch {
            if let Ok(saida) = std::env::var("SALVAR_ESTRATEGIA") {
                let por_no = &e_sol.por_no;
                std::fs::write(&saida, serde_json::json!({ "estrategia": por_no }).to_string()).unwrap();
            }
        }
    }
    if let Ok(c) = std::env::var("SOLUCAO_R0") {
        let s = ler_solucao(Path::new(&c)).unwrap();
        let e = s.estrategia();
        let lac = lacuna_conservacao(&a, hu(), Some(tres()), &e).unwrap();
        let r1 = r1(&a);
        let sem = JogoPreflop::novo(&a, hu(), Some(tres()), &r1).unwrap().sem_bunching();
        let com = JogoPreflop::novo(&a, hu(), Some(tres()), &r1).unwrap();
        let soma_sem: f64 = valores(&sem, &e).iter().sum();
        let soma_com: f64 = valores(&com, &e).iter().sum();
        println!("r0: lacuna com bunching {lac:+.4} bb/100; soma dos EVs (R = 1) com {:+.4}, sem {:+.4} bb/100", 100.0 * soma_com, 100.0 * soma_sem);
        let rs = semente(&a);
        let vs = valores(&JogoPreflop::novo(&a, hu(), Some(tres()), &rs).unwrap(), &e);
        let vp = valores(&JogoPreflop::novo(&a, hu(), Some(tres()), &rs).unwrap().sem_bunching(), &e);
        let v1 = valores(&com, &e);
        let p1 = valores(&sem, &e);
        for k in 0..6 {
            println!(
                "r0 {}: R semente com {:+.2} sem {:+.2} | R = 1 com {:+.2} sem {:+.2} bb/100",
                a.config.posicoes[k],
                100.0 * vs[k],
                100.0 * vp[k],
                100.0 * v1[k],
                100.0 * p1[k]
            );
        }
    }
}

/// Custo do bunching no 9-max: o tempo de uma travessia completa (os 9 jogadores), com e sem.
#[test]
#[ignore]
fn custo_9max_travessia() {
    use solver_learnpoker::preflop::folhas::semente;
    use std::time::Instant;
    let a = arvore("9max.json");
    let r = semente(&a);
    let e = uniforme(&a);
    for bunch in [false, true] {
        let j = JogoPreflop::novo(&a, hu(), Some(tres()), &r).unwrap();
        let j = if bunch { j } else { j.sem_bunching() };
        std::hint::black_box(valores(&j, &e));
        let t0 = Instant::now();
        let reps = 3;
        for _ in 0..reps {
            std::hint::black_box(valores(&j, &e));
        }
        println!("9max bunching {bunch}: travessia {:.3} s", t0.elapsed().as_secs_f64() / f64::from(reps));
    }
}
