//! A realização de uma rodada dividida em partes, para rodar em paralelo na nuvem (GitHub
//! Actions, `.github/workflows/preflop.yml`).
//!
//! Uma rodada é a lista de solves família × flop. `dividir` reparte essa lista em N partes
//! equilibradas pelo tempo estimado (o medido no notebook vezes o fator do runner), com cada parte
//! abaixo de um teto de horas e cada solve abaixo de um teto de memória (os solves de uma parte
//! rodam um de cada vez, então a memória de uma parte é a do maior solve dela). `rodar_parte`
//! resolve os solves de uma parte e grava os brutos numa pasta própria; `juntar_partes` copia os
//! brutos de todas as partes para a pasta de brutos da rodada, confere que não falta nenhum e
//! grava `r<N>/<família>.json` pela mesma função que a rodada inteira usa (`medir_spots`), então o
//! arquivo é o mesmo byte a byte.

use super::arvore::Config;
use super::flops::texto_flop;
use super::pontofixo::{medir_spots, spot_realizacao, ParametrosLaco, SpotFamilia};
use super::realizacao::{caminho_bruto, hash_do_solve, medir_com, Bruto, FatoresFamilia};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Tipo de pote de uma família, para estimar o custo do solve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoSolve {
    Simples,
    /// F8: SB limp, BB check (árvore de limp, raise 4x).
    Limp,
    /// F9: SB limp, BB raise, SB call (árvore de limp).
    LimpRaise,
    TresBet,
    QuatroBet,
}

/// O tipo pelo nome da família (F1-F7 e E1-E3 simples, F8 limp, F9 limp com raise, T1-T6 e
/// E4-E5 3-bet, Q1-Q3 4-bet; nos formatos de teste, pelo sufixo).
pub fn tipo_da_familia(familia: &str) -> TipoSolve {
    match familia {
        "F8" | "HU-limp" => TipoSolve::Limp,
        "F9" | "HU-limp-raise" => TipoSolve::LimpRaise,
        "E4" | "E5" => TipoSolve::TresBet,
        f if f.starts_with('T') || f.ends_with("3bet") => TipoSolve::TresBet,
        f if f.starts_with('Q') || f.ends_with("4bet") => TipoSolve::QuatroBet,
        _ => TipoSolve::Simples,
    }
}

/// Três naipes diferentes no flop (o isomorfismo de naipe não reduz a árvore: é o solve mais caro).
pub fn rainbow(flop: &[u8; 3]) -> bool {
    let n = |c: u8| c % 4;
    n(flop[0]) != n(flop[1]) && n(flop[0]) != n(flop[2]) && n(flop[1]) != n(flop[2])
}

/// Custo de um solve na máquina de referência da medição (12 threads): (minutos, GB de RAM).
///
/// Medições de 25/12/2026 nessa máquina (`medir-realizacao`, árvore padrão e potes de limp):
/// rainbow = Kh7d2c; os outros = a média de 9h8h6c e As5s2d. F8 rainbow = o solve de Kh7d2c com
/// raise 4x (41,9 min, um teto: medido com a máquina ocupada); F8 nos outros = os da árvore padrão vezes a razão
/// de memória 15,07 / 20,76. F9 = F8 vezes 6,37 / 15,07 (não medido). Memória: a comprimida
/// quando o solve passa de 6 GB, senão a normal; no F8 fora do rainbow, a da árvore padrão (teto).
pub fn custo_notebook(familia: &str, flop: &[u8; 3]) -> (f64, f64) {
    let rb = rainbow(flop);
    let (min_rb, min_outros, gb_rb, gb_outros) = match tipo_da_familia(familia) {
        TipoSolve::Simples => (15.63, (9.07 + 6.53) / 2.0, 6.09, 3.71),
        TipoSolve::Limp => (41.89, 10.24, 7.60, 6.37),
        TipoSolve::LimpRaise => (41.89 * 6.37 / 15.07, 10.24 * 6.37 / 15.07, 3.22, 3.22),
        TipoSolve::TresBet => (2.42, (1.36 + 1.35) / 2.0, 5.05, 3.08),
        TipoSolve::QuatroBet => (0.83, (0.65 + 0.33) / 2.0, 1.40, 0.86),
    };
    if rb {
        (min_rb, gb_rb)
    } else {
        (min_outros, gb_outros)
    }
}

/// O fator do runner (`--fator`): quantas vezes ele é mais lento que o notebook da medição. Pede
/// um número de 0,5 a 99,999 (o workflow valida o mesmo): abaixo de 0,5 a estimativa cairia
/// pela metade e as partes passariam do teto de 6 h do GitHub.
pub fn fator_runner(texto: &str) -> Result<f64, String> {
    let x: f64 = texto.trim().parse().map_err(|_| format!("--fator pede um número (veio \"{texto}\")"))?;
    if !x.is_finite() || !(0.5..100.0).contains(&x) {
        return Err(format!("--fator {texto}: tem de ficar entre 0,5 e 99,999"));
    }
    Ok(x)
}

