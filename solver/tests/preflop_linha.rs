//! `preflop-linha`: os ranges de uma linha das folhas do pré-flop, como o `posflop.yml` os lê.
//! Não precisa das tabelas de equity (as folhas são montadas à mão).

use solver_learnpoker::preflop::classes::CLASSES;
use solver_learnpoker::preflop::exportar::{range_da_linha, FolhaRanges, FolhasRanges};
use std::path::PathBuf;
use std::process::Command;

fn pesos(f: impl Fn(&str) -> f64) -> Vec<f64> {
    CLASSES.iter().map(|c| f(c)).collect()
}

fn folhas() -> FolhasRanges {
    FolhasRanges {
        formato: "6max".into(),
        hash_config: "h".into(),
        rodada: 2,
        folhas: vec![
            FolhaRanges {
                linha: "BTN raise 2.5, BB call".into(),
                jogadores: vec!["BB".into(), "BTN".into()],
                pesos: vec![pesos(|c| if c.starts_with('K') { 0.5 } else { 0.0 }), pesos(|c| if c == "AA" { 1.0 } else { 0.0 })],
            },
            FolhaRanges {
                linha: "UTG raise 2.5, HJ call, BB call".into(),
                jogadores: vec!["BB".into(), "UTG".into(), "HJ".into()],
                pesos: vec![pesos(|_| 1.0), pesos(|_| 1.0), pesos(|_| 1.0)],
            },
        ],
    }
}

fn arquivo(nome: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("preflop-linha");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(nome);
    std::fs::write(&p, serde_json::to_string(&folhas()).unwrap()).unwrap();
    p
}

#[test]
fn imprime_os_ranges_e_o_erro_de_cada_linha() {
    let p = arquivo("6max-folhas.json");
    // com os folds, como o histórico do app escreve, a linha é a mesma
    let o = Command::new(env!("CARGO_BIN_EXE_preflop-linha"))
        .args(["--folhas", p.to_str().unwrap(), "BTN raise 2.5, SB fold, BB call", "BTN raise 2.5, SB raise 11, BTN call", "UTG raise 2.5, HJ call, BB call"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!((v["formato"].as_str(), v["rodada"].as_u64(), v["hash_config"].as_str()), (Some("6max"), Some(2), Some("h")));
    let [oop, ip] = range_da_linha(&folhas(), "BTN raise 2.5, BB call").unwrap();
    let l = &v["linhas"];
    assert_eq!(l[0]["jogadores"], serde_json::json!(["BB", "BTN"]));
    assert_eq!((l[0]["oop"].as_str().unwrap(), l[0]["ip"].as_str().unwrap()), (oop.as_str(), ip.as_str()));
    assert_eq!(l[0]["ip"], "AA");
    assert!(l[1]["erro"].as_str().unwrap().contains("não chega ao flop"), "{}", l[1]);
    assert!(l[2]["erro"].as_str().unwrap().contains("3 jogadores"), "{}", l[2]);
}

#[test]
fn recusa_sem_linha_e_arquivo_que_nao_abre() {
    let o = Command::new(env!("CARGO_BIN_EXE_preflop-linha")).args(["--folhas", "nao-existe.json", "BTN raise 2.5, BB call"]).output().unwrap();
    assert!(!o.status.success());
    let p = arquivo("outro.json");
    let o = Command::new(env!("CARGO_BIN_EXE_preflop-linha")).args(["--folhas", p.to_str().unwrap()]).output().unwrap();
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("uso"));
}
