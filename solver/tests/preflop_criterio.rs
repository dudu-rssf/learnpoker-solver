//! Medição (não é teste de aceitação): o ruído do critério de parada entre dois solves do mesmo
//! pré-flop do 6-max cada vez mais precisos (alvo 0,1, 0,05 e 0,025 bb/100). Se o critério não
//! passa nem entre dois solves do mesmo jogo, o laço só termina no amortecimento.
//! `cargo test --release --test preflop_criterio -- --ignored --nocapture` (o job equity da nuvem roda).

use solver_learnpoker::preflop::arvore::{achar_id, ler_config, montar_arvore};
use solver_learnpoker::preflop::cfr::{ev_por_acao, resolver_com};
use solver_learnpoker::preflop::equity::{caminho_equity_hu, ler_equity_hu};
use solver_learnpoker::preflop::equity3::{caminho_equity3, ler_equity3};
use solver_learnpoker::preflop::folhas::semente;
use solver_learnpoker::preflop::jogo::{travas, JogoPreflop};
use solver_learnpoker::preflop::pontofixo::{convergiu, gerar_curados, mudanca_com_ev};

#[test]
#[ignore = "medição de uns minutos; roda na nuvem"]
fn ruido_do_criterio() {
    let c = ler_config(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("preflop/config/6max.json")).unwrap();
    let a = montar_arvore(&c).unwrap();
    let hu = ler_equity_hu(&caminho_equity_hu()).unwrap();
    let tres = ler_equity3(&caminho_equity3()).ok();
    let r = semente(&a);
    let j = JogoPreflop::novo(&a, &hu, tres.as_ref(), &r).unwrap();
    let t = travas(&a).unwrap();
    let nos: Vec<usize> = gerar_curados(&a).iter().map(|id| achar_id(&a, id).unwrap()).collect();
    let (e1, r1) = resolver_com(&j, 20000, 0.1, &t, &mut |_, _| {});
    let (e2, r2) = resolver_com(&j, 20000, 0.05, &t, &mut |_, _| {});
    let (e3, r3) = resolver_com(&j, 20000, 0.025, &t, &mut |_, _| {});
    println!("it {} {} {}", r1.iteracoes, r2.iteracoes, r3.iteracoes);
    for (nome, x, y) in [("0,1 x 0,05", &e1, &e2), ("0,05 x 0,025", &e2, &e3)] {
        let evs = nos.iter().map(|&i| (i, ev_por_acao(&j, y, i))).collect();
        let m = mudanca_com_ev(&a, x, y, &nos, &evs);
        println!("{nome}: media {:.4} ({}), decidida {:.4} ({} {}), classe {:.4}, range {:.4}, convergiu {}", m.max_media_no, m.no_pior_media, m.max_classe_decidida, m.no_pior_decidida, m.classe_pior_decidida, m.max_classe, m.max_range, convergiu(&m));
    }
}
