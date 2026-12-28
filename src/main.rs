//! Enuma Elish Tests (EET), linha de comando.
//!
//! Comandos do EET: `fixture`, `render`, `smoke`, `serve`, `cliente`,
//! `shot3d` e `jogar3d`. A interface Java chama `render` e mostra as
//! camadas, e o botao Jogar 3D chama `jogar3d`; o `serve` sobe o
//! servidor em loopback e o `cliente` pede camada a ele.
//!
//! `shot3d` e `jogar3d` sao o EET juntando as pecas: mundo e scatter
//! do Enki, cor, agua e ceu da Ishtar dentro do `Renderer` dela,
//! arvores dela como modelo. Exemplo:
//! `eet jogar3d --world-file mundo.bin --seed 7 --hora 10.5 --walk --speed 8 --mesh 1024`
//! `eet shot3d --bin mundo.bin --seed 7 --hora 10.5 --out amostras`
//!
//! Comandos do Enki puro, delegados para `enki::app` sem copia de
//! codigo: `run` abre o mundo em 3D no app dela, sem Ishtar e sem
//! props locais, `shot` renderiza um quadro 3D offscreen com
//! `--eye/--target`, e `gen`, `map`, `params`, `species` e `plant`
//! sao os mesmos do binario dela.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use eet::{carregar_bin, cliente_receber, cliente_tcp, fixture, gravar_bin, servir_tcp, smoke, Camada, Servidor};

struct Opcoes {
    bin: Option<PathBuf>,
    semente: i64,
    hora: f32,
    grade: usize,
    saida: PathBuf,
    endereco: String,
    camada: String,
    walk: bool,
    speed: f32,
    mesh: usize,
    view: f32,
    width: u32,
    height: u32,
    sets: Vec<(String, String)>,
    genero: ishtar::GeneroNuvem,
}

impl Default for Opcoes {
    fn default() -> Self {
        Opcoes {
            bin: None,
            semente: 7,
            hora: 10.5,
            grade: 384,
            saida: PathBuf::from("amostras"),
            endereco: "127.0.0.1:4711".to_string(),
            camada: "composto".to_string(),
            walk: false,
            speed: 8.0,
            mesh: 1024,
            view: 0.0,
            width: 1600,
            height: 900,
            sets: Vec::new(),
            genero: ishtar::GeneroNuvem::Cumulus,
        }
    }
}

fn analisar(args: &[String]) -> Result<Opcoes, String> {
    let mut op = Opcoes::default();
    let mut i = 0;
    while i < args.len() {
        let valor = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| "faltou valor da opcao".to_string())
        };
        match args[i].as_str() {
            "--bin" | "--world-file" => op.bin = Some(PathBuf::from(valor(&mut i)?)),
            "--walk" => op.walk = true,
            "--speed" => op.speed = valor(&mut i)?.parse().map_err(|_| "speed invalida")?,
            "--mesh" => op.mesh = valor(&mut i)?.parse().map_err(|_| "mesh invalida")?,
            "--view" => op.view = valor(&mut i)?.parse().map_err(|_| "view invalida")?,
            "--w" => op.width = valor(&mut i)?.parse().map_err(|_| "largura invalida")?,
            "--h" => op.height = valor(&mut i)?.parse().map_err(|_| "altura invalida")?,
            "--set" => {
                let v = valor(&mut i)?;
                match v.split_once('=') {
                    Some((k, val)) => op.sets.push((k.trim().to_string(), val.trim().to_string())),
                    None => return Err(format!("--set espera chave=valor (recebi {v})")),
                }
            }
            "--seed" => op.semente = valor(&mut i)?.parse().map_err(|_| "seed invalida")?,
            "--genero" => {
                let v = valor(&mut i)?;
                op.genero = ishtar::GeneroNuvem::de_nome(&v)
                    .ok_or_else(|| format!("genero desconhecido {v}"))?;
            }
            "--hora" => op.hora = valor(&mut i)?.parse().map_err(|_| "hora invalida")?,
            "--grade" => op.grade = valor(&mut i)?.parse().map_err(|_| "grade invalida")?,
            "--out" => op.saida = PathBuf::from(valor(&mut i)?),
            "--endereco" => op.endereco = valor(&mut i)?,
            "--camada" => op.camada = valor(&mut i)?,
            outro => return Err(format!("opcao desconhecida {outro}")),
        }
        i += 1;
    }
    Ok(op)
}

