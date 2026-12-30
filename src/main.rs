//! Enuma Elish Tests (EET), linha de comando.
//!
//! Comandos do EET: `fixture`, `fixture-stream`, `render`,
//! `animacao`, `tempo`, `preview-server`, `stream`, `smoke`,
//! `serve`, `cliente`, `shot3d` e `jogar3d`. A interface Java chama `render` e mostra as
//! camadas, e o botao Jogar 3D chama `jogar3d`; o `serve` sobe o
//! servidor em loopback e o `cliente` pede camada a ele.
//!
//! `shot3d` e `jogar3d` sao o EET juntando as pecas: mundo e scatter
//! do Enki, cor, agua e ceu da Ishtar dentro do `Renderer` dela,
//! arvores dela como modelo. Exemplo:
//! `eet jogar3d --world-file mundo.bin --seed 7 --hora 10.5 --walk --speed 8 --mesh 1024`
//! `eet shot3d --bin mundo.bin --seed 7 --hora 10.5 --out amostras`
//! Cidade do Marduk sobre o mundo: `--cidade` ou `--marduk`
//! com pasta, `cidade.obj`, `cidade-lod1.obj`, `cidade.bin`
//! ou `manifesto.json` no `shot3d` e no `jogar3d`. Com
//! cidade a camera inicial nasce na capital, tecla T cicla
//! assentamentos e teclas 1..9 vao direto.
//!
//! Comandos do Enki puro, delegados para `enki::app` sem copia de
//! codigo: `run` abre o mundo em 3D no app dela, sem Ishtar e sem
//! props locais, `shot` renderiza um quadro 3D offscreen com
//! `--eye/--target`, e `gen`, `map`, `params`, `species` e `plant`
//! sao os mesmos do binario dela.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use eet::streaming::{fixture_stream, progresso, render_regiao, render_visao_geral, MundoStream, OpcoesStream, GRADE_STREAMING};
use eet::{aplicar_nucleos, carregar_bin, cliente_receber, cliente_tcp, fixture, gravar_bin, nucleos_total, resolver_nucleos, servir_tcp, smoke, Camada, Servidor};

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
    tempo_atm: Option<ishtar::TempoAtmosferico>,
    astronomia: Option<ishtar::Astronomia>,
    centro_i: i64,
    centro_j: i64,
    lado: usize,
    chunk: usize,
    cache_mb: usize,
    fila: usize,
    stream: bool,
    animacao: bool,
    velocidade_tempo: f32,
    goticulas: bool,
    vento_dir: f32,
    vento_forca: f32,
    altura_onda: f32,
    tempo: f32,
    sequencia: usize,
    relogio_velocidade: f64,
    relogio_pausado: bool,
    passo_tempo_s: f64,
    nucleos: String,
    cidade: Option<PathBuf>,
    centro_x_m: Option<f64>,
    centro_z_m: Option<f64>,
    assentamento: usize,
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
            camada: "todas".to_string(),
            walk: false,
            speed: 8.0,
            mesh: 1024,
            view: 0.0,
            width: 1600,
            height: 900,
            sets: Vec::new(),
            genero: ishtar::GeneroNuvem::Cumulus,
            tempo_atm: None,
            astronomia: None,
            centro_i: -1,
            centro_j: -1,
            lado: 1024,
            chunk: 512,
            cache_mb: 256,
            fila: 8,
            stream: false,
            animacao: true,
            velocidade_tempo: 1.0,
            goticulas: true,
            vento_dir: 35.0,
            vento_forca: 6.0,
            altura_onda: 0.35,
            tempo: 0.0,
            sequencia: 0,
            relogio_velocidade: 60.0,
            relogio_pausado: false,
            passo_tempo_s: 1800.0,
            nucleos: "todos".to_string(),
            cidade: None,
            centro_x_m: None,
            centro_z_m: None,
            assentamento: 1,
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
            // Cidade do Marduk no 3D: pasta, cidade.obj,
            // cidade-lod1.obj, cidade.bin ou manifesto.json.
            // Os dois resolvem igual no leitor, LOD1 e
            // manifesto ao lado do OBJ resolvido.
            "--cidade" | "--marduk" => op.cidade = Some(PathBuf::from(valor(&mut i)?)),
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
            "--tempo-atm" => {
                let v = valor(&mut i)?;
                op.tempo_atm = Some(ishtar::TempoAtmosferico::preset(&v)
                    .ok_or_else(|| format!("preset de tempo desconhecido {v}"))?);
                op.genero = ishtar::GeneroNuvem::Tempo;
            }
            "--temp" => if let Some(t) = &mut op.tempo_atm { t.temp_c = valor(&mut i)?.parse().map_err(|_| "temp invalida")?; },
            "--ur-baixa" => if let Some(t) = &mut op.tempo_atm { t.ur[0] = valor(&mut i)?.parse().map_err(|_| "ur invalida")?; },
            "--ur-media" => if let Some(t) = &mut op.tempo_atm { t.ur[1] = valor(&mut i)?.parse().map_err(|_| "ur invalida")?; },
            "--ur-alta" => if let Some(t) = &mut op.tempo_atm { t.ur[2] = valor(&mut i)?.parse().map_err(|_| "ur invalida")?; },
            "--cape" => if let Some(t) = &mut op.tempo_atm { t.cape = valor(&mut i)?.parse().map_err(|_| "cape invalido")?; },
            "--dt-sim" => if let Some(t) = &mut op.tempo_atm { t.dt_sim = valor(&mut i)?.parse().map_err(|_| "dt-sim invalido")?; t.reiniciar = false; },
            "--astronomia" => {
                let v = valor(&mut i)?;
                op.astronomia = if v == "desligada" || v == "-" {
                    None
                } else {
                    Some(ishtar::Astronomia::preset(&v).ok_or_else(|| {
                        format!(
                            "preset de astronomia desconhecido {v}, use {} ou desligada",
                            ishtar::Astronomia::presets().join(", ")
                        )
                    })?)
                };
            }
            // tempo e fase somam ao preset: avancar dias muda a
            // orbita e a fase da lua, avancar a fase gira o planeta
            "--astro-dt" => if let Some(a) = &mut op.astronomia {
                a.t_dias += valor(&mut i)?.parse::<f64>().map_err(|_| "astro-dt invalido")?;
            },
            "--astro-dfase" => if let Some(a) = &mut op.astronomia {
                a.fase_rotacao_rad += valor(&mut i)?.parse::<f64>().map_err(|_| "astro-dfase invalida")?;
            },
            "--astro-t" => if let Some(a) = &mut op.astronomia {
                a.t_dias = valor(&mut i)?.parse().map_err(|_| "astro-t invalido")?;
            },
            "--astro-fase" => if let Some(a) = &mut op.astronomia {
                a.fase_rotacao_rad = valor(&mut i)?.parse().map_err(|_| "astro-fase invalida")?;
            },
            "--astro-lat" => if let Some(a) = &mut op.astronomia {
                a.latitude_rad = valor(&mut i)?.parse::<f64>()
                    .map_err(|_| "astro-lat invalida")?.to_radians();
            },
            "--astro-estrelas" => if let Some(a) = &mut op.astronomia {
                a.n_estrelas = valor(&mut i)?.parse().map_err(|_| "astro-estrelas invalido")?;
            },
            "--astro-ganho-galaxia" => if let Some(a) = &mut op.astronomia {
                a.ganho_galaxia = valor(&mut i)?.parse().map_err(|_| "astro-ganho-galaxia invalido")?;
            },
            "--astro-ganho-nebulosa" => if let Some(a) = &mut op.astronomia {
                a.ganho_nebulosa = valor(&mut i)?.parse().map_err(|_| "astro-ganho-nebulosa invalido")?;
            },
            // Editor de ceu: sem preset, base dois-sois declarada.
            "--sois" => { let v: usize = valor(&mut i)?.parse().map_err(|_| "sois invalido")?;
                let a = op.astronomia.get_or_insert_with(|| ishtar::Astronomia::preset("dois-sois").unwrap());
                *a = a.com_quantidades(v, a.n_luas); },
            "--luas" => { let v: usize = valor(&mut i)?.parse().map_err(|_| "luas invalido")?;
                let a = op.astronomia.get_or_insert_with(|| ishtar::Astronomia::preset("dois-sois").unwrap());
                *a = a.com_quantidades(a.n_sois, v); },
            "--ganho-estrelas" => { let v: f64 = valor(&mut i)?.parse().map_err(|_| "ganho-estrelas invalido")?;
                op.astronomia.get_or_insert_with(|| ishtar::Astronomia::preset("dois-sois").unwrap()).ganho_estrelas = v; },
            "--ganho-luar" => { let v: f64 = valor(&mut i)?.parse().map_err(|_| "ganho-luar invalido")?;
                op.astronomia.get_or_insert_with(|| ishtar::Astronomia::preset("dois-sois").unwrap()).ganho_luar = v; },
            "--exposicao" => { let v: f64 = valor(&mut i)?.parse().map_err(|_| "exposicao invalida")?;
                op.astronomia.get_or_insert_with(|| ishtar::Astronomia::preset("dois-sois").unwrap()).exposicao = v; },
            "--cor-forte" => { let v: f64 = valor(&mut i)?.parse().map_err(|_| "cor-forte invalida")?;
                op.astronomia.get_or_insert_with(|| ishtar::Astronomia::preset("dois-sois").unwrap()).cor_forte = v; },
            "--relogio-velocidade" => op.relogio_velocidade = valor(&mut i)?.parse().map_err(|_| "relogio-velocidade invalida")?,
            "--relogio-pausado" => op.relogio_pausado = true,
            "--passo-tempo" => op.passo_tempo_s = valor(&mut i)?.parse().map_err(|_| "passo-tempo invalido")?,
            "--nucleos" => op.nucleos = valor(&mut i)?,
            "--hora" => op.hora = valor(&mut i)?.parse().map_err(|_| "hora invalida")?,
            "--grade" => op.grade = valor(&mut i)?.parse().map_err(|_| "grade invalida")?,
            "--out" => op.saida = PathBuf::from(valor(&mut i)?),
            "--endereco" => op.endereco = valor(&mut i)?,
            "--camada" => op.camada = valor(&mut i)?,
            "--centro-i" => op.centro_i = valor(&mut i)?.parse().map_err(|_| "centro-i invalido")?,
            "--centro-x-m" => op.centro_x_m = Some(valor(&mut i)?.parse().map_err(|_| "centro-x-m invalido")?),
            "--centro-z-m" => op.centro_z_m = Some(valor(&mut i)?.parse().map_err(|_| "centro-z-m invalido")?),
            "--assentamento" => op.assentamento = valor(&mut i)?.parse::<usize>().map_err(|_| "assentamento invalido")?.max(1),
            "--centro-j" => op.centro_j = valor(&mut i)?.parse().map_err(|_| "centro-j invalido")?,
            "--lado" => op.lado = valor(&mut i)?.parse().map_err(|_| "lado invalido")?,
            "--chunk" => op.chunk = valor(&mut i)?.parse().map_err(|_| "chunk invalido")?,
            "--cache-mb" | "--memoria-mb" => op.cache_mb = valor(&mut i)?.parse().map_err(|_| "cache-mb invalido")?,
            "--fila" => op.fila = valor(&mut i)?.parse().map_err(|_| "fila invalida")?,
            "--stream" => op.stream = true,
            "--animacao" => op.animacao = true,
            "--sem-animacao" => op.animacao = false,
            "--goticulas" => op.goticulas = true,
            "--sem-goticulas" => op.goticulas = false,
            "--velocidade-tempo" => op.velocidade_tempo = valor(&mut i)?.parse().map_err(|_| "velocidade-tempo invalida")?,
            "--vento-dir" => op.vento_dir = valor(&mut i)?.parse().map_err(|_| "vento-dir invalido")?,
            "--vento-forca" => op.vento_forca = valor(&mut i)?.parse().map_err(|_| "vento-forca invalida")?,
            "--altura-onda" => op.altura_onda = valor(&mut i)?.parse().map_err(|_| "altura-onda invalida")?,
            "--tempo" => op.tempo = valor(&mut i)?.parse().map_err(|_| "tempo invalido")?,
            "--sequencia" => op.sequencia = valor(&mut i)?.parse().map_err(|_| "sequencia invalida")?,
            outro => return Err(format!("opcao desconhecida {outro}")),
        }
        i += 1;
    }
    if let Some(a) = &mut op.astronomia {
        a.validar_editor();
    }
    Ok(op)
}