/// Os tetos da divisão.
#[derive(Debug, Clone, PartialEq)]
pub struct Limites {
    /// Quantas vezes o runner é mais lento que o notebook da medição (2,5 até a amostra medir).
    pub fator_runner: f64,
    /// Teto de cada parte, em minutos do runner (5 h; o job tem 6 h de timeout).
    pub max_minutos_parte: f64,
    /// Teto de memória de um solve (o runner tem 16 GB).
    pub max_memoria_gb: f64,
}

impl Default for Limites {
    fn default() -> Self {
        Limites { fator_runner: 2.5, max_minutos_parte: 300.0, max_memoria_gb: 14.0 }
    }
}

/// Um solve da rodada: família × flop, com o tempo estimado no runner.
#[derive(Debug, Clone, PartialEq)]
pub struct Tarefa {
    pub familia: String,
    pub flop: [u8; 3],
    pub minutos: f64,
    pub memoria_gb: f64,
}

impl Tarefa {
    pub fn nova(familia: &str, flop: [u8; 3], fator_runner: f64) -> Self {
        let (m, gb) = custo_notebook(familia, &flop);
        Tarefa { familia: familia.to_string(), flop, minutos: m * fator_runner, memoria_gb: gb }
    }

    pub fn nome(&self) -> String {
        format!("{} {}", self.familia, texto_flop(&self.flop))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parte {
    /// De 1 a N.
    pub indice: usize,
    pub tarefas: Vec<Tarefa>,
    pub minutos: f64,
    /// O maior solve da parte (rodam um de cada vez).
    pub memoria_gb: f64,
}

/// Reparte as tarefas em `n` partes pelo maior tempo primeiro (LPT): em ordem decrescente de
/// tempo (empate pela família e pelo flop), cada tarefa vai para a parte menos carregada (empate
/// pela de menor índice). Determinístico: todas as partes calculam a mesma divisão. Erro se um
/// solve passa do teto de memória ou se alguma parte passa do teto de horas (dizendo quantas
/// partes bastariam).
pub fn dividir(mut tarefas: Vec<Tarefa>, n: usize, lim: &Limites) -> Result<Vec<Parte>, String> {
    if n == 0 {
        return Err("o número de partes tem de ser pelo menos 1".into());
    }
    if let Some(t) = tarefas.iter().find(|t| t.memoria_gb > lim.max_memoria_gb) {
        return Err(format!("não cabe: {} pede {:.2} GB, acima de {:.1} GB", t.nome(), t.memoria_gb, lim.max_memoria_gb));
    }
    if let Some(t) = tarefas.iter().find(|t| t.minutos > lim.max_minutos_parte) {
        return Err(format!(
            "{} sozinho leva {:.1} h, acima do teto de {:.1} h por parte",
            t.nome(),
            t.minutos / 60.0,
            lim.max_minutos_parte / 60.0
        ));
    }
    tarefas.sort_by(|a, b| {
        b.minutos.partial_cmp(&a.minutos).unwrap().then_with(|| a.familia.cmp(&b.familia)).then_with(|| a.flop.cmp(&b.flop))
    });
    let mut partes: Vec<Parte> =
        (1..=n).map(|i| Parte { indice: i, tarefas: Vec::new(), minutos: 0.0, memoria_gb: 0.0 }).collect();
    for t in tarefas {
        let k = (0..n).min_by(|&a, &b| partes[a].minutos.partial_cmp(&partes[b].minutos).unwrap().then(a.cmp(&b))).unwrap();
        let p = &mut partes[k];
        p.minutos += t.minutos;
        p.memoria_gb = p.memoria_gb.max(t.memoria_gb);
        p.tarefas.push(t);
    }
    let maior = partes.iter().map(|p| p.minutos).fold(0.0, f64::max);
    if maior > lim.max_minutos_parte {
        let total: f64 = partes.iter().map(|p| p.minutos).sum();
        let minimo = (total / lim.max_minutos_parte).ceil() as usize;
        return Err(format!(
            "{n} partes não bastam: a maior leva {:.2} h, acima de {:.1} h (total {:.1} h; pelo menos {minimo} partes)",
            maior / 60.0,
            lim.max_minutos_parte / 60.0,
            total / 60.0
        ));
    }
    Ok(partes)
}

/// O bruto existe e o hash confere (o mesmo critério de `realizacao::medir_com`).
fn bruto_pronto(caminho: &Path, hash: &str) -> bool {
    std::fs::read_to_string(caminho)
        .ok()
        .and_then(|t| serde_json::from_str::<Bruto>(&t).ok())
        .is_some_and(|b| b.hash == hash)
}

/// As tarefas de uma rodada: cada família dos spots × cada flop de `p.flops`, menos as que já têm
/// bruto pronto na pasta de brutos da rodada (um spot que não mudou desde a rodada anterior tem o
/// mesmo hash). Devolve também quantas já estavam feitas.
pub fn tarefas_da_rodada(
    p: &ParametrosLaco,
    c: &Config,
    spots: &BTreeMap<String, SpotFamilia>,
    fator_runner: f64,
) -> (Vec<Tarefa>, usize) {
    let brutos = p.pasta_realizacao.join("brutos");
    let (mut v, mut feitas) = (Vec::new(), 0);
    for (fam, s) in spots {
        let spot = spot_realizacao(p, c, fam, s);
        for (flop, _) in &p.flops {
            if bruto_pronto(&caminho_bruto(&brutos, &spot, flop), &hash_do_solve(&spot, flop)) {
                feitas += 1;
            } else {
                v.push(Tarefa::nova(fam, *flop, fator_runner));
            }
        }
    }
    (v, feitas)
}

/// As tarefas quando ainda não há spots (só para ver a divisão): cada família × cada flop.
pub fn tarefas_sem_spots(familias: &[String], flops: &[([u8; 3], f64)], fator_runner: f64) -> Vec<Tarefa> {
    familias.iter().flat_map(|f| flops.iter().map(move |(fl, _)| Tarefa::nova(f, *fl, fator_runner))).collect()
}

/// Resolve os solves de uma parte e grava os brutos em `pasta` (um arquivo por solve, com o nome
/// e o hash de `realizacao::caminho_bruto`). Devolve, por tarefa, os segundos do solve (zero se
/// o bruto já estava na pasta).
pub fn rodar_parte(
    p: &ParametrosLaco,
    c: &Config,
    spots: &BTreeMap<String, SpotFamilia>,
    parte: &Parte,
    pasta: &Path,
    log: &mut dyn FnMut(&str),
) -> Result<Vec<(Tarefa, f64)>, String> {
    let mut out = Vec::new();
    for t in &parte.tarefas {
        let s = spots.get(&t.familia).ok_or_else(|| format!("os spots não têm a família {}", t.familia))?;
        let spot = spot_realizacao(p, c, &t.familia, s);
        let w = p.flops.iter().find(|(f, _)| *f == t.flop).map(|x| x.1).unwrap_or(1.0);
        let m = medir_com(&spot, &[(t.flop, w)], pasta, &mut |l| log(l))?;
        let segundos = if m.solves > 0 { m.brutos[0].segundos } else { 0.0 };
        out.push((t.clone(), segundos));
    }
    Ok(out)
}

/// Os `.json` de uma pasta e das subpastas (o download dos artifacts põe cada parte numa).
fn jsons(pasta: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut entradas: Vec<PathBuf> = std::fs::read_dir(pasta)
        .map_err(|e| format!("{}: {e}", pasta.display()))?
        .map(|e| e.map(|e| e.path()).map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    entradas.sort();
    for x in entradas {
        if x.is_dir() {
            jsons(&x, out)?;
        } else if x.extension().is_some_and(|e| e == "json") {
            out.push(x);
        }
    }
    Ok(())
}

/// Junta as partes: copia os brutos de `pastas` para a pasta de brutos da rodada (um bruto que já
/// está lá com o mesmo hash fica), confere que cada família × flop tem o seu e grava
/// `r<rodada>/<família>.json` com `medir_spots`, a mesma função da rodada inteira. Erro, sem gravar
/// os fatores, se faltar algum solve.
pub fn juntar_partes(
    p: &ParametrosLaco,
    c: &Config,
    rodada: u32,
    spots: &BTreeMap<String, SpotFamilia>,
    pastas: &[PathBuf],
    log: &mut dyn FnMut(&str),
) -> Result<BTreeMap<String, FatoresFamilia>, String> {
    let destino = p.pasta_realizacao.join("brutos");
    std::fs::create_dir_all(&destino).map_err(|e| format!("{}: {e}", destino.display()))?;
    let mut arquivos = Vec::new();
    for pasta in pastas {
        jsons(pasta, &mut arquivos)?;
    }
    let mut copiados = 0;
    for a in &arquivos {
        let texto = std::fs::read_to_string(a).map_err(|e| format!("{}: {e}", a.display()))?;
        let b: Bruto = serde_json::from_str(&texto).map_err(|e| format!("{}: não é um bruto: {e}", a.display()))?;
        let nome = a.file_name().unwrap();
        let alvo = destino.join(nome);
        if bruto_pronto(&alvo, &b.hash) {
            continue;
        }
        super::equity::gravar_atomico(&alvo, texto.as_bytes())?;
        copiados += 1;
    }
    log(&format!("{} brutos nas partes, {copiados} copiados para {}", arquivos.len(), destino.display()));
    let mut faltam = Vec::new();
    for (fam, s) in spots {
        let spot = spot_realizacao(p, c, fam, s);
        for (flop, _) in &p.flops {
            if !bruto_pronto(&caminho_bruto(&destino, &spot, flop), &hash_do_solve(&spot, flop)) {
                faltam.push(format!("{fam} {}", texto_flop(flop)));
            }
        }
    }
    if !faltam.is_empty() {
        return Err(format!("faltam {} solves: {}", faltam.len(), faltam.join(", ")));
    }
    let (fatores, solves, _) = medir_spots(p, c, rodada, spots, log)?;
    debug_assert_eq!(solves, 0);
    Ok(fatores)
}
