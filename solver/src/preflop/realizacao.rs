//! Fatores de realização de equity medidos com o postflop-solver.
//!
//! Para uma família de spot (pote, stack e os ranges de quem vê o flop), resolve cada flop do
//! subconjunto e guarda por classe a soma de `peso · parte` e de `peso · equity`, em que a parte
//! é o `expected_values` da raiz (o que a mão leva do pote, em fichas, com rake: a biblioteca já
//! soma P/2 ao valor interno, ver `expected_values_detail`) e o peso é o `normalized_weights`
//! do solver (já com o card removal). Então
//! `R(h) = Σ_f w_f · parte_f(h) / (P · Σ_f w_f · eq_f(h))`.
//!
//! Cada solve grava um bruto com o hash das entradas (via `.tmp` e renomeação): rodar de novo
//! pula o que já existe com o mesmo hash, e um bruto pela metade nunca é lido como pronto.

use super::classes::{classe_do_combo, CLASSES, N_CLASSES};
use super::equity::{fnv1a64, gravar_atomico};
use super::flops::texto_flop;
use postflop_solver::{
    compute_exploitability, finalize, solve_step, ActionTree, BetSizeOptions, BoardState, CardConfig, PostFlopGame,
    TreeConfig, NOT_DEALT,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Instant;

pub const VERSAO_POSTFLOP: &str = "postflop-solver 9d1509f";
/// Acima disto a memória do solve é alocada comprimida (o mesmo do gerador de puzzles).
pub const LIMITE_MEMORIA: u64 = 6 << 30;

/// Árvore pós-flop dos solves de realização: tamanhos no formato do postflop-solver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArvoreRealizacao {
    pub flop: (String, String),
    pub turn: (String, String),
    pub river: (String, String),
    pub limiar_allin: f64,
    pub forcar_allin: f64,
    pub fusao: f64,
}

impl ArvoreRealizacao {
    /// A árvore padrão: flop 33%, turn 75%, river 75%, raise 3x e all-in (a árvore D do `medir.rs`).
    pub fn p6() -> Self {
        let r = |a: &str| (a.to_string(), "3x".to_string());
        ArvoreRealizacao { flop: r("33%"), turn: r("75%"), river: r("75%"), limiar_allin: 1.5, forcar_allin: 0.15, fusao: 0.1 }
    }

    /// Potes de limp (F8, F9): a árvore padrão com raise 4x no lugar de 3x. Com SPR perto de 50, o raise 3x
    /// abre cadeias de re-raise que levam o F8 em Kh7d2c a 10,5 GB comprimida; com 4x fica em
    /// 7,6 GB (abaixo da trava de 9 GB), com um tamanho de aposta e um de raise por rua.
    pub fn limp() -> Self {
        let r = |a: &str| (a.to_string(), "4x".to_string());
        ArvoreRealizacao { flop: r("33%"), turn: r("75%"), river: r("75%"), limiar_allin: 1.5, forcar_allin: 0.15, fusao: 0.1 }
    }

    /// Sem nenhuma aposta: check até o showdown (teste de R = 1).
    pub fn sem_apostas() -> Self {
        let r = || (String::new(), String::new());
        ArvoreRealizacao { flop: r(), turn: r(), river: r(), limiar_allin: 0.0, forcar_allin: 0.0, fusao: 0.0 }
    }

    fn texto(&self) -> String {
        format!(
            "{}|{}/{}|{}/{}|{}/{}|{}|{}",
            self.flop.0, self.flop.1, self.turn.0, self.turn.1, self.river.0, self.river.1, self.limiar_allin, self.forcar_allin, self.fusao
        )
    }
}