fn servidor_de(op: &Opcoes) -> Result<Servidor, String> {
    let mundo = match &op.bin {
        Some(caminho) => {
            let t = Instant::now();
            let mundo = carregar_bin(caminho)?;
            println!("tempo carregar .bin {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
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
    servidor.tempo_atm = op.tempo_atm;
    servidor.astronomia = op.astronomia;
    servidor.relogio_velocidade = op.relogio_velocidade;
    servidor.relogio_pausado = op.relogio_pausado;
    servidor.vento_dir = op.vento_dir;
    servidor.vento_forca = op.vento_forca;
    servidor.altura_onda = op.altura_onda;
    println!(
        "props do scatter real do Enki: {} no total, {} arvores {:?}",
        servidor.props.len(),
        servidor.total_arvores(),
        servidor.arvores_por_especie()
    );
    let t = Instant::now();
    let conc = servidor.concordancia_agua_teste();
    println!("tempo concordancia agua {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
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

/// Mundo grande entra em streaming sozinho: grade acima do limite
/// ou `--stream` forcado, sempre com `.bin`.
fn streaming_ativo(op: &Opcoes) -> Result<Option<MundoStream>, String> {
    let Some(caminho) = &op.bin else { return Ok(None) };
    let stream = MundoStream::abrir(caminho)?;
    if op.stream || stream.cab.n > GRADE_STREAMING {
        println!(
            "streaming: mundo grade {}x{}, {:.0} m de lado, arquivo {:.1} MiB, abertura so pelo cabecalho",
            stream.cab.n,
            stream.cab.n,
            stream.cab.mundo_m,
            stream.cab.bytes_arquivo as f64 / 1048576.0
        );
        Ok(Some(stream))
    } else {
        Ok(None)
    }
}

fn opcoes_stream(op: &Opcoes) -> OpcoesStream {
    OpcoesStream {
        centro_i: op.centro_i,
        centro_j: op.centro_j,
        lado: op.lado,
        chunk: op.chunk,
        cache_bytes: op.cache_mb * 1024 * 1024,
        fila_limite: op.fila,
        semente: op.semente,
        hora: op.hora,
        genero_nuvem: op.genero,
        tempo_atm: op.tempo_atm,
        astronomia: op.astronomia,
        saida: op.saida.clone(),
    }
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
            if let Some(stream) = streaming_ativo(op)? {
                return render_visao_geral(&stream, op.semente, op.hora, op.genero, op.tempo_atm, op.astronomia, &op.saida);
            }
            let mut servidor = servidor_de(op)?;
            std::fs::create_dir_all(&op.saida).map_err(|e| e.to_string())?;
            // camada pedida e so ela; sem pedido, todas, como antes.
            // --lado menor que a grade e preview adaptativo.
            let camadas: Vec<Camada> = if op.camada == "todas" {
                Camada::todas().to_vec()
            } else {
                vec![Camada::de_nome(&op.camada)
                    .ok_or_else(|| format!("camada desconhecida {}", op.camada))?]
            };
            for camada in camadas {
                let t = Instant::now();
                // mundo grande nunca gera n x n: acima de 1024 celulas
                // o caminho e sempre o amostrado (lado limitado a 1024).
                let n = servidor.mundo.n;
                let textura = if n > 1024 {
                    servidor.camada_preview(camada, op.lado.min(1024))?
                } else if op.lado > 0 && op.lado < n {
                    servidor.camada_preview(camada, op.lado)?
                } else {
                    servidor.camada(camada)?
                };
                let t_camada = t.elapsed();
                let caminho = op.saida.join(format!("{}.png", camada.nome()));
                let t = Instant::now();
                ishtar::escrever_png(&textura, &caminho).map_err(|e| e.to_string())?;
                let t_png = t.elapsed();
                let t = Instant::now();
                let pacote = textura.serializar_comprimido();
                println!(
                    "tempo {}: camada {:.1} ms, png {:.1} ms, pacote da mesma textura {:.1} ms",
                    camada.nome(),
                    t_camada.as_secs_f64() * 1000.0,
                    t_png.as_secs_f64() * 1000.0,
                    t.elapsed().as_secs_f64() * 1000.0
                );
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
        "animacao" => {
            let mut servidor = servidor_de(op)?;
            std::fs::create_dir_all(&op.saida).map_err(|e| e.to_string())?;
            let camada = Camada::de_nome(&op.camada)
                .ok_or_else(|| format!("camada desconhecida {}", op.camada))?;
            let passos = if op.sequencia == 0 { 4 } else { op.sequencia };
            let lado = op.lado.min(1024);
            let mut anterior: Option<Vec<u8>> = None;
            for passo in 0..=passos {
                let tempo = op.tempo + passo as f32 * 0.5;
                let t = Instant::now();
                let textura = servidor.camada_preview_tempo(camada, lado, tempo)?;
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                let dif = anterior.as_ref().map(|a| {
                    textura.rgba.iter().zip(a)
                        .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as f64)
                        .sum::<f64>() / textura.rgba.len() as f64
                }).unwrap_or(0.0);
                let caminho = op.saida.join(format!("{}-tempo-{}.png", camada.nome(), passo));
                ishtar::escrever_png(&textura, &caminho).map_err(|e| e.to_string())?;
                println!(
                    "animacao {} t {:.1} s diferenca do quadro anterior {:.3} por canal, camada {:.1} ms -> {}",
                    camada.nome(), tempo, dif, ms, caminho.display()
                );
                anterior = Some(textura.rgba);
            }
            println!(
                "quedas dagua: {} bordas, vazao total {:.1} m3/s",
                servidor.quedas.len(),
                servidor.quedas.iter().map(|q| q.vazao as f64).sum::<f64>()
            );
            Ok(())
        }
        "tempo" => {
            // Sequencia de tempo acelerado do simulador: cada
            // passo avanca o relogio e renderiza ceu e composto,
            // provando clima, nuvem e sol mudando juntos.
            let mut servidor = servidor_de(op)?;
            std::fs::create_dir_all(&op.saida).map_err(|e| e.to_string())?;
            let passos = if op.sequencia == 0 { 4 } else { op.sequencia };
            let lado = op.lado.min(512);
            let mut anterior: Option<Vec<u8>> = None;
            for passo in 0..=passos {
                if passo > 0 {
                    servidor.passo_relogio(op.passo_tempo_s);
                }
                let t = Instant::now();
                let ceu = servidor.textura_ceu(512, 256)?;
                let composto = servidor.camada_preview(Camada::Composto, lado)?;
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                let dif = anterior.as_ref().map(|a| {
                    ceu.rgba.iter().zip(a)
                        .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as f64)
                        .sum::<f64>() / ceu.rgba.len() as f64
                }).unwrap_or(0.0);
                let caminho_ceu = op.saida.join(format!("tempo-ceu-{passo}.png"));
                let caminho_comp = op.saida.join(format!("tempo-composto-{passo}.png"));
                ishtar::escrever_png(&ceu, &caminho_ceu).map_err(|e| e.to_string())?;
                ishtar::escrever_png(&composto, &caminho_comp).map_err(|e| e.to_string())?;
                println!(
                    "tempo acelerado passo {passo} simulado {:.0} s hora {:.2} diferenca ceu {:.3} por canal, ceu e composto em {ms:.1} ms -> {} {}",
                    servidor.tempo_simulado_s, servidor.hora, dif,
                    caminho_ceu.display(), caminho_comp.display()
                );
                anterior = Some(ceu.rgba);
            }
            Ok(())
        }
        "preview-server" => preview_server(op),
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
        "stream" => {
            let Some(caminho) = &op.bin else {
                return Err("stream precisa de --bin mundo.bin".to_string());
            };
            let stream = MundoStream::abrir(caminho)?;
            println!(
                "streaming: mundo grade {}x{}, {:.0} m de lado, arquivo {:.1} MiB, abertura so pelo cabecalho",
                stream.cab.n,
                stream.cab.n,
                stream.cab.mundo_m,
                stream.cab.bytes_arquivo as f64 / 1048576.0
            );
            progresso(0.01, "mundo aberto por streaming", 0.0);
            let caminhos = render_regiao(&stream, &opcoes_stream(op))?;
            for caminho in caminhos {
                println!("regiao -> {}", caminho.display());
            }
            Ok(())
        }
        "fixture-stream" => {
            let bytes = fixture_stream(&op.saida, op.grade, op.semente)?;
            println!(
                "fixture grande sintetica grade {} gravada em {} com {} bytes, em streaming linha a linha",
                op.grade,
                op.saida.display(),
                bytes
            );
            Ok(())
        }
        "shot3d" | "jogar3d" => {
            enki::terrain::tuning::init(&op.sets)?;
            let mut op3d = eet::render3d::Opcoes3d {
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
                tempo_atm: op.tempo_atm,
                astronomia: op.astronomia,
                animacao: op.animacao,
                velocidade_tempo: op.velocidade_tempo,
                goticulas: op.goticulas,
                vento_dir: op.vento_dir,
                vento_forca: op.vento_forca,
                altura_onda: op.altura_onda,
                tempo_animacao: op.tempo,
                sequencia: op.sequencia,
                relogio_velocidade: op.relogio_velocidade,
                relogio_pausado: op.relogio_pausado,
                cidade: op.cidade.clone(),
                assentamento_inicial: op.assentamento.saturating_sub(1),
                minimapa_mundo: None,
                fundo_amostra: None,
                streaming: None,
                regiao_lado: 1536,
                tempo_simulado_s: 0.0,
                preparo_regiao_rapido: false,
                cidade_pacote: None,
                textura_agua_reuso: None,
                textura_normal_reuso: None,
            };
            if let Some(stream) = streaming_ativo(op)? {
                // 3D sobre a regiao pedida, extraida por leitura
                // posicionada: o Renderer dela nunca ve a grade inteira
                let lado = if comando == "shot3d" { op.lado } else { op.lado.max(1536) };
                // Com cidade e sem centro pedido, a regiao
                // nasce centrada no assentamento inicial dela.
                // Antes nascia no centro do mundo e a camera
                // teleportava para fora do terreno carregado:
                // cidade ilha flutuando no ceu cinza.
                let centro_cidade = if op.centro_i < 0 && op.centro_x_m.is_none() {
                    op.cidade.as_ref().and_then(|caminho| {
                        let pacote = eet::marduk::carregar_pacote(caminho).ok()?;
                        if !pacote.coordenadas_mundo_enki() {
                            return None;
                        }
                        let lista = pacote.assentamentos_no_mundo([0.0; 3]);
                        let a = lista
                            .get(op.assentamento.saturating_sub(1))
                            .or_else(|| lista.first())?;
                        Some((a.centro_x, a.centro_z, a.nome.clone()))
                    })
                } else {
                    None
                };
                let celula = stream.cab.celula_m() as f64;
                let centro_i = if let Some(x) = op.centro_x_m {
                    (x / celula).round() as i64
                } else if op.centro_i >= 0 {
                    op.centro_i
                } else if let Some((x, _, nome)) = &centro_cidade {
                    println!("streaming 3D: regiao centrada no assentamento {nome} em x {x:.0} m");
                    (x / celula).round() as i64
                } else {
                    stream.cab.n as i64 / 2
                };
                let centro_j = if let Some(z) = op.centro_z_m {
                    (z / celula).round() as i64
                } else if op.centro_j >= 0 {
                    op.centro_j
                } else if let Some((_, z, _)) = &centro_cidade {
                    (z / celula).round() as i64
                } else {
                    stream.cab.n as i64 / 2
                };
                // Minimapa enxerga o mundo inteiro amostrado,
                // mesmo com o 3D sobre uma regiao so.
                {
                    let amostra = stream.ler_amostra(512)?;
                    op3d.minimapa_mundo =
                        Some(std::sync::Arc::new(eet::mundo_enki(&amostra)));
                    op3d.fundo_amostra = Some(std::sync::Arc::new(amostra));
                }
                progresso(0.05, "extraindo regiao do mundo grande", 0.0);
                let mundo = stream.extrair_mundo(centro_i, centro_j, lado)?;
                println!(
                    "streaming 3D: regiao {}x{} em torno de ({}, {}) do mundo grade {}",
                    lado, lado, centro_i, centro_j, stream.cab.n
                );
                progresso(0.15, "regiao extraida, scatter e Ishtar sobre a regiao", 0.0);
                // A janela guarda o mundo aberto por streaming
                // para recentrar a regiao detalhada no jogador
                // em segundo plano. Sem isso andar ate a borda
                // colocava o player sobre o fundo amostrado,
                // a parte escura fora do mundo da foto.
                op3d.regiao_lado = lado;
                op3d.streaming = Some(std::sync::Arc::new(stream));
                if comando == "shot3d" {
                    eet::render3d::shot3d_de_mundo(&op3d, mundo)?;
                } else {
                    eet::render3d::jogar3d_de_mundo(&op3d, mundo)?;
                }
            } else if comando == "shot3d" {
                eet::render3d::shot3d(&op3d)?;
            } else {
                eet::render3d::jogar3d(&op3d)?;
            }
            Ok(())
        }
        outro => Err(format!(
            "comando desconhecido {outro}. Use fixture, fixture-stream, render, animacao, tempo, preview-server, stream, smoke, serve, cliente, shot3d ou jogar3d."
        )),
    }
}


/// Limite de nucleos por fracao, pedido de Mateus em 2026-12-29
/// para ver o minimo do minimo: `1/8`, `1/4`, `1/2`, `todos` ou
/// numero absoluto. No Linux o processo reexecuta sob `taskset`
/// com afinidade nos primeiros N nucleos, o que limita geracao,
/// preview, ceu, sombra, fluxo, scatter do Enki e threads Rust
/// de uma vez. Sem taskset ou fora do Linux, vale OpenMP do
/// Fortran e variaveis de pool, declarado no log. GPU e
/// processo externo ja aberto nao sao limitados.
fn limitar_nucleos(args: &[String]) -> Result<Option<ExitCode>, String> {
    let escolha = args.windows(2)
        .find(|j| j[0] == "--nucleos")
        .map(|j| j[1].clone())
        .unwrap_or_else(|| "todos".to_string());
    let total = nucleos_total();
    let n = resolver_nucleos(&escolha, total)?;
    if n < total
        && cfg!(target_os = "linux")
        && std::env::var("EET_NUCLEOS_APLICADO").is_err()
    {
        let lista = (0..n).map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        match std::process::Command::new("taskset")
            .arg("-c").arg(&lista).arg(&exe).args(args)
            .env("EET_NUCLEOS_APLICADO", "1")
            .env("EET_NUCLEOS_TOTAL", total.to_string())
            .env("EET_NUCLEOS_N", n.to_string())
            .status()
        {
            Ok(status) => {
                return Ok(Some(if status.success() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                }));
            }
            Err(e) => {
                eprintln!("nucleos: taskset indisponivel ({e}), limite so por OpenMP e pools");
            }
        }
    }
    let escolha_aplicar = std::env::var("EET_NUCLEOS_N").unwrap_or_else(|_| escolha.clone());
    let (aplicado, _) = aplicar_nucleos(&escolha_aplicar)?;
    let total = std::env::var("EET_NUCLEOS_TOTAL")
        .ok().and_then(|v| v.parse().ok()).unwrap_or(total);
    eprintln!(
        "nucleos: escolha {escolha}, usando {aplicado} de {total} (OpenMP e afinidade onde aplicavel; GPU e processo externo fora do limite)"
    );
    Ok(None)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(comando) = args.first() else {
        eprintln!("uso: eet <fixture|fixture-stream|render|animacao|tempo|preview-server|stream|smoke|serve|cliente|shot3d|jogar3d> [--bin mundo.bin] [--seed N] [--hora H] [--grade N] [--out caminho] [--centro-i N] [--centro-j N] [--lado N] [--chunk N] [--cache-mb N] [--fila N] [--stream] [--genero nome] [--tempo-atm preset] [--astronomia preset] [--astro-dt dias] [--astro-dfase rad] [--walk] [--speed N] [--mesh N] [--cidade|--marduk pasta|cidade.obj|cidade.bin|manifesto.json] [--assentamento N] [--centro-x-m M] [--centro-z-m M] [--nucleos 1/8|1/4|1/2|todos|N]");
        eprintln!("     eet <run|shot|gen|map|params|species|plant> [opcoes do Enki, ex.: --world-file mundo.bin --walk]");
        return ExitCode::FAILURE;
    };
    match limitar_nucleos(&args) {
        Ok(Some(codigo)) => return codigo,
        Ok(None) => {}
        Err(erro) => {
            eprintln!("erro: {erro}");
            return ExitCode::FAILURE;
        }
    }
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

/// Servidor de preview persistente para a interface: carrega o mundo,
/// o scatter e a superficie uma vez e atende pedidos de camada em
/// resolucao adaptativa pela entrada padrao, um por linha:
/// `render <id> <camada> <seed> <hora> <genero> <lado> <pasta>`
/// mais blocos opcionais de tempo atmosferico, astronomia, editor
/// de ceu e relogio. Responde
/// `DONE <id> <camada> <ms> <hora_simulada> <tempo_simulado_s> <arquivo>`
/// ou `ERR <id> <msg>`. `sair` encerra. E o que tira o preview ao
/// vivo do custo de processo novo, scatter inteiro e seis camadas
/// a cada mudanca.
///
/// O relogio do simulador mora no servidor e persiste entre
/// pedidos: cada pedido avanca pelo tempo real decorrido desde o
/// anterior, em lote, com a velocidade e a pausa que valiam no
/// intervalo. A hora do pedido e a do slider e so vira salto
/// manual quando muda. Tempo atmosferico e astronomia tambem
/// persistem: a interface manda a base a cada pedido, mas base
/// igual nao recria estado, e base nova preserva o acumulado do
/// relogio, com reinicio atmosferico declarado so na troca de
/// preset. Era o bug de 2026-12-29: velocidade 86400, nuvem
/// parada e 12h o teste inteiro, porque cada pedido resetava
/// hora, cobertura, vento e efemeride.
fn preview_server(op: &Opcoes) -> Result<(), String> {
    use std::io::{BufRead, Write};
    let t0 = Instant::now();
    let mut servidor = servidor_de(op)?;
    println!(
        "PROGRESS 1.00 preview pronto em {:.1} ms, mundo grade {}",
        t0.elapsed().as_secs_f64() * 1000.0,
        servidor.mundo.n
    );
    std::io::stdout().flush().ok();
    // Assinaturas da base mandada pela interface e acumulado do
    // relogio sobre a base da astronomia, para pedido repetido
    // nao recriar estado nem perder t e fase ja avancados.
    let mut atm_base: Option<String> = None;
    let mut atm_preset: Option<String> = None;
    let mut astro_base: Option<String> = None;
    let mut astro_base_t_dias = 0.0f64;
    let mut astro_base_fase = 0.0f64;
    let mut astro_acumulado_dias = 0.0f64;
    let mut astro_acumulado_fase = 0.0f64;
    let stdin = std::io::stdin();
    for linha in stdin.lock().lines() {
        let linha = linha.map_err(|e| e.to_string())?;
        let f: Vec<&str> = linha.split_whitespace().collect();
        if f.is_empty() {
            continue;
        }
        if f[0] == "sair" {
            return Ok(());
        }
        if f[0] != "render" || f.len() < 8 {
            println!("ERR 0 pedido invalido: {linha}");
            std::io::stdout().flush().ok();
            continue;
        }
        let id = f[1];
        let resultado = (|| -> Result<(String, f64, f32, f64), String> {
            let camada = Camada::de_nome(f[2]).ok_or_else(|| format!("camada {}", f[2]))?;
            let seed: i64 = f[3].parse().map_err(|_| "seed")?;
            let hora: f32 = f[4].parse().map_err(|_| "hora")?;
            let genero = ishtar::GeneroNuvem::de_nome(f[5]).ok_or_else(|| "genero".to_string())?;
            let lado: usize = f[6].parse().map_err(|_| "lado")?;
            let pasta = PathBuf::from(f[7]);
            let tempo: f32 = f.get(8).and_then(|v| v.parse().ok()).unwrap_or(0.0);
            servidor.tempo_animacao_pedido(tempo);
            // tempo atmosferico opcional: preset temp ur_b ur_m ur_a cape dt
            // astronomia opcional depois: preset dt_dias dfase_rad,
            // com "-" desligando cada um. A interface manda os dois
            // blocos sempre, posicao fixa; cliente antigo que so
            // manda "-" no tempo continua valendo.
            let num = |i: usize, padrao: f64| {
                f.get(i).and_then(|v| v.parse().ok()).unwrap_or(padrao)
            };
            if let Some(preset) = f.get(9) {
                if *preset != "-" {
                    let mut t = ishtar::TempoAtmosferico::preset(preset)
                        .ok_or_else(|| format!("preset {preset}"))?;
                    t.temp_c = num(10, t.temp_c);
                    t.ur[0] = num(11, t.ur[0]);
                    t.ur[1] = num(12, t.ur[1]);
                    t.ur[2] = num(13, t.ur[2]);
                    t.cape = num(14, t.cape);
                    // Base igual nao recria o estado: cobertura e
                    // vento acumulado persistem entre pedidos.
                    // Parametro novo no mesmo preset preserva o
                    // estado e a cobertura transita para o alvo
                    // novo; preset novo reinicia, declarado.
                    let base = format!(
                        "{preset}|{}|{}|{}|{}|{}",
                        t.temp_c, t.ur[0], t.ur[1], t.ur[2], t.cape
                    );
                    if atm_base.as_deref() != Some(base.as_str()) {
                        if atm_preset.as_deref() == Some(*preset) {
                            if let Some(atual) = servidor.tempo_atm {
                                t.estado_s = atual.estado_s;
                                t.reiniciar = false;
                            }
                        }
                        servidor.tempo_atm = Some(t);
                        atm_base = Some(base);
                        atm_preset = Some(preset.to_string());
                    }
                    servidor.dt_atm_pedido(num(15, 0.0));
                } else {
                    servidor.tempo_atm = None;
                    atm_base = None;
                    atm_preset = None;
                }
            }
            let base_astro = if f.len() > 16 { 16 } else { 10 };
            if let Some(preset) = f.get(base_astro) {
                if *preset != "-" && *preset != "desligada" {
                    // Base igual nao recria a efemeride: t e fase
                    // acumulados pelo relogio persistem. Base nova
                    // reaplica o acumulado sobre ela, para trocar
                    // preset ou editor sem voltar o ceu ao inicio.
                    let base = f[base_astro..(base_astro + 11).min(f.len())].join("|");
                    if astro_base.as_deref() != Some(base.as_str()) {
                        let mut a = ishtar::Astronomia::preset(preset)
                            .ok_or_else(|| format!("preset astronomia {preset}"))?;
                        a.t_dias += num(base_astro + 1, 0.0);
                        a.fase_rotacao_rad += num(base_astro + 2, 0.0);
                        // Editor de ceu depois do bloco astronomia:
                        // sois luas galaxia nebulosa estrelas luar
                        // exposicao cor_forte, relogio vel pausado passo.
                        if f.len() > base_astro + 3 {
                            a = a.com_quantidades(
                                num(base_astro + 3, a.n_sois as f64) as usize,
                                num(base_astro + 4, a.n_luas as f64) as usize,
                            );
                            a.ganho_galaxia = num(base_astro + 5, a.ganho_galaxia);
                            a.ganho_nebulosa = num(base_astro + 6, a.ganho_nebulosa);
                            a.ganho_estrelas = num(base_astro + 7, a.ganho_estrelas);
                            a.ganho_luar = num(base_astro + 8, a.ganho_luar);
                            a.exposicao = num(base_astro + 9, a.exposicao);
                            a.cor_forte = num(base_astro + 10, a.cor_forte);
                            a.validar_editor();
                        }
                        astro_base_t_dias = a.t_dias;
                        astro_base_fase = a.fase_rotacao_rad;
                        a.t_dias += astro_acumulado_dias;
                        a.fase_rotacao_rad = (a.fase_rotacao_rad + astro_acumulado_fase)
                            .rem_euclid(std::f64::consts::TAU);
                        servidor.astronomia = Some(a);
                        astro_base = Some(base);
                    }
                } else {
                    servidor.astronomia = None;
                    astro_base = None;
                }
            }
            // Relogio antes do slider: o pedido avanca pelo tempo
            // real decorrido e o passo vale uma vez por mudanca;
            // slider com valor novo depois e salto manual e vence.
            // Cliente antigo sem bloco de relogio avanca com a
            // velocidade e a pausa ja vigentes no servidor.
            let (velocidade, pausado, passo) = if f.len() > base_astro + 11 {
                (
                    num(base_astro + 11, 60.0),
                    num(base_astro + 12, 0.0) > 0.5,
                    num(base_astro + 13, 0.0),
                )
            } else {
                (servidor.relogio_velocidade, servidor.relogio_pausado, 0.0)
            };
            servidor.relogio_pedido(velocidade, pausado, passo);
            let t = Instant::now();
            let t_scatter = servidor.atualizar(seed, hora, genero);
            if t_scatter > 0.0 {
                println!("tempo scatter seed nova {t_scatter:.1} ms");
            }
            if let Some(a) = servidor.astronomia {
                astro_acumulado_dias = a.t_dias - astro_base_t_dias;
                astro_acumulado_fase = a.fase_rotacao_rad - astro_base_fase;
            }
            let n = servidor.mundo.n;
            let textura = if n > 1024 {
                servidor.camada_preview(camada, lado.min(1024))?
            } else if lado > 0 && lado < n {
                servidor.camada_preview(camada, lado)?
            } else {
                servidor.camada(camada)?
            };
            std::fs::create_dir_all(&pasta).map_err(|e| e.to_string())?;
            let caminho = pasta.join(format!("{}.png", camada.nome()));
            ishtar::escrever_png(&textura, &caminho).map_err(|e| e.to_string())?;
            Ok((
                caminho.display().to_string(),
                t.elapsed().as_secs_f64() * 1000.0,
                servidor.hora,
                servidor.tempo_simulado_s,
            ))
        })();
        match resultado {
            Ok((caminho, ms, hora_simulada, tempo_simulado)) => println!(
                "DONE {id} {} {ms:.1} {hora_simulada:.4} {tempo_simulado:.1} {caminho}",
                f[2]
            ),
            Err(e) => println!("ERR {id} {e}"),
        }
        std::io::stdout().flush().ok();
    }
    Ok(())
}
