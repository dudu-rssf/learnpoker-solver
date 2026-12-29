//! Mede os fatores de realização de equity das famílias de spot com o postflop-solver.
//!
//! Uso: `preflop-realizacao --config preflop/config/6max.json --rodada N [--familias F1,F4]
//! [--flops <arquivo.json | N>] [--spots <arquivo>]` grava `solver/preflop/realizacao/<config>/rN/<família>.json`
//! (sem `--familias`, todas as dos spots). Os spots (pote, stack e os ranges de cada família) vêm
//! de `--spots` (padrão: `preflop/saida/<config>-r<N-1>-spots.json`, gravado pelo laço de ponto
//! fixo); os brutos de cada flop ficam em `preflop/realizacao/<config>/brutos/` e são
//! reaproveitados pelo hash. Os parâmetros do solve são os do laço (`ParametrosLaco::producao`).
//!
//! Na nuvem (a rodada dividida em partes, `.github/workflows/preflop.yml`):
//! - `--planejar N [--json]`: imprime a divisão em N partes e o tempo estimado de cada uma (sem
//!   spots, conta todas as famílias da config; com spots, pula o que já tem bruto);
//! - `--rodada R --parte i --de N --saida-parte <pasta>`: resolve a parte i e grava os brutos dela
//!   na pasta;
//! - `--rodada R --juntar <pasta>[,<pasta>...]`: junta os brutos das partes e grava os mesmos
//!   `rR/<família>.json` que a rodada inteira gravaria.
//!
//! Tetos da divisão: `--fator 2.5` (runner contra o notebook), `--max-horas 5`, `--max-memoria 14`.
//! `preflop-realizacao --listar-flops N` imprime o subconjunto de N flops por textura em JSON;
//! `--listar-flops-equilibrado N`, o subconjunto equilibrado por posto (`subconjunto_equilibrado`).
//! O conjunto da produção é o arquivo `src/preflop/<flops::NOME_PRODUCAO>.json`.

use solver_learnpoker::preflop::arvore::{ler_config, montar_arvore};
use solver_learnpoker::preflop::flops::{ler_conjunto, subconjunto, subconjunto_equilibrado, texto_flop};
use solver_learnpoker::preflop::nuvem::{dividir, juntar_partes, rodar_parte, tarefas_da_rodada, tarefas_sem_spots, Limites, Parte};
use solver_learnpoker::preflop::pontofixo::{familias_da_arvore, medir_spots, nome_da_config, representantes, ParametrosLaco, SpotFamilia};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn valor(args: &[String], nome: &str) -> Option<String> {
    args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1).cloned())
}

fn sair(msg: &str) -> ! {
    eprintln!("erro: {msg}");
    std::process::exit(2);
}

fn numero<T: std::str::FromStr>(args: &[String], nome: &str) -> Option<T> {
    valor(args, nome).map(|v| v.parse().unwrap_or_else(|_| sair(&format!("{nome} pede um número"))))
}