/// A árvore pós-flop de cada família: a de limp nos potes de limp, a padrão nos outros.
pub fn arvore_da_familia(familia: &str) -> ArvoreRealizacao {
    if matches!(familia, "F8" | "F9" | "HU-limp" | "HU-limp-raise") {
        ArvoreRealizacao::limp()
    } else {
        ArvoreRealizacao::p6()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpotRealizacao {
    pub familia: String,
    /// Pote no começo do flop e stack efetivo, em fichas.
    pub pote: i32,
    pub stack: i32,
    /// Peso de cada classe no range de quem vê o flop: [OOP, IP].
    pub ranges: [Vec<f64>; 2],
    pub arvore: ArvoreRealizacao,
    /// Exploitability alvo, como fração do pote (padrão 0,005).
    pub precisao: f64,
    pub max_iteracoes: u32,
    /// Peso mínimo de cada classe no range (padrão 0,01).
    pub epsilon: f64,
    pub rake_taxa: f64,
    /// Teto do rake em fichas.
    pub rake_teto: f64,
    /// Acima desta memória (GB, já comprimida) o solve não roda: erro que começa com
    /// `"não cabe"` (o padrão é 9 GB, com folga numa máquina de 16 GB).
    pub max_comprimida_gb: f64,
}

/// Somas por classe de um jogador num flop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SomaClasses {
    pub parte: Vec<f64>,
    pub eq: Vec<f64>,
    pub peso: Vec<f64>,
}

/// O resultado bruto de um solve (um flop).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bruto {
    pub hash: String,
    pub familia: String,
    pub flop: String,
    pub iteracoes: u32,
    pub exploitability_pct: f64,
    pub segundos: f64,
    pub memoria_gb: f64,
    pub memoria_comprimida_gb: f64,
    pub comprimida: bool,
    pub pico_ram_gb: f64,
    pub oop: SomaClasses,
    pub ip: SomaClasses,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FatoresFamilia {
    pub familia: String,
    /// R por classe: [OOP, IP].
    pub r: [Vec<f64>; 2],
    /// Parte média por combo (bb) e equity média por classe nos flops.
    pub parte_media: [Vec<f64>; 2],
    pub eq_flops: [Vec<f64>; 2],
    pub n_flops: usize,
    pub exploitability_media_pct: f64,
    /// ρ: a fração do pote que os dois jogadores levam juntos no spot (o resto é o rake
    /// pós-flop), média dos flops com o peso de cada um. É o total que a folha de flop divide
    /// entre os jogadores (`jogo.rs`). Sem ρ (fatores de antes de 26/12/2026) o laço recusa os fatores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rho: Option<f64>,
    pub avisos: Vec<String>,
    /// Procedência, gravada no `final/` pelo laço (o app recusa números sem ela): "solver" (ou
    /// "teste" numa fixture), o hash da config da mesa e a rodada da solução final.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fonte: Option<String>,
    #[serde(default, rename = "hashConfig", skip_serializing_if = "Option::is_none")]
    pub hash_config: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rodada: Option<u32>,
}

pub struct Medida {
    pub fatores: FatoresFamilia,
    pub solves: usize,
    pub ja_feitos: usize,
    pub brutos: Vec<Bruto>,
}

/// O range no formato do postflop-solver com todas as 169 classes: quem está abaixo de
/// `epsilon` (inclusive quem tem peso 0) fica com `epsilon`.
pub fn range_para_solver(pesos: &[f64], epsilon: f64) -> String {
    assert_eq!(pesos.len(), N_CLASSES);
    CLASSES
        .iter()
        .zip(pesos)
        .map(|(c, &w)| {
            let w = w.clamp(epsilon, 1.0);
            format!("{c}:{}", formatar_peso(w))
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn formatar_peso(w: f64) -> String {
    let s = format!("{w:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() {
        "0".into()
    } else {
        s.to_string()
    }
}

fn tamanhos(t: &(String, String)) -> Result<BetSizeOptions, String> {
    BetSizeOptions::try_from((t.0.as_str(), t.1.as_str()))
}

/// O texto que entra no hash de um solve: tudo o que muda o resultado.
fn descritor(s: &SpotRealizacao, flop: &[u8; 3]) -> String {
    format!(
        "bruto-v1|{VERSAO_POSTFLOP}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        s.familia,
        s.pote,
        s.stack,
        range_para_solver(&s.ranges[0], s.epsilon),
        range_para_solver(&s.ranges[1], s.epsilon),
        s.arvore.texto(),
        s.precisao,
        s.max_iteracoes,
        s.rake_taxa,
        s.rake_teto,
        texto_flop(flop)
    )
}

pub fn hash_do_solve(s: &SpotRealizacao, flop: &[u8; 3]) -> String {
    format!("{:016x}", fnv1a64(descritor(s, flop).as_bytes()))
}

/// Pico de memória do processo (working set no Windows, VmHWM no Linux), em GB. Zero nos outros.
pub fn pico_ram_gb() -> f64 {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct Contadores {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }
        extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn K32GetProcessMemoryInfo(p: *mut std::ffi::c_void, c: *mut Contadores, cb: u32) -> i32;
        }
        let mut c = Contadores { cb: std::mem::size_of::<Contadores>() as u32, ..Default::default() };
        // SAFETY: chamada da API do Windows com um ponteiro válido e o tamanho certo da struct.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        if ok != 0 {
            return c.peak_working_set_size as f64 / 1024f64.powi(3);
        }
    }
    #[cfg(target_os = "linux")]
    {
        // "VmHWM:   123456 kB" em /proc/self/status (o runner da nuvem)
        if let Ok(t) = std::fs::read_to_string("/proc/self/status") {
            if let Some(kb) = t.lines().find_map(|l| l.strip_prefix("VmHWM:")).and_then(|v| v.trim().trim_end_matches("kB").trim().parse::<f64>().ok()) {
                return kb / 1024f64.powi(2);
            }
        }
    }
    0.0
}

fn montar_jogo(s: &SpotRealizacao, flop: [u8; 3]) -> Result<PostFlopGame, String> {
    let ranges = [
        range_para_solver(&s.ranges[0], s.epsilon).parse()?,
        range_para_solver(&s.ranges[1], s.epsilon).parse()?,
    ];
    let card_config = CardConfig { range: ranges, flop, turn: NOT_DEALT, river: NOT_DEALT };
    let a = &s.arvore;
    let tree_config = TreeConfig {
        initial_state: BoardState::Flop,
        starting_pot: s.pote,
        effective_stack: s.stack,
        rake_rate: s.rake_taxa,
        rake_cap: s.rake_teto,
        flop_bet_sizes: [tamanhos(&a.flop)?, tamanhos(&a.flop)?],
        turn_bet_sizes: [tamanhos(&a.turn)?, tamanhos(&a.turn)?],
        river_bet_sizes: [tamanhos(&a.river)?, tamanhos(&a.river)?],
        turn_donk_sizes: None,
        river_donk_sizes: None,
        add_allin_threshold: a.limiar_allin,
        force_allin_threshold: a.forcar_allin,
        merging_threshold: a.fusao,
    };
    PostFlopGame::with_config(card_config, ActionTree::new(tree_config)?)
}

/// Memória que o solve pede (normal e comprimida, em GB), sem alocar.
pub fn memoria_do_solve(s: &SpotRealizacao, flop: [u8; 3]) -> Result<(f64, f64), String> {
    let (m, mc) = montar_jogo(s, flop)?.memory_usage();
    let gb = |x: u64| x as f64 / 1024f64.powi(3);
    Ok((gb(m), gb(mc)))
}

/// Resolve um flop e soma, por classe, peso, peso · parte e peso · equity de cada jogador.
pub fn resolver_flop(s: &SpotRealizacao, flop: [u8; 3]) -> Result<Bruto, String> {
    let mut jogo = montar_jogo(s, flop)?;
    let (mem, mem_c) = jogo.memory_usage();
    let gb = |x: u64| x as f64 / 1024f64.powi(3);
    if gb(mem_c) > s.max_comprimida_gb {
        return Err(format!(
            "não cabe: {} {} pede {:.2} GB ({:.2} GB comprimida), acima de {:.1} GB",
            s.familia,
            texto_flop(&flop),
            gb(mem),
            gb(mem_c),
            s.max_comprimida_gb
        ));
    }
    let comprimida = mem > LIMITE_MEMORIA;
    jogo.allocate_memory(comprimida);
    let alvo = (s.precisao * f64::from(s.pote)) as f32;
    let t0 = Instant::now();
    let mut expl = compute_exploitability(&jogo);
    let mut it = 0;
    while it < s.max_iteracoes && expl > alvo {
        solve_step(&jogo, it);
        it += 1;
        if it % 10 == 0 || it == s.max_iteracoes {
            expl = compute_exploitability(&jogo);
        }
    }
    finalize(&mut jogo);
    let segundos = t0.elapsed().as_secs_f64();
    jogo.cache_normalized_weights();
    // na raiz nada foi posto além do pote: `expected_values` já é a parte (o valor interno do
    // solver mais P/2, que a biblioteca soma)
    let somar = |p: usize| -> SomaClasses {
        let cartas = jogo.private_cards(p);
        let eq = jogo.equity(p);
        let ev = jogo.expected_values(p);
        let nw = jogo.normalized_weights(p);
        let mut out = SomaClasses { parte: vec![0.0; N_CLASSES], eq: vec![0.0; N_CLASSES], peso: vec![0.0; N_CLASSES] };
        for (i, &(c1, c2)) in cartas.iter().enumerate() {
            let w = f64::from(nw[i]);
            if w == 0.0 {
                continue;
            }
            let h = classe_do_combo(c1, c2);
            out.peso[h] += w;
            out.parte[h] += w * f64::from(ev[i]);
            out.eq[h] += w * f64::from(eq[i]);
        }
        out
    };
    Ok(Bruto {
        hash: hash_do_solve(s, &flop),
        familia: s.familia.clone(),
        flop: texto_flop(&flop),
        iteracoes: it,
        exploitability_pct: 100.0 * f64::from(expl) / f64::from(s.pote),
        segundos,
        memoria_gb: gb(mem),
        memoria_comprimida_gb: gb(mem_c),
        comprimida,
        pico_ram_gb: pico_ram_gb(),
        oop: somar(0),
        ip: somar(1),
    })
}

pub fn caminho_bruto(pasta: &Path, s: &SpotRealizacao, flop: &[u8; 3]) -> std::path::PathBuf {
    pasta.join(format!("{}-{}-{}.json", s.familia, texto_flop(flop), &hash_do_solve(s, flop)[..8]))
}

/// Lê o bruto se ele existe e o hash confere.
fn ler_bruto(caminho: &Path, hash: &str) -> Option<Bruto> {
    let texto = std::fs::read_to_string(caminho).ok()?;
    let b: Bruto = serde_json::from_str(&texto).ok()?;
    (b.hash == hash).then_some(b)
}

/// Resolve (ou reaproveita) cada flop e junta os fatores da família.
/// `aviso` recebe uma linha por solve feito ou pulado.
pub fn medir_com(
    s: &SpotRealizacao,
    flops: &[([u8; 3], f64)],
    pasta_brutos: &Path,
    aviso: &mut dyn FnMut(&str),
) -> Result<Medida, String> {
    std::fs::create_dir_all(pasta_brutos).map_err(|e| format!("{}: {e}", pasta_brutos.display()))?;
    let (mut solves, mut ja_feitos) = (0, 0);
    let mut brutos = Vec::with_capacity(flops.len());
    for (flop, _) in flops {
        let caminho = caminho_bruto(pasta_brutos, s, flop);
        let hash = hash_do_solve(s, flop);
        let b = match ler_bruto(&caminho, &hash) {
            Some(b) => {
                ja_feitos += 1;
                aviso(&format!("{} {}: já feito", s.familia, b.flop));
                b
            }
            None => {
                let b = resolver_flop(s, *flop)?;
                let texto = serde_json::to_string(&b).map_err(|e| e.to_string())?;
                gravar_atomico(&caminho, texto.as_bytes())?;
                // o que segue usa o bruto como foi lido do arquivo: a leitura de f64 do
                // serde_json pode diferir no último bit, e a retomada tem de dar os mesmos bytes
                let b: Bruto = serde_json::from_str(&texto).map_err(|e| e.to_string())?;
                solves += 1;
                aviso(&format!(
                    "{} {}: {:.1} s, {} iterações, {:.3}% do pote, {:.2} GB{}",
                    s.familia,
                    b.flop,
                    b.segundos,
                    b.iteracoes,
                    b.exploitability_pct,
                    if b.comprimida { b.memoria_comprimida_gb } else { b.memoria_gb },
                    if b.comprimida { " (comprimida)" } else { "" }
                ));
                b
            }
        };
        brutos.push(b);
    }
    let fatores = juntar(s, flops, &brutos);
    Ok(Medida { fatores, solves, ja_feitos, brutos })
}

pub fn medir(s: &SpotRealizacao, flops: &[([u8; 3], f64)], pasta_brutos: &Path) -> Result<Medida, String> {
    medir_com(s, flops, pasta_brutos, &mut |_| {})
}

/// ρ do spot a partir dos brutos: em cada flop, `(Σ parte_OOP / Σ peso_OOP + Σ parte_IP / Σ peso_IP) / P`
/// (a parte média de cada um por par de combos; as duas somas de peso são a mesma, a dos pares sem
/// carta repetida), na média dos flops com o peso de cada um. Limitado a [0, 1] (com aviso): acima
/// de 1 os jogadores levariam mais que o pote (até 1e-6 fora, o arredondamento do f32, sem aviso). Os
/// flops sem peso ficam de fora; sem nenhum, 1.
pub fn rho_do_spot(s: &SpotRealizacao, flops: &[([u8; 3], f64)], brutos: &[Bruto], avisos: &mut Vec<String>) -> f64 {
    let p = f64::from(s.pote);
    let (mut soma, mut peso) = (0f64, 0f64);
    for ((_, w), b) in flops.iter().zip(brutos) {
        let (wo, wi): (f64, f64) = (b.oop.peso.iter().sum(), b.ip.peso.iter().sum());
        if wo <= 0.0 || wi <= 0.0 {
            continue;
        }
        let po: f64 = b.oop.parte.iter().sum();
        let pi: f64 = b.ip.parte.iter().sum();
        soma += w * (po / wo + pi / wi) / p;
        peso += w;
    }
    if peso <= 0.0 {
        avisos.push("sem peso nos flops: ρ = 1".into());
        return 1.0;
    }
    let x = soma / peso;
    if !(0.0..=1.0).contains(&x) {
        // sem rake ρ = 1 a menos do arredondamento (o jogo pós-flop é de soma constante e o
        // postflop-solver devolve o EV em f32): só avisa o que passa do limite de verdade
        if !(-1e-6..=1.0 + 1e-6).contains(&x) {
            avisos.push(format!("ρ = {x:.4} fora de [0, 1], limitado"));
        }
        return x.clamp(0.0, 1.0);
    }
    x
}

/// R por classe a partir dos brutos, limitado a [0, 2] (com aviso), e o ρ do spot.
pub fn juntar(s: &SpotRealizacao, flops: &[([u8; 3], f64)], brutos: &[Bruto]) -> FatoresFamilia {
    let p = f64::from(s.pote);
    let mut avisos = Vec::new();
    let mut r = [vec![1.0; N_CLASSES], vec![1.0; N_CLASSES]];
    let mut parte_media = [vec![0.0; N_CLASSES], vec![0.0; N_CLASSES]];
    let mut eq_flops = [vec![0.0; N_CLASSES], vec![0.0; N_CLASSES]];
    for (j, nome) in [(0usize, "OOP"), (1, "IP")] {
        for h in 0..N_CLASSES {
            let (mut sp, mut se, mut sw) = (0f64, 0f64, 0f64);
            for ((_, w), b) in flops.iter().zip(brutos) {
                let c = if j == 0 { &b.oop } else { &b.ip };
                sp += w * c.parte[h];
                se += w * c.eq[h];
                sw += w * c.peso[h];
            }
            if se <= 0.0 {
                avisos.push(format!("{nome} {}: sem equity nos flops, R = 1", CLASSES[h]));
                continue;
            }
            let mut x = sp / (p * se);
            if !(0.0..=2.0).contains(&x) {
                avisos.push(format!("{nome} {}: R = {x:.3} fora de [0, 2], limitado", CLASSES[h]));
                x = x.clamp(0.0, 2.0);
            }
            r[j][h] = x;
            parte_media[j][h] = sp / sw / 10.0;
            eq_flops[j][h] = se / sw;
        }
    }
    let expl = brutos.iter().map(|b| b.exploitability_pct).sum::<f64>() / brutos.len().max(1) as f64;
    let rho = rho_do_spot(s, flops, brutos, &mut avisos);
    FatoresFamilia {
        familia: s.familia.clone(),
        r,
        parte_media,
        eq_flops,
        n_flops: brutos.len(),
        exploitability_media_pct: expl,
        rho: Some(rho),
        avisos,
        fonte: None,
        hash_config: None,
        rodada: None,
    }
}