fn servidor_de(op: &Opcoes) -> Result<Servidor, String> {
    let mundo = match &op.bin {
        Some(caminho) => {
            let mundo = carregar_bin(caminho)?;
            println!(
                "mundo do Enki {}: grade {}x{}, {:.0} m de lado, mar {:.1} m, terra seca pelo gabarito {}, agua pelo gabarito {}",
                caminho.display(),
                mundo.n,
                mundo.n,
                mundo.mundo_m,
                mundo.mar_m,
                mundo.terra_seca_teste(),
                mundo.agua_teste()
            );
            mundo
        }
        None => {
            let mundo = fixture(op.semente, op.grade);
            println!(
                "fixture sintetica do EET (nao e saida do Enki): grade {}x{}, terra seca pelo gabarito {}, agua pelo gabarito {}",
                mundo.n,
                mundo.n,
                mundo.terra_seca_teste(),
                mundo.agua_teste()
            );
            mundo
        }
    };
    let mut servidor = Servidor::novo(mundo, op.semente, op.hora);
    servidor.genero_nuvem = op.genero;
    println!(
        "props do scatter real do Enki: {} no total, {} arvores {:?}",
        servidor.props.len(),
        servidor.total_arvores(),
        servidor.arvores_por_especie()
    );
    let conc = servidor.concordancia_agua_teste();
    println!(
        "agua so da Ishtar: {} celulas, concordancia com o gabarito water precisao {:.3} revocacao {:.3} acuracia {:.3} IoU {:.3}",
        servidor.superficie.celulas_com_agua(),
        conc.precisao(),
        conc.revocacao(),
        conc.acuracia(),
        conc.iou()
    );
    Ok(servidor)
}

fn executar(comando: &str, op: &Opcoes) -> Result<(), String> {
    match comando {
        "fixture" => {
            let mundo = fixture(op.semente, op.grade);
            gravar_bin(&mundo, &op.saida)?;
            println!("fixture gravada em {} no formato TMNKWRLD", op.saida.display());
            Ok(())
        }
        "render" => {
            let mut servidor = servidor_de(op)?;
            std::fs::create_dir_all(&op.saida).map_err(|e| e.to_string())?;
            for camada in Camada::todas() {
                let textura = servidor.camada(camada)?;
                let caminho = op.saida.join(format!("{}.png", camada.nome()));
                ishtar::escrever_png(&textura, &caminho).map_err(|e| e.to_string())?;
                let pacote = servidor.pacote(camada)?;
                println!(
                    "{} {}x{} geracao {:.1} ms pacote {} bytes -> {}",
                    camada.nome(),
                    textura.pedido.largura,
                    textura.pedido.altura,
                    textura.tempo_geracao.as_secs_f64() * 1000.0,
                    pacote.len(),
                    caminho.display()
                );
            }
            Ok(())
        }
        "smoke" => {
            let relatorio = smoke(op.semente)?;
            for linha in &relatorio.linhas {
                println!("{linha}");
            }
            println!("smoke: {} checagens, tudo passou", relatorio.checagens);
            Ok(())
        }
        "serve" => {
            let mut servidor = servidor_de(op)?;
            servir_tcp(&mut servidor, &op.endereco)
        }
        "cliente" => {
            let pacote = cliente_tcp(&op.endereco, &op.camada)?;
            let (largura, altura, rgba) = cliente_receber(&pacote)?;
            println!(
                "cliente recebeu {} {}x{} pacote {} bytes hash conferido",
                op.camada,
                largura,
                altura,
                pacote.len()
            );
            if op.saida != Path::new("amostras") {
                let textura = ishtar::Textura {
                    pedido: ishtar::Pedido::novo(ishtar::Tipo::Classificacao, op.semente, largura, altura),
                    rgba,
                    tempo_geracao: std::time::Duration::ZERO,
                };
                ishtar::escrever_png(&textura, &op.saida).map_err(|e| e.to_string())?;
                println!("gravado em {}", op.saida.display());
            }
            Ok(())
        }
        "shot3d" | "jogar3d" => {
            enki::terrain::tuning::init(&op.sets)?;
            let op3d = eet::render3d::Opcoes3d {
                bin: op.bin.clone(),
                semente: op.semente,
                hora: op.hora,
                saida: op.saida.clone(),
                grade: op.grade,
                walk: op.walk,
                speed: op.speed,
                mesh: op.mesh,
                view: op.view,
                width: op.width,
                height: op.height,
                genero_nuvem: op.genero,
            };
            if comando == "shot3d" {
                eet::render3d::shot3d(&op3d)?;
            } else {
                eet::render3d::jogar3d(&op3d)?;
            }
            Ok(())
        }
        outro => Err(format!(
            "comando desconhecido {outro}. Use fixture, render, smoke, serve, cliente, shot3d ou jogar3d."
        )),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(comando) = args.first() else {
        eprintln!("uso: eet <fixture|render|smoke|serve|cliente|shot3d|jogar3d> [--bin mundo.bin] [--seed N] [--hora H] [--grade N] [--out caminho] [--endereco host:porta] [--camada nome] [--genero nome] [--walk] [--speed N] [--mesh N]");
        eprintln!("     eet <run|shot|gen|map|params|species|plant> [opcoes do Enki, ex.: --world-file mundo.bin --walk]");
        return ExitCode::FAILURE;
    };
    // o app da Haruna le os argumentos do processo: como o comando ja
    // esta em args[1] no formato que ela espera, delegar e direto
    if matches!(comando.as_str(), "run" | "shot" | "gen" | "map" | "params" | "species" | "plant") {
        enki::app::main();
        return ExitCode::SUCCESS;
    }
    match analisar(&args[1..]).and_then(|op| executar(comando, &op)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(erro) => {
            eprintln!("erro: {erro}");
            ExitCode::FAILURE
        }
    }
}