fn ler_spots(caminho: &Path) -> Result<BTreeMap<String, SpotFamilia>, String> {
    let texto = std::fs::read_to_string(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    serde_json::from_str(&texto).map_err(|e| format!("{}: {e}", caminho.display()))
}

fn imprimir_plano(partes: &[Parte], ja_feitas: usize, lim: &Limites) {
    let total: f64 = partes.iter().map(|p| p.minutos).sum();
    let n_tarefas: usize = partes.iter().map(|p| p.tarefas.len()).sum();
    println!(
        "{n_tarefas} solves em {} partes ({ja_feitas} já feitos), {:.1} h de runner no total (fator {} sobre o notebook), teto {:.1} h por parte",
        partes.len(),
        total / 60.0,
        lim.fator_runner,
        lim.max_minutos_parte / 60.0
    );
    for p in partes {
        let nomes: Vec<String> = p.tarefas.iter().map(|t| t.nome()).collect();
        println!(
            "parte {:>2}: {:>3} solves, {:.2} h, maior solve {:.2} GB: {}",
            p.indice,
            p.tarefas.len(),
            p.minutos / 60.0,
            p.memoria_gb,
            nomes.join(", ")
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for (opcao, funcao) in [
        ("--listar-flops", subconjunto as fn(usize) -> Vec<([u8; 3], f64)>),
        ("--listar-flops-equilibrado", subconjunto_equilibrado),
    ] {
        if let Some(n) = valor(&args, opcao) {
            let n: usize = n.parse().unwrap_or_else(|_| sair(&format!("{opcao} pede um número")));
            let v: Vec<serde_json::Value> =
                funcao(n).iter().map(|(f, w)| serde_json::json!({ "flop": texto_flop(f), "peso": w })).collect();
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            return;
        }
    }
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let config = valor(&args, "--config").unwrap_or_else(|| sair("falta --config"));
    let caminho = if raiz.join(&config).exists() { raiz.join(&config) } else { PathBuf::from(&config) };
    let c = ler_config(&caminho).unwrap_or_else(|e| sair(&e));
    let nome = nome_da_config(&caminho);
    if c.cenario() {
        sair(&format!("{nome} é um cenário contra perfil declarado: não mede realização (usa o R final do formato)"));
    }
    let mut p = ParametrosLaco::producao(caminho, &raiz, &c.formato);
    if let Some(x) = valor(&args, "--flops") {
        if let Ok(n) = x.parse::<usize>() {
            p.flops = subconjunto(n);
            p.nome_flops = format!("subconjunto({n}) por textura");
        } else {
            let caminho = if raiz.join("preflop/config").join(&x).is_file() { raiz.join("preflop/config").join(&x) } else { PathBuf::from(&x) };
            p.flops = ler_conjunto(&caminho).unwrap_or_else(|e| sair(&e));
            p.nome_flops = caminho.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        }
    }
    eprintln!("flops: {} ({} flops)", p.nome_flops, p.flops.len());
    let mut lim = Limites::default();
    if let Some(x) = valor(&args, "--fator") {
        lim.fator_runner = solver_learnpoker::preflop::nuvem::fator_runner(&x).unwrap_or_else(|e| sair(&e));
    }
    if let Some(x) = numero::<f64>(&args, "--max-horas") {
        lim.max_minutos_parte = 60.0 * x;
    }
    if let Some(x) = numero(&args, "--max-memoria") {
        lim.max_memoria_gb = x;
    }
    let rodada: Option<u32> = numero(&args, "--rodada");
    let spots_caminho = valor(&args, "--spots")
        .map(PathBuf::from)
        .or_else(|| rodada.map(|r| p.pasta_saida.join(format!("{nome}-r{}-spots.json", r.saturating_sub(1)))));

    if let Some(n) = numero::<usize>(&args, "--planejar") {
        let (tarefas, ja) = match spots_caminho.as_ref().filter(|s| s.exists()) {
            Some(s) => {
                let spots = ler_spots(s).unwrap_or_else(|e| sair(&e));
                tarefas_da_rodada(&p, &c, &spots, lim.fator_runner)
            }
            None => {
                let familias: Vec<String> = match representantes(&c.formato) {
                    Some(l) => l.iter().map(|(f, _)| f.to_string()).collect(),
                    None => familias_da_arvore(&montar_arvore(&c).unwrap_or_else(|e| sair(&e))),
                };
                (tarefas_sem_spots(&familias, &p.flops, lim.fator_runner), 0)
            }
        };
        let partes = dividir(tarefas, n, &lim).unwrap_or_else(|e| sair(&e));
        if args.iter().any(|a| a == "--json") {
            let ocupadas: Vec<usize> = partes.iter().filter(|p| !p.tarefas.is_empty()).map(|p| p.indice).collect();
            let horas: Vec<f64> = partes.iter().map(|p| (p.minutos / 60.0 * 100.0).round() / 100.0).collect();
            println!("{}", serde_json::json!({ "de": n, "partes": ocupadas, "horas": horas, "ja_feitos": ja }));
        } else {
            imprimir_plano(&partes, ja, &lim);
        }
        return;
    }

    let rodada = rodada.unwrap_or_else(|| sair("falta --rodada N"));
    let spots_caminho = spots_caminho.unwrap();
    let spots = ler_spots(&spots_caminho).unwrap_or_else(|e| sair(&e));
    let mut log = |l: &str| eprintln!("  {l}");

    if let Some(i) = numero::<usize>(&args, "--parte") {
        let n: usize = numero(&args, "--de").unwrap_or_else(|| sair("--parte pede --de N"));
        let saida = valor(&args, "--saida-parte").map(PathBuf::from).unwrap_or_else(|| sair("--parte pede --saida-parte <pasta>"));
        let (tarefas, ja) = tarefas_da_rodada(&p, &c, &spots, lim.fator_runner);
        let partes = dividir(tarefas, n, &lim).unwrap_or_else(|e| sair(&e));
        let parte = partes.iter().find(|x| x.indice == i).unwrap_or_else(|| sair(&format!("a parte {i} não existe (1 a {n})")));
        println!(
            "{nome} rodada {rodada}, parte {i} de {n}: {} solves, {:.2} h estimadas ({ja} solves da rodada já feitos)",
            parte.tarefas.len(),
            parte.minutos / 60.0
        );
        let t0 = std::time::Instant::now();
        let feitos = rodar_parte(&p, &c, &spots, parte, &saida, &mut log).unwrap_or_else(|e| sair(&e));
        // resumo para ler o fator real do runner: o tempo de cada solve contra a estimativa
        println!("| solve | estimado no runner (min) | real (min) | real / notebook |");
        println!("|---|---|---|---|");
        let (mut est, mut real) = (0.0, 0.0);
        for (t, s) in &feitos {
            let notebook = t.minutos / lim.fator_runner;
            println!("| {} | {:.1} | {:.1} | {:.2} |", t.nome(), t.minutos, s / 60.0, s / 60.0 / notebook);
            est += t.minutos;
            real += s / 60.0;
        }
        let razao = if est > 0.0 { real / (est / lim.fator_runner) } else { 0.0 };
        println!("| total | {est:.1} | {real:.1} | {razao:.2} |");
        println!("parte {i}: {} solves em {:.1} min, brutos em {}", feitos.len(), t0.elapsed().as_secs_f64() / 60.0, saida.display());
        return;
    }

    if let Some(lista) = valor(&args, "--juntar") {
        let pastas: Vec<PathBuf> = lista.split(',').map(PathBuf::from).collect();
        let f = juntar_partes(&p, &c, rodada, &spots, &pastas, &mut log).unwrap_or_else(|e| sair(&e));
        for (fam, x) in &f {
            println!("{fam}: {} flops, exploitability média {:.3}% do pote", x.n_flops, x.exploitability_media_pct);
        }
        println!("juntado em {}", p.pasta_realizacao.join(format!("r{rodada}")).display());
        return;
    }

    // a rodada inteira (ou só algumas famílias), pela mesma função do laço
    let spots: BTreeMap<String, SpotFamilia> = match valor(&args, "--familias") {
        Some(l) => l
            .split(',')
            .map(|f| {
                let f = f.trim().to_string();
                let s = spots.get(&f).cloned().unwrap_or_else(|| sair(&format!("{} não tem a família {f}", spots_caminho.display())));
                (f, s)
            })
            .collect(),
        None => spots,
    };
    let (f, solves, ja) = medir_spots(&p, &c, rodada, &spots, &mut log).unwrap_or_else(|e| sair(&e));
    for (fam, x) in &f {
        println!("{fam}: gravado em {}", p.pasta_realizacao.join(format!("r{rodada}/{fam}.json")).display());
        for a in &x.avisos {
            println!("  aviso: {a}");
        }
    }
    println!("{solves} solves, {ja} já feitos");
}
