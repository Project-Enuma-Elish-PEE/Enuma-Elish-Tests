//! Enuma Elish Tests (EET), linha de comando.
//!
//! Comandos do EET: `fixture`, `render`, `smoke`, `serve` e `cliente`.
//! A interface Java chama `render` e mostra as camadas; o `serve`
//! sobe o servidor em loopback e o `cliente` pede camada a ele.
//!
//! Comandos do Enki, delegados para `enki::app` sem copia de codigo:
//! `run` abre o mundo em 3D com a camera e o movimento da Haruna
//! (WASD, Shift corre, Espaco pula/sobe, Ctrl desce, F alterna
//! andar/voar, roda muda a velocidade, clique captura o mouse, Esc
//! libera/sai), `shot` renderiza um quadro 3D offscreen com
//! `--eye/--target`, e `gen`, `map`, `params`, `species` e `plant`
//! sao os mesmos do binario dela. Exemplo:
//! `eet run --world-file mundo.bin --walk --speed 8 --mesh 1024`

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
            "--bin" => op.bin = Some(PathBuf::from(valor(&mut i)?)),
            "--seed" => op.semente = valor(&mut i)?.parse().map_err(|_| "seed invalida")?,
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
                "mundo do Enki {}: grade {}x{}, {:.0} m de lado, mar {:.1} m, terra seca {}, agua {}",
                caminho.display(),
                mundo.n,
                mundo.n,
                mundo.mundo_m,
                mundo.mar_m,
                mundo.terra_seca(),
                mundo.agua()
            );
            mundo
        }
        None => {
            let mundo = fixture(op.semente, op.grade);
            println!(
                "fixture sintetica do EET (nao e saida do Enki): grade {}x{}, terra seca {}, agua {}",
                mundo.n,
                mundo.n,
                mundo.terra_seca(),
                mundo.agua()
            );
            mundo
        }
    };
    let servidor = Servidor::novo(mundo, op.semente, op.hora);
    println!("arvores espalhadas: {}", servidor.arvores.len());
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
        outro => Err(format!(
            "comando desconhecido {outro}. Use fixture, render, smoke, serve ou cliente."
        )),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(comando) = args.first() else {
        eprintln!("uso: eet <fixture|render|smoke|serve|cliente> [--bin mundo.bin] [--seed N] [--hora H] [--grade N] [--out caminho] [--endereco host:porta] [--camada nome]");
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
