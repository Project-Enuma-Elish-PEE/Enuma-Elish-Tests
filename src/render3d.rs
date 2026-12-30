//! 3D do EET: Ishtar dentro do render do Enki, arvores do scatter dela.
//!
//! Responsabilidades neste modulo, sem copia do render dela:
//! - Dela (Enki): malha do terreno em chunks com LOD, pipeline de
//!   ceu, modelos dos props, camera e movimento, pelo
//!   `enki::render::Renderer` publico. A superficie de agua dela nao
//!   desenha aqui: o mundo entregue ao render dela vai com `water`
//!   igual a `height`, profundidade zero, entao a malha de agua dela
//!   nasce vazia.
//! - Da Ishtar: a agua inteira, regra da superficie sem o campo
//!   `water`, textura, mapa de normais, Fresnel, especular e o passe
//!   de superficie desenhado pelo EET depois do render dela, mais cor
//!   do terreno, panorama de ceu 1024x512 e, no mapa 2D, a
//!   apresentacao das arvores. Ela so mostra, nao espalha nada. O
//!   campo `water` do `.bin` e so gabarito de teste da concordancia.
//! - Do EET: juntar. Troca `world.color` pela textura da Ishtar antes
//!   de `set_world`, aponta `ENKI_SKY` para o panorama dela antes de
//!   `Renderer::new`, converte os props do scatter real dela para
//!   `PropInst` e roda o laco de janela do `jogar3d` espelhando os
//!   controles dela, porque o app dela nao expoe injecao de textura
//!   nem props locais: no app dela props so vem do servidor Temenanki
//!   no modo connect, e a cor do terreno e a que veio no `.bin`.
//!
//! Proposta para a Haruna, documentada no README: um ponto de ligacao
//! no app dela, props locais do scatter mais textura externa de
//! terreno e ceu, eliminaria este laco duplicado e o `jogar3d`
//! voltaria a ser delegacao pura igual ao `run`.
//!
//! Props por quadro: o scatter do mundo inteiro fica guardado, mas o
//! `set_props` dela desenha toda instancia recebida, sem recorte por
//! distancia, e no app dela props ja vem por regiao do servidor. Entao
//! o EET passa ao render a janela de props ao redor da camera, e na
//! visao geral uma amostra deterministica do mundo inteiro, contando
//! as duas coisas no console. Recorte ou LOD de props dentro do
//! `Renderer` dela e a outra proposta para a Haruna.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use enki::render::{make_depth, Camera, PropInst, Renderer};
use enki::terrain::scatter::species_height;
use enki::terrain::World;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

use crate::{carregar_bin, fixture, Servidor, SolAtual};

const EYE_H: f32 = 1.75;
/// Nevoa unica da cena, a mesma do terreno da Haruna: o
/// `Renderer` dela usa densidade 1,6 dividido pela distancia
/// de vista em metros, na formula 1 menos exp de menos (d
/// vezes densidade) elevado a 1,7, cor 0,58, 0,65, 0,74.
/// Foto de Mateus em 2026-12-29 mostrou arvore branca lavada
/// porque os passes do EET usavam 0,01863 por metro, cerca de
/// cem vezes a densidade do terreno andando, 0,000178 com
/// vista de 9000 m: a 50 m a arvore ja estava 59 por cento
/// nevoa e a 100 m, 94 por cento, enquanto grama e montanha
/// ao lado quase nao tinham nevoa. Agora arvore, cidade, agua
/// e queda recebem esta densidade por uniform, igual ao
/// terreno, e a cor forte da especie volta.
pub fn densidade_nevoa_vista(vista_m: f32, mundo_m: f32) -> f32 {
    let vista = if vista_m > 0.0 { vista_m } else { mundo_m * 1.5 };
    1.6 / vista.max(1.0)
}
pub const COR_NEVOA: [f32; 3] = [0.58, 0.65, 0.74];
/// Far unico da cena. O Renderer da Haruna limita o far pedido
/// a vista vezes 1,25 mais 500 dentro de render_rect. Passes
/// do EET com far maior geravam profundidade incomparavel:
/// fundo amostrado podia cobrir terreno detalhado ou sumir
/// atras dele, placeholder visivel nas fotos de Mateus em
/// 2026-12-29. Todos os passes usam este mesmo far.
pub fn far_efetivo(vista_m: f32, mundo_total_m: f32, regiao_m: f32) -> f32 {
    let pedido = mundo_total_m.max(regiao_m) * 1.8;
    let vista = if vista_m > 0.0 { vista_m } else { regiao_m * 1.5 };
    pedido.min(vista * 1.25 + 500.0)
}

/// Planos do frustum extraidos da matriz view-projecao que os
/// passes proprios ja mandam para a GPU, metodo de
/// Gribb e Hartmann com profundidade wgpu de 0 a 1: esquerda,
/// direita, baixo, cima, perto e longe, normal apontando
/// para dentro e normalizada, para margem valer em metros.
/// Funcao pura, sem GPU, para o smoke provar o recorte.
pub fn planos_frustum(vp: &[f32; 16]) -> [[f32; 4]; 6] {
    let linha = |i: usize| [vp[i], vp[4 + i], vp[8 + i], vp[12 + i]];
    let (r0, r1, r2, r3) = (linha(0), linha(1), linha(2), linha(3));
    let combina = |a: [f32; 4], b: [f32; 4], s: f32| {
        let p = [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2], a[3] + s * b[3]];
        let n = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        if n > 0.0 && n.is_finite() {
            [p[0] / n, p[1] / n, p[2] / n, p[3] / n]
        } else {
            p
        }
    };
    [
        combina(r3, r0, 1.0),
        combina(r3, r0, -1.0),
        combina(r3, r1, 1.0),
        combina(r3, r1, -1.0),
        combina([0.0; 4], r2, 1.0),
        combina(r3, r2, -1.0),
    ]
}

/// Caixa alinhada aos eixos dentro do frustum, com margem em
/// metros somada a caixa antes do teste. Conservadora: so
/// devolve falso quando a caixa inteira esta fora de algum
/// plano, pelo vertice mais favoravel de cada plano. Plano
/// ou caixa com valor nao finito devolve verdadeiro, recorte
/// nunca apaga geometria por conta quebrada.
pub fn caixa_visivel_frustum(
    planos: &[[f32; 4]; 6],
    min: [f32; 3],
    max: [f32; 3],
    margem_m: f32,
) -> bool {
    let margem = if margem_m.is_finite() { margem_m.max(0.0) } else { 0.0 };
    let lo = [
        min[0].min(max[0]) - margem,
        min[1].min(max[1]) - margem,
        min[2].min(max[2]) - margem,
    ];
    let hi = [
        min[0].max(max[0]) + margem,
        min[1].max(max[1]) + margem,
        min[2].max(max[2]) + margem,
    ];
    if lo.iter().chain(hi.iter()).any(|v| !v.is_finite()) {
        return true;
    }
    for p in planos {
        if p.iter().any(|v| !v.is_finite()) {
            return true;
        }
        let x = if p[0] >= 0.0 { hi[0] } else { lo[0] };
        let y = if p[1] >= 0.0 { hi[1] } else { lo[1] };
        let z = if p[2] >= 0.0 { hi[2] } else { lo[2] };
        if p[0] * x + p[1] * y + p[2] * z + p[3] < 0.0 {
            return false;
        }
    }
    true
}

/// Amostra do fundo so vale se for o mundo inteiro. Sem ela,
/// minimapa_mundo cai para a regiao local e subtrair a origem
/// deslocava o fundo inteiro para fora do terreno.
pub fn fundo_amostra_valida(mundo_total_m: f32, amostra_m: f32, regiao_m: f32) -> bool {
    mundo_total_m > regiao_m + 1.0 && (amostra_m - mundo_total_m).abs() <= 1.0
}
/// Vertice global da amostra na cena local da regiao.
pub fn fundo_vertice_local(global_m: f32, origem_m: f32) -> f32 {
    global_m - origem_m
}
/// Tamanhos minimos que o WGSL exige mesmo quando a lista vem
/// vazia. Array runtime em storage precisa caber um elemento:
/// instancia de arvore tem quatro vec4 e matriz de tufo e uma
/// mat4x4, 64 bytes cada. Especie sem tufo gerava buffer de 4
/// bytes e a validacao do wgpu derrubava o 3D no desenho da
/// malha, antes do modo tufo, porque o bind group inteiro e
/// conferido contra o shader.
pub const INSTANCIA_ARVORE_BYTES: u64 = 64;
pub const MATRIZ_TUFO_BYTES: u64 = 64;
pub const UNIFORM_ARVORE_BYTES: u64 = 240;
pub const UNIFORM_CIDADE_BYTES: u64 = 240;
pub const UNIFORM_CEU_BYTES: u64 = 80;
pub const UNIFORM_AGUA_BYTES: u64 = 256;
pub const UNIFORM_QUEDA_BYTES: u64 = 144;

/// Tamanho de buffer GPU para uma lista possivelmente vazia,
/// nunca abaixo de um elemento do layout do shader.
pub fn tamanho_buffer(bytes: usize, minimo_elemento: u64) -> u64 {
    (bytes as u64).max(minimo_elemento)
}
const GRAVITY: f32 = 22.0;
const JUMP_V: f32 = 6.0;

/// Opcoes dos comandos 3D do EET, `shot3d` e `jogar3d`.
#[derive(Clone)]
pub struct Opcoes3d {
    /// `.bin` de mundo do Enki; sem ele, fixture sintetica declarada.
    pub bin: Option<PathBuf>,
    pub semente: i64,
    pub hora: f32,
    /// Pasta de saida do `shot3d`.
    pub saida: PathBuf,
    pub grade: usize,
    pub walk: bool,
    pub speed: f32,
    pub mesh: usize,
    pub view: f32,
    pub width: u32,
    pub height: u32,
    pub genero_nuvem: ishtar::GeneroNuvem,
    pub tempo_atm: Option<ishtar::TempoAtmosferico>,
    /// Astronomia do ceu: panorama com sois, luas, estrelas,
    /// galaxia e nebulosa da efemeride, e sol principal dela
    /// alimentando sombra e iluminacao do terreno.
    pub astronomia: Option<ishtar::Astronomia>,
    /// Agua visivelmente se movendo: tempo de animacao avanca.
    pub animacao: bool,
    /// Velocidade do tempo da agua, 1 e tempo real.
    pub velocidade_tempo: f32,
    /// Goticulas das quedas dagua ligadas.
    pub goticulas: bool,
    /// Direcao do vento em graus, forca em m/s e altura de onda em m.
    pub vento_dir: f32,
    pub vento_forca: f32,
    pub altura_onda: f32,
    /// Tempo de animacao inicial do shot3d, em segundos.
    pub tempo_animacao: f32,
    /// Quadros extras da sequencia de movimento no shot3d.
    pub sequencia: usize,
    /// Relogio do simulador no jogar3d: segundos simulados por
    /// segundo real e pausa inicial. Teclas P, colchetes e ponto.
    pub relogio_velocidade: f64,
    pub relogio_pausado: bool,
    /// Cidade do Marduk: pasta, cidade.obj, cidade-lod1.obj,
    /// cidade.bin ou manifesto.json, `--cidade` e `--marduk`
    /// na CLI, resolvidos em `marduk::resolver_obj_cidade`.
    pub cidade: Option<PathBuf>,
    /// Assentamento inicial da cidade, zero e a capital. O
    /// teleporte para fora da regiao carregada reinicia o
    /// processo centrado nele e passa o indice aqui.
    pub assentamento_inicial: usize,
    /// Amostra do mundo inteiro para o minimapa quando o 3D
    /// roda sobre regiao extraida por streaming.
    pub minimapa_mundo: Option<Arc<World>>,
    /// Amostra do mundo inteiro nos campos do EET, para o fundo
    /// receber a mesma textura de terreno da Ishtar que o
    /// detalhe recebe. Sem ela o fundo usava a cor crua do
    /// Enki, escura, contra o detalhe verde forte da Ishtar:
    /// divisao diagonal escura na borda da regiao, foto de
    /// Mateus em 2026-12-29.
    pub fundo_amostra: Option<Arc<crate::Mundo>>,
    /// Mundo grande aberto por streaming, para a regiao
    /// detalhada acompanhar o jogador no `jogar3d` sem
    /// reiniciar o processo. Sem ele a janela anda so no
    /// mundo carregado, como antes.
    pub streaming: Option<Arc<crate::streaming::MundoStream>>,
    /// Lado da regiao detalhada em celulas no streaming.
    pub regiao_lado: usize,
    /// Tempo simulado acumulado e estado vivo do relogio,
    /// para recentrar a regiao sem resetar ceu, tempo
    /// atmosferico nem astronomia.
    pub tempo_simulado_s: f64,
    /// Preparo rapido de recentragem: ceu, cidade, fundo e
    /// texturas de agua atuais sao reaproveitados pela
    /// janela, entao o trabalhador so refaz o que depende
    /// da regiao nova.
    pub preparo_regiao_rapido: bool,
    pub cidade_pacote: Option<Arc<crate::marduk::PacoteCidade>>,
    pub textura_agua_reuso: Option<ishtar::Textura>,
    pub textura_normal_reuso: Option<ishtar::Textura>,
}

impl Default for Opcoes3d {
    fn default() -> Self {
        Opcoes3d {
            bin: None,
            semente: 7,
            hora: 10.5,
            saida: PathBuf::from("amostras"),
            grade: 384,
            walk: false,
            speed: 8.0,
            mesh: 1024,
            view: 0.0,
            width: 1600,
            height: 900,
            genero_nuvem: ishtar::GeneroNuvem::Cumulus,
            tempo_atm: None,
            astronomia: None,
            animacao: true,
            velocidade_tempo: 1.0,
            goticulas: true,
            vento_dir: 35.0,
            vento_forca: 6.0,
            altura_onda: 0.35,
            tempo_animacao: 3.0,
            sequencia: 0,
            relogio_velocidade: 60.0,
            relogio_pausado: false,
            cidade: None,
            assentamento_inicial: 0,
            minimapa_mundo: None,
            fundo_amostra: None,
            streaming: None,
            regiao_lado: 1536,
            tempo_simulado_s: 0.0,
            preparo_regiao_rapido: false,
            cidade_pacote: None,
            textura_agua_reuso: None,
            textura_normal_reuso: None,
        }
    }
}

/// Mundo pronto para o render dela com a Ishtar dentro.
pub struct Preparado {
    /// Mundo dela com `color` substituido pela textura da Ishtar.
    pub mundo_ishtar: Arc<World>,
    /// Mundo dela como veio, cor original, para o quadro sem Ishtar.
    pub mundo_original: Arc<World>,
    /// Mascara real do mundo, antes de a janela de streaming
    /// preencher fora dela so para o render nao desenhar saia
    /// solta. Agua detalhada e horizonte usam esta mascara:
    /// fora do mundo nao nasce superficie com textura.
    pub mascara_mundo: Arc<Vec<u8>>,
    /// Props do scatter real dela, convertidos para instancia.
    pub props: Vec<PropInst>,
    /// Panorama de ceu da Ishtar gravado, apontado em `ENKI_SKY`.
    pub ceu_png: PathBuf,
    /// Nivel e profundidade da superficie decidida pela Ishtar.
    pub superficie_nivel: Vec<f32>,
    pub superficie_profundidade: Vec<f32>,
    /// Fluxo da agua em m/s e visibilidade combinada por celula.
    pub fluxo_vx: Vec<f32>,
    pub fluxo_vy: Vec<f32>,
    pub sombra_vis: Vec<f32>,
    /// Sois atuais e Vk de cada um por celula, sombra por sol
    /// somando contribuicoes em terreno, agua e feixe.
    pub sois: Vec<SolAtual>,
    pub sombras_sois: Vec<Vec<f32>>,
    /// Panorama de ceu para o passe proprio sem deformacao.
    pub ceu_textura: ishtar::Textura,
    /// Textura de cor e mapa de normais da agua da Ishtar.
    pub textura_agua: ishtar::Textura,
    pub textura_normal: ishtar::Textura,
    /// Elevacao e azimute do sol da hora escolhida.
    pub sol: (f32, f32),
    /// Quedas dagua da Ishtar, maior vazao primeiro.
    pub quedas: Vec<ishtar::Queda>,
    /// Semente do mundo, material das arvores sai dela.
    pub semente: i64,
    /// Cidade do Marduk lida e validada, quando pedida.
    pub cidade: Option<Arc<crate::marduk::PacoteCidade>>,
    /// Deslocamento da cidade: transposicao para o spawn na
    /// generica local, zero na gerada para este mundo, que ja
    /// vem assentada nas coordenadas dele.
    pub cidade_deslocamento: [f32; 3],
    /// Assentamentos da cidade nas coordenadas do mundo,
    /// capital primeiro, para spawn visivel e teleporte.
    /// Vazio sem cidade pedida.
    pub cidade_assentamentos: Vec<crate::marduk::Assentamento>,
    /// Origem da janela carregada no mundo inteiro e lado
    /// total dele. Cena, camera e props vivem em coordenada
    /// local da janela; cidade, minimapa e log em global.
    pub origem_m: [f32; 2],
    pub mundo_total_m: f32,
    pub minimapa_mundo: Arc<World>,
}

/// Assentamento da cidade do Marduk no mundo carregado:
/// deslocamento somado a cada vertice e linhas prontas para o
/// console. Cidade gerada com `--bin` para um mundo especifico
/// declara `coordenadas` igual a `mundo_enki` no manifesto e ja
/// vem nas coordenadas do mundo, x e z em metros de 0 ate o
/// lado dele e y absoluto, assentada no terreno real:
/// deslocamento zero, sem transposicao para o spawn, conferindo
/// centro dentro do mundo carregado e chave, grade, lado e mar
/// contra o mundo atual. Divergencia e aviso forte no log, sem
/// recusar em silencio nem fingir que assentou: a cidade entra
/// nas coordenadas gravadas e pode ficar fora do lugar, e o
/// conserto e gerar de novo com o `--bin` deste mundo. Cidade
/// generica local, sem manifesto ou com `local`, segue como
/// antes: centro no spawn dela, chao dele menos meio metro.
pub fn assentamento_cidade(
    pacote: &crate::marduk::PacoteCidade,
    mundo_chave: u64,
    mundo_grade: usize,
    mundo_m: f32,
    mar_m: f32,
    spawn_xz: [f32; 2],
    chao_spawn: f32,
    origem_m: [f32; 2],
) -> ([f32; 3], Vec<String>) {
    if !pacote.coordenadas_mundo_enki() {
        let mut linhas = Vec::new();
        if let Some(outra) = pacote.coordenadas_declaradas() {
            if outra != "local" {
                linhas.push(format!(
                    "AVISO FORTE: cidade Marduk declara coordenadas desconhecidas {outra:?}, tratada como generica local e transposta para o spawn"
                ));
            }
        }
        let deslocamento = pacote.lod0.transposicao(spawn_xz, chao_spawn);
        linhas.push(format!(
            "cidade Marduk generica em coordenadas locais transposta para o spawn dela ({:.0}, {:.0}), chao {chao_spawn:.1} m, deslocamento {deslocamento:?}, LOD1 alem de {:.0} m",
            spawn_xz[0],
            spawn_xz[1],
            crate::marduk::DISTANCIA_LOD1_M
        ));
        return (deslocamento, linhas);
    }

    let m = pacote.manifesto.as_ref().expect("mundo_enki vem do manifesto");
    let centro = pacote.centro_mundo_xz();
    let cota = pacote.cota_base_m();
    let mut linhas = vec![format!(
        "cidade Marduk em coordenadas do mundo Enki (mundo_enki), gerada para o arquivo {:?}: entra nas coordenadas gravadas convertidas para a janela carregada com origem ({:.0}, {:.0}), deslocamento ({:.0}, 0, {:.0}), centro ({:.0}, {:.0}), cota base {cota:.1} m, LOD1 alem de {:.0} m",
        m.mundo_arquivo.as_deref().unwrap_or("nao declarado"),
        origem_m[0],
        origem_m[1],
        if origem_m[0] == 0.0 { 0.0 } else { -origem_m[0] },
        if origem_m[1] == 0.0 { 0.0 } else { -origem_m[1] },
        centro[0],
        centro[1],
        crate::marduk::DISTANCIA_LOD1_M
    )];

    let mut divergencias: Vec<String> = Vec::new();
    let mut ausentes: Vec<&str> = Vec::new();
    match m.mundo_chave {
        Some(chave) if chave != mundo_chave => divergencias.push(format!(
            "chave do manifesto {chave} contra chave do mundo carregado {mundo_chave}"
        )),
        Some(_) => {}
        None => ausentes.push("mundo_chave"),
    }
    match m.mundo_grade {
        Some(grade) if grade != mundo_grade as i64 => divergencias.push(format!(
            "grade do manifesto {grade} contra grade do mundo carregado {mundo_grade}"
        )),
        Some(_) => {}
        None => ausentes.push("mundo_grade"),
    }
    match m.mundo_m {
        Some(lado) if (lado - mundo_m as f64).abs() > 0.5 => divergencias.push(format!(
            "lado do manifesto {lado:.0} m contra lado do mundo carregado {mundo_m:.0} m"
        )),
        Some(_) => {}
        None => ausentes.push("mundo_m"),
    }
    match m.mar_m {
        Some(mar) if (mar - mar_m as f64).abs() > 0.01 => divergencias.push(format!(
            "mar do manifesto {mar:.1} m contra mar do mundo carregado {mar_m:.1} m"
        )),
        Some(_) => {}
        None => ausentes.push("mar_m"),
    }
    if m.centro_mundo_x.is_none() {
        ausentes.push("centro_mundo_x");
    }
    if m.centro_mundo_z.is_none() {
        ausentes.push("centro_mundo_z");
    }
    if m.cota_base_m.is_none() {
        ausentes.push("cota_base_m");
    }
    let centro_dentro = centro[0] >= 0.0
        && centro[0] <= mundo_m as f64
        && centro[1] >= 0.0
        && centro[1] <= mundo_m as f64;
    if !centro_dentro {
        divergencias.push(format!(
            "centro ({:.0}, {:.0}) fora do mundo carregado de {:.0} m de lado",
            centro[0], centro[1], mundo_m
        ));
    }
    if divergencias.is_empty() && ausentes.is_empty() {
        linhas.push(format!(
            "conferencia da cidade: assentada no terreno real deste mundo, centro dentro do mundo carregado e chave, grade {mundo_grade}, lado {mundo_m:.0} m e mar {mar_m:.1} m compativeis com o mundo atual"
        ));
    }
    if !ausentes.is_empty() {
        linhas.push(format!(
            "AVISO FORTE: manifesto mundo_enki sem campos {ausentes:?}, conferencia incompleta contra o mundo carregado; a cidade entra nas coordenadas gravadas convertidas pela origem da janela"
        ));
    }
    if !divergencias.is_empty() {
        linhas.push(format!(
            "AVISO FORTE: cidade Marduk gerada para outro mundo, {}: ela entra nas coordenadas gravadas, sem transposicao, e pode ficar fora do lugar ou fora do terreno. Gere de novo com o --bin deste mundo para assentar certo",
            divergencias.join("; ")
        ));
    }
    (
        [
            if origem_m[0] == 0.0 { 0.0 } else { -origem_m[0] },
            0.0,
            if origem_m[1] == 0.0 { 0.0 } else { -origem_m[1] },
        ],
        linhas,
    )
}

/// Assentamento global convertido para a janela carregada:
/// camera, culling e terreno trabalham em coordenada local.
pub fn assentamento_local(
    a: &crate::marduk::Assentamento,
    origem_m: [f32; 2],
) -> crate::marduk::Assentamento {
    let mut local = a.clone();
    local.centro_x -= origem_m[0] as f64;
    local.centro_z -= origem_m[1] as f64;
    local
}

/// Grupo de cidade so desenha se o centro dele cai na janela
/// de terreno carregada, com a margem do proprio raio. Fora
/// dela nao ha terreno embaixo e o assentamento virava ilha
/// flutuando no ceu cinza, foto de Mateus em 2026-12-29. O
/// teleporte recarrega a regiao centrada nele.
pub fn grupo_na_janela(centro: [f32; 3], raio_m: f32, lado_m: f32) -> bool {
    centro[0] >= -raio_m
        && centro[0] <= lado_m + raio_m
        && centro[2] >= -raio_m
        && centro[2] <= lado_m + raio_m
}

/// Margem da regiao detalhada que dispara a recentragem,
/// fracao do lado em celulas. Com 1536 celulas e celula de
/// cerca de 1,48 m sao cerca de 650 m de folga: andando a
/// 24 m/s correndo, o trabalhador tem dezenas de segundos
/// para preparar a regiao nova antes da borda.
pub const MARGEM_RECENTRAGEM_FRACAO: f32 = 0.30;
/// Distancia minima da borda detalhada em caminhada. O
/// fundo amostrado e so horizonte longe, nunca chao de
/// caminhada: se a regiao nova ainda nao chegou, o player
/// espera nesta margem em vez de pisar fora do mundo.
pub const MARGEM_CHAO_DETALHADO_M: f32 = 24.0;

/// Centro novo da regiao detalhada em celulas, quando o
/// olho global entra na margem da regiao atual. O centro
/// desejado e o olho previsto, preso para a regiao caber
/// no mundo e quantizado em 64 celulas. Perto da borda do
/// mundo o centro preso pode ser o atual: ai nao ha troca,
/// a regiao ja encosta na borda de verdade.
pub fn centro_regiao_seguinte(
    olho_global_m: [f32; 2],
    origem_m: [f32; 2],
    lado_celulas: usize,
    celula_m: f32,
    grade_total: usize,
) -> Option<(i64, i64)> {
    if lado_celulas == 0 || celula_m <= 0.0 || grade_total <= lado_celulas {
        return None;
    }
    let lado_m = celula_m * (lado_celulas as f32 - 1.0);
    let margem_m = lado_m * MARGEM_RECENTRAGEM_FRACAO;
    let local = [
        olho_global_m[0] - origem_m[0],
        olho_global_m[1] - origem_m[1],
    ];
    let dentro_margem = local[0] >= margem_m
        && local[0] <= lado_m - margem_m
        && local[1] >= margem_m
        && local[1] <= lado_m - margem_m;
    if dentro_margem {
        return None;
    }
    let metade = lado_celulas as i64 / 2;
    let maximo = grade_total as i64 - metade;
    let quantizar = |v: i64| ((v + 32) / 64 * 64).clamp(metade, maximo);
    let desejado = (
        quantizar((olho_global_m[0] / celula_m).round() as i64),
        quantizar((olho_global_m[1] / celula_m).round() as i64),
    );
    let atual = (
        (origem_m[0] / celula_m).round() as i64 + metade,
        (origem_m[1] / celula_m).round() as i64 + metade,
    );
    if desejado == atual {
        return None;
    }
    let deslocamento_minimo = (lado_celulas / 5).max(64) as i64;
    // Perto da borda do mundo o centro desejado encosta no
    // limite e o deslocamento pode ser pequeno, mas e ele
    // que leva a regiao ate a borda verdadeira. Sem esta
    // excecao o player passava da regiao antes da troca.
    let encosta_borda_mundo = desejado.0 == metade
        || desejado.0 == maximo
        || desejado.1 == metade
        || desejado.1 == maximo;
    if !encosta_borda_mundo
        && (desejado.0 - atual.0).abs() < deslocamento_minimo
        && (desejado.1 - atual.1).abs() < deslocamento_minimo
    {
        return None;
    }
    Some(desejado)
}

/// Limites locais da caminhada sobre o terreno detalhado.
/// Na borda verdadeira do mundo vale o limite antigo de
/// 2 m; nas outras bordas vale a margem de seguranca,
/// para o player nao entrar no fundo amostrado enquanto
/// a regiao nova nao troca.
pub fn limites_caminhada(
    origem_m: [f32; 2],
    lado_m: f32,
    mundo_total_m: f32,
) -> ([f32; 2], [f32; 2]) {
    let margem = if mundo_total_m > lado_m + 1.0 {
        MARGEM_CHAO_DETALHADO_M
    } else {
        2.0
    };
    let minimo = [
        if origem_m[0] <= 1.0 { 2.0 } else { margem },
        if origem_m[1] <= 1.0 { 2.0 } else { margem },
    ];
    let maximo = [
        if origem_m[0] + lado_m >= mundo_total_m - 1.0 {
            lado_m - 2.0
        } else {
            lado_m - margem
        },
        if origem_m[1] + lado_m >= mundo_total_m - 1.0 {
            lado_m - 2.0
        } else {
            lado_m - margem
        },
    ];
    (minimo, maximo)
}

/// Carrega o mundo, roda o scatter real dela dentro do `Servidor` e
/// prepara cor, ceu e props. Aponta `ENKI_SKY` para o panorama da
/// Ishtar: tem que ser chamado antes de `Renderer::new`, que e quem
/// le a variavel no pipeline de ceu dela.
pub fn preparar(op: &Opcoes3d) -> Result<(Servidor, Preparado), String> {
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
                "fixture sintetica do EET (nao e saida do Enki, mas o scatter sobre ela e o real dela): grade {}x{}, terra seca pelo gabarito {}, agua pelo gabarito {}",
                mundo.n,
                mundo.n,
                mundo.terra_seca_teste(),
                mundo.agua_teste()
            );
            mundo
        }
    };
    preparar_de_mundo(mundo, op)
}

/// Prepara cor, ceu e props sobre um mundo ja em memoria. No
/// streaming de mundo grande esse mundo e so a regiao extraida por
/// leitura posicionada, nunca a grade inteira.
pub fn preparar_de_mundo(mundo: crate::Mundo, op: &Opcoes3d) -> Result<(Servidor, Preparado), String> {
    let mut servidor = Servidor::novo(mundo, op.semente, op.hora);
    servidor.genero_nuvem = op.genero_nuvem;
    servidor.tempo_atm = op.tempo_atm;
    servidor.astronomia = op.astronomia;
    servidor.relogio_velocidade = op.relogio_velocidade;
    servidor.relogio_pausado = op.relogio_pausado;
    servidor.tempo_simulado_s = op.tempo_simulado_s;
    servidor.hora_slider = op.hora;
    if op.astronomia.is_some() {
        let estado = servidor.estado_astronomia()?.expect("estado").clone();
        for (i, sol) in estado.sois.iter().enumerate() {
            println!(
                "astronomia sol {}: elev {:.1} graus azim {:.1} graus distancia {:.3} UA intensidade {:.3} eclipse {:.3}",
                i + 1,
                sol.elevacao_rad.to_degrees(),
                sol.azimute_rad.to_degrees(),
                sol.distancia_ua,
                sol.intensidade,
                sol.eclipse
            );
        }
        for (i, lua) in estado.luas.iter().enumerate() {
            println!(
                "astronomia lua {}: elev {:.1} graus fase {:.3} sombra do planeta {:.3}",
                i + 1,
                lua.elevacao_rad.to_degrees(),
                lua.fase,
                lua.sombra_planeta
            );
        }
        let (acertos, faltas) = ishtar::cache_panorama_astros();
        println!(
            "astronomia: exposicao do fundo {:.3}, cache panorama astros acertos {} faltas {}",
            estado.exposicao_fundo, acertos, faltas
        );
    }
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

    // cor do terreno: iluminacao da Ishtar misturada com a agua dela
    // onde a superficie dela tem profundidade
    let textura = servidor.textura_terreno_ishtar()?;
    let mascara_mundo = Arc::new(servidor.mundo.mask.clone());
    let mut mundo_ishtar = crate::mundo_enki(&servidor.mundo);
    let lado_tex = textura.pedido.largura as usize;
    let n = servidor.mundo.n;
    if lado_tex == n {
        for (k, cor) in mundo_ishtar.color.iter_mut().enumerate() {
            *cor = [
                textura.rgba[k * 4],
                textura.rgba[k * 4 + 1],
                textura.rgba[k * 4 + 2],
            ];
        }
    } else {
        // textura gerada em resolucao amostrada (mundo grande): reamostra
        // bilinear para a cor por celula do mundo entregue ao render.
        let max = (lado_tex - 1) as f32;
        let escala = max / (n - 1).max(1) as f32;
        for j in 0..n {
            let fy = j as f32 * escala;
            let y0 = (fy.floor() as usize).min(lado_tex - 1);
            let y1 = (y0 + 1).min(lado_tex - 1);
            let vy = fy - y0 as f32;
            for i in 0..n {
                let fx = i as f32 * escala;
                let x0 = (fx.floor() as usize).min(lado_tex - 1);
                let x1 = (x0 + 1).min(lado_tex - 1);
                let vx = fx - x0 as f32;
                let k00 = (y0 * lado_tex + x0) * 4;
                let k10 = (y0 * lado_tex + x1) * 4;
                let k01 = (y1 * lado_tex + x0) * 4;
                let k11 = (y1 * lado_tex + x1) * 4;
                let mut cor = [0u8; 3];
                for c in 0..3 {
                    let a = textura.rgba[k00 + c] as f32 * (1.0 - vx) + textura.rgba[k10 + c] as f32 * vx;
                    let b = textura.rgba[k01 + c] as f32 * (1.0 - vx) + textura.rgba[k11 + c] as f32 * vx;
                    cor[c] = (a * (1.0 - vy) + b * vy).round().clamp(0.0, 255.0) as u8;
                }
                mundo_ishtar.color[j * n + i] = cor;
            }
        }
    }

    // Fora da mascara e vazio: mascara real intacta no mundo
    // entregue ao render, para o Renderer dela nao desenhar
    // quad de terreno fora da forma do mundo. Preencher a
    // mascara criava chao debaixo da agua fora do mundo,
    // foto de Mateus em 2026-12-30. So a altura fora desce,
    // para a saia de chunk da borda ficar abaixo do horizonte
    // em vez de virar parede solta no vazio.
    for k in 0..mundo_ishtar.mask.len() {
        if mundo_ishtar.mask[k] == 0 {
            mundo_ishtar.height[k] = mundo_ishtar.height[k].min(mundo_ishtar.sea - 40.0);
        }
    }

    // a superficie de agua dela nao desenha: profundidade zero no
    // mundo entregue ao render dela, a agua e passe proprio da Ishtar
    mundo_ishtar.water = mundo_ishtar.height.clone();

    // textura e normal da agua da Ishtar para o passe de superficie
    let (elev, azim, _) = servidor.sol_atual()?;
    let mut pedido_agua = ishtar::Pedido::novo(ishtar::Tipo::Agua, op.semente, 512, 512);
    pedido_agua.sol_elev = elev;
    pedido_agua.sol_azim = azim;
    pedido_agua.astronomia = op.astronomia;
    pedido_agua.tempo = op.hora;
    let textura_agua = match &op.textura_agua_reuso {
        Some(textura) => textura.clone(),
        None => ishtar::gerar(pedido_agua)?,
    };
    let textura_normal = match &op.textura_normal_reuso {
        Some(textura) => textura.clone(),
        None => ishtar::mapa_normal_agua(op.semente, 512, 512, op.hora)?,
    };

    // ceu: panorama equiretangular 2:1 da Ishtar em 1024x512, resolucao
    // cheia (sem meia resolucao), PNG temporario reaproveitado por
    // seed/hora/genero/tempo/astronomia. v7 invalida o cache
    // anterior a astronomia da Ishtar 0.10.0; o hash cobre todos
    // os parametros do tempo atmosferico e da astronomia, t e
    // fase incluidos, entao preset ou tempo novo nunca reusa o
    // panorama velho.
    let ceu_png = std::env::temp_dir().join(format!(
        "eet-ceu-ishtar-v8-seed{}-hora{}-{}-{:016x}.png",
        op.semente,
        op.hora.to_bits(),
        op.genero_nuvem.nome(),
        ishtar::fnv1a64(format!("{:?}|{:?}", op.tempo_atm, op.astronomia).as_bytes())
    ));
    // Recentragem mantem o panorama vivo da janela e o
    // trabalhador do relogio gera o proximo: gerar outro
    // 1024x512 aqui so atrasaria a troca de regiao.
    let ceu_textura = if op.preparo_regiao_rapido {
        servidor.textura_ceu(2, 1)?
    } else {
        servidor.textura_ceu(1024, 512)?
    };
    if !op.preparo_regiao_rapido {
        if !ceu_png.is_file() {
            ishtar::escrever_png(&ceu_textura, &ceu_png).map_err(|e| e.to_string())?;
        }
        std::env::set_var("ENKI_SKY", &ceu_png);
    }

    // props: assentados no terreno dela, altura real da especie
    let tamanho = enki::terrain::tuning::tun().scatter_size;
    let w = &servidor.mundo_enki;
    let mut props: Vec<PropInst> = servidor
        .props
        .iter()
        .map(|q| PropInst {
            species: q.species,
            pos: [q.x, w.ground_at(q.x, q.z) - 0.15, q.z],
            height: species_height(q.species) * q.scale * tamanho,
            rot: q.rot,
        })
        .collect();

    // Cidade do Marduk sobre o mundo dela: leitor validado e
    // manifesto conferido. Gerada com --bin para este mundo,
    // entra nas coordenadas globais dele convertidas pela
    // origem da janela carregada, para assentar no terreno
    // local em vez de flutuar fora dele. Generica local
    // transpoe para o spawn dela, chao dele menos meio
    // metro. O Enki nao muda, a cidade e passe proprio do
    // EET depois do render dela.
    let origem_m = [servidor.mundo.origem_x_m, servidor.mundo.origem_z_m];
    let mundo_total_m = servidor.mundo.mundo_total_m;
    let (cidade, cidade_deslocamento, cidade_assentamentos) = match &op.cidade {
        Some(caminho) => {
            let pacote_arc = match &op.cidade_pacote {
                Some(pacote) => Arc::clone(pacote),
                None => Arc::new(crate::marduk::carregar_pacote(caminho)?),
            };
            let pacote = &*pacote_arc;
            if op.cidade_pacote.is_none() {
                println!("{}", pacote.resumo());
                for linha in &pacote.conferencia {
                    println!("cidade Marduk: {linha}");
                }
            }
            // Spawn so para a generica: terra seca perto do
            // centro pelo find_spawn do Enki, porque o centro
            // geometrico pode ser fundo do mar e a cidade
            // nasceria afogada. A do mundo ja tem lugar certo.
            let (spawn_xz, chao) = if pacote.coordenadas_mundo_enki() {
                ([0.0; 2], 0.0)
            } else {
                let (centro_x, centro_z) = enki::terrain::find_spawn(&servidor.mundo_enki);
                let chao = servidor.mundo_enki.ground_at(centro_x, centro_z);
                ([centro_x, centro_z], chao)
            };
            let (deslocamento, linhas) = assentamento_cidade(
                &pacote,
                servidor.mundo.chave,
                servidor.mundo.grade_total,
                mundo_total_m,
                servidor.mundo.mar_m,
                spawn_xz,
                chao,
                origem_m,
            );
            if !op.preparo_regiao_rapido {
                for linha in linhas {
                    println!("{linha}");
                }
            }
            // Lista em coordenada global: minimapa, bussola,
            // titulo e log falam do mundo inteiro. Camera e
            // malha convertem pela origem na hora de usar.
            let assentamentos = if pacote.coordenadas_mundo_enki() {
                pacote.assentamentos_no_mundo([0.0; 3])
            } else {
                pacote.assentamentos_no_mundo(deslocamento)
            };
            // Lista numerada com distancia do spawn dela: a
            // camera inicial nasce na capital, primeiro da
            // lista, e o log diz onde cada assentamento fica
            // e como chegar nele, para a cidade nao sumir de
            // novo num mundo de 12 km.
            let (spawn_local_x, spawn_local_z) =
                enki::terrain::find_spawn(&servidor.mundo_enki);
            let (spawn_ref_x, spawn_ref_z) = if pacote.coordenadas_mundo_enki() {
                (spawn_local_x + origem_m[0], spawn_local_z + origem_m[1])
            } else {
                (spawn_local_x, spawn_local_z)
            };
            if !op.preparo_regiao_rapido {
                println!(
                    "cidade Marduk assentamentos ({}): camera inicial perto do primeiro, tecla T cicla assentamentos, teclas 1..9 vao direto",
                    assentamentos.len()
                );
            }
            for (i, a) in assentamentos.iter().enumerate() {
                if op.preparo_regiao_rapido {
                    break;
                }
                let dx = a.centro_x - spawn_ref_x as f64;
                let dz = a.centro_z - spawn_ref_z as f64;
                println!(
                    "  {}. {} ({}) centro ({:.0}, {:.0}) cota {:.1} m raio {:.0} m, {:.0} m do spawn ({:.0}, {:.0})",
                    i + 1,
                    a.nome,
                    a.tipo,
                    a.centro_x,
                    a.centro_z,
                    a.cota_base_m,
                    a.raio_m,
                    (dx * dx + dz * dz).sqrt(),
                    spawn_ref_x,
                    spawn_ref_z
                );
            }
            (Some(pacote_arc), deslocamento, assentamentos)
        }
        None => (None, [0.0; 3], Vec::new()),
    };

    // Arvore nao fica em rua, estrutura, caminho nem ponte:
    // zonas do Marduk apagam so arvore do scatter dela, com o
    // mesmo deslocamento da malha para o quadro local.
    if let Some(pacote) = &cidade {
        if !pacote.zonas_limpeza.is_empty() {
            let (filtrados, removidas) = crate::marduk::filtrar_arvores_limpeza(
                &props,
                &pacote.zonas_limpeza,
                cidade_deslocamento,
            );
            if !op.preparo_regiao_rapido {
                println!(
                    "limpeza de arvores Marduk: {} zonas, {} arvores removidas de rua, estrutura, caminho e ponte, {} props mantidos",
                    pacote.zonas_limpeza.len(),
                    removidas,
                    filtrados.len()
                );
            }
            props = filtrados;
        }
    }

    // Auditoria de margem: construcao sobre rio ou lago na
    // regiao carregada. So cidade mundo_enki, onde malha e
    // terreno estao alinhados de verdade; generica transposta
    // nao tem rio certo para conferir. Conta e avisa, quem
    // dispoe lote e o Marduk, apagar geometria aqui so
    // esconderia o erro com buraco na cidade.
    if let Some(pacote) = &cidade {
        if pacote.coordenadas_mundo_enki() && !op.preparo_regiao_rapido {
            let n = servidor.mundo.n;
            let lado = servidor.mundo.mundo_m;
            let profundidade = &servidor.superficie.profundidade;
            let nivel = &servidor.superficie.nivel;
            let auditoria = crate::marduk::auditar_construcao_sobre_agua(
                &pacote.lod0,
                cidade_deslocamento,
                &|x, z| {
                    if x < 0.0 || z < 0.0 || x > lado || z > lado || n < 2 {
                        return None;
                    }
                    let celula = lado / (n - 1) as f32;
                    let i = ((x / celula).round() as usize).min(n - 1);
                    let j = ((z / celula).round() as usize).min(n - 1);
                    let k = j * n + i;
                    Some((profundidade[k], nivel[k]))
                },
            );
            if auditoria.triangulos_sobre_agua == 0 {
                println!(
                    "auditoria de margem Marduk: nenhum triangulo de parede, telhado ou tecido sobre agua profunda na regiao carregada, ponte de caminho fora da conta"
                );
            } else {
                println!(
                    "AVISO FORTE: auditoria de margem Marduk: {} triangulos de parede, telhado ou tecido sobre agua profunda na regiao carregada, por grupo {:?}; disposicao do lote e do gerador, geometria nao apagada no EET",
                    auditoria.triangulos_sobre_agua, auditoria.por_grupo
                );
            }
        }
    }

    let mundo_ishtar = Arc::new(mundo_ishtar);
    // Fundo com a mesma cor do detalhe: textura de terreno da
    // Ishtar sobre a amostra do mundo inteiro, mesmo caminho
    // que pinta a regiao detalhada. Cor crua do Enki no fundo
    // contra textura Ishtar no detalhe era a divisao escura
    // diagonal da foto de Mateus em 2026-12-29.
    let minimapa_mundo = match (&op.minimapa_mundo, &op.fundo_amostra) {
        (Some(mapa), Some(amostra))
            if !op.preparo_regiao_rapido
                && fundo_amostra_valida(mundo_total_m, mapa.world, servidor.mundo.mundo_m) =>
        {
            match fundo_cores_ishtar(amostra, op.semente, op.hora) {
                Ok(cores) if cores.len() == mapa.color.len() => {
                    let mut w = crate::mundo_enki(amostra);
                    w.color = cores;
                    Arc::new(w)
                }
                Ok(_) => mapa.clone(),
                Err(e) => {
                    eprintln!("[fundo] textura Ishtar da amostra falhou, cor crua mantida: {e}");
                    mapa.clone()
                }
            }
        }
        _ => op
            .minimapa_mundo
            .clone()
            .unwrap_or_else(|| Arc::clone(&mundo_ishtar)),
    };
    let preparado = Preparado {
        mundo_ishtar,
        mundo_original: Arc::new(crate::mundo_enki(&servidor.mundo)),
        mascara_mundo,
        props,
        ceu_png,
        superficie_nivel: servidor.superficie.nivel.clone(),
        superficie_profundidade: servidor.superficie.profundidade.clone(),
        fluxo_vx: servidor.fluxo.vx.clone(),
        fluxo_vy: servidor.fluxo.vy.clone(),
        sombra_vis: servidor.sombra(n).unwrap_or_else(|_| vec![1.0; n * n]),
        sois: servidor.sois_atuais().unwrap_or_default(),
        sombras_sois: servidor
            .sombras_sois(n)
            .unwrap_or_else(|_| vec![vec![1.0; n * n]]),
        ceu_textura,
        textura_agua,
        textura_normal,
        sol: (elev, azim),
        quedas: servidor.quedas.clone(),
        semente: op.semente,
        cidade,
        cidade_deslocamento,
        cidade_assentamentos,
        origem_m,
        mundo_total_m,
        minimapa_mundo,
    };
    Ok((servidor, preparado))
}

/// Largura minima do panorama do 3D, em qualquer velocidade.
/// Mateus testou a versao adaptativa em 2026-12-29: a agua
/// mexia, o ceu mudava do nada e a qualidade baixa matava.
/// Qualidade nao encolhe mais: panorama sempre 1024x512, HD
/// declarado, pausado ou a 86400. O custo de geracao, medido
/// em 4566 ms nesta VM contra 294 ms do 256x128 antigo, fica
/// no trabalhador em segundo plano e e amortizado pela
/// mistura suave entre panorama velho e novo no shader, com
/// veu de nuvem animado por quadro entre geracoes. Sem salto
/// seco e sem bizarrice de resolucao.
pub const LARGURA_CEU_HD: u32 = 1024;
/// Duracao real da mistura entre panoramas, em segundos.
pub const TRANSICAO_CEU_S: f32 = 2.5;

pub fn largura_ceu_3d(_velocidade: f64, _forcar_cheio: bool) -> u32 {
    LARGURA_CEU_HD
}

/// Mistura suave da transicao de panorama, smoothstep classico:
/// derivada zero nas pontas, sem tranco no comeco nem no fim.
pub fn mistura_suave(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Mistura dois RGBA do mesmo tamanho, para o smoke medir a
/// diferenca por passo da transicao contra a troca seca.
pub fn misturar_rgba(a: &[u8], b: &[u8], t: f32) -> Vec<u8> {
    let t = mistura_suave(t);
    a.iter()
        .zip(b.iter())
        .map(|(&x, &y)| (x as f32 * (1.0 - t) + y as f32 * t).round() as u8)
        .collect()
}

/// Diferenca media absoluta por canal entre dois RGBA.
pub fn diferenca_media_rgba(a: &[u8], b: &[u8]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return f64::INFINITY;
    }
    a.iter()
        .zip(b.iter())
        .map(|(&x, &y)| (x as i32 - y as i32).unsigned_abs() as u64)
        .sum::<u64>() as f64
        / a.len() as f64
}

/// Lado da textura de terreno e sombra que acompanha o relogio
/// no 3D, mesma ideia adaptativa do panorama.
pub fn lado_terreno_3d(velocidade: f64, forcar_cheio: bool) -> usize {
    if forcar_cheio || velocidade <= 600.0 {
        512
    } else if velocidade <= 3600.0 {
        384
    } else {
        256
    }
}

/// Comando da janela para o trabalhador do relogio 3D. O dt ja
/// vem em segundos simulados, calculado na janela com a
/// velocidade e a pausa vigentes no intervalo.
pub enum ComandoRelogio3d {
    Avancar {
        dt_simulado_s: f64,
        velocidade: f64,
        pausado: bool,
        forcar: bool,
    },
    Encerrar,
}

/// Troca atomica do relogio 3D: panorama, sois e, quando vence o
/// balde do terreno, mundo com cor e sombra novas, tudo do mesmo
/// instante simulado. A janela so troca bind e mundo, sem gerar
/// nada no quadro.
pub struct AtualizacaoRelogio3d {
    pub ceu: ishtar::Textura,
    pub sois: Vec<SolAtual>,
    pub sol: (f32, f32),
    pub hora: f32,
    pub tempo_simulado_s: f64,
    pub largura_ceu: u32,
    pub geracao_ms: f64,
    pub terreno: Option<Arc<World>>,
    /// Estado vivo para recentrar a regiao sem resetar o
    /// relogio: tempo atmosferico acumulado e efemeride.
    pub tempo_atm: Option<ishtar::TempoAtmosferico>,
    pub astronomia: Option<ishtar::Astronomia>,
}

/// Mundo dela com a cor da textura de terreno dada, reamostrada
/// bilinear quando a textura e menor que a grade, e `water`
/// igual a `height` para a superficie dela nao desenhar.
fn mundo_com_terreno(servidor: &Servidor, textura: &ishtar::Textura) -> Arc<World> {
    let mut mundo = crate::mundo_enki(&servidor.mundo);
    let n = mundo.n;
    let lado = textura.pedido.largura as usize;
    if lado == n {
        for (k, cor) in mundo.color.iter_mut().enumerate() {
            *cor = [
                textura.rgba[k * 4],
                textura.rgba[k * 4 + 1],
                textura.rgba[k * 4 + 2],
            ];
        }
    } else {
        let max = (lado - 1) as f32;
        let escala = max / (n - 1).max(1) as f32;
        for j in 0..n {
            let fy = j as f32 * escala;
            let y0 = (fy.floor() as usize).min(lado - 1);
            let y1 = (y0 + 1).min(lado - 1);
            let vy = fy - y0 as f32;
            for i in 0..n {
                let fx = i as f32 * escala;
                let x0 = (fx.floor() as usize).min(lado - 1);
                let x1 = (x0 + 1).min(lado - 1);
                let vx = fx - x0 as f32;
                let k00 = (y0 * lado + x0) * 4;
                let k10 = (y0 * lado + x1) * 4;
                let k01 = (y1 * lado + x0) * 4;
                let k11 = (y1 * lado + x1) * 4;
                let mut cor = [0u8; 3];
                for c in 0..3 {
                    let a = textura.rgba[k00 + c] as f32 * (1.0 - vx)
                        + textura.rgba[k10 + c] as f32 * vx;
                    let b = textura.rgba[k01 + c] as f32 * (1.0 - vx)
                        + textura.rgba[k11 + c] as f32 * vx;
                    cor[c] = (a * (1.0 - vy) + b * vy).round().clamp(0.0, 255.0) as u8;
                }
                mundo.color[j * n + i] = cor;
            }
        }
    }
    mundo.water = mundo.height.clone();
    Arc::new(mundo)
}

/// Trabalhador permanente do relogio 3D: o servidor mora nele,
/// o estado atmosferico persiste no processo, e a janela so
/// manda dt simulado em lote e recebe trocas prontas. Geracao
/// nunca roda no quadro e o relogio nao congela esperando o
/// servidor voltar, que era metade do bug.
fn trabalhador_relogio_3d(
    mut servidor: Servidor,
    rx: Receiver<ComandoRelogio3d>,
    tx: Sender<AtualizacaoRelogio3d>,
) {
    let mut velocidade = servidor.relogio_velocidade;
    let mut pausado = servidor.relogio_pausado;
    let mut tempo_ultimo_ceu_s = servidor.tempo_simulado_s;
    let mut tempo_ultimo_terreno_s = servidor.tempo_simulado_s;
    // Geracao HD amortizada: no maximo uma comecando a cada
    // transicao, para o trabalhador nao comer a maquina gerando
    // panorama atras de panorama no acelerado. O quadro mostra
    // a mistura suave e o veu animado nesse intervalo.
    let mut proxima_geracao = Instant::now();
    loop {
        let mut dt_lote = 0.0;
        let mut forcar = false;
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(ComandoRelogio3d::Encerrar) => break,
            Ok(ComandoRelogio3d::Avancar {
                dt_simulado_s,
                velocidade: v,
                pausado: p,
                forcar: f,
            }) => {
                dt_lote += dt_simulado_s;
                velocidade = v;
                pausado = p;
                forcar |= f;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Drena o lote inteiro: quadro a quadro viraria fila
        // crescendo atras da geracao.
        loop {
            match rx.try_recv() {
                Ok(ComandoRelogio3d::Encerrar) => return,
                Ok(ComandoRelogio3d::Avancar {
                    dt_simulado_s,
                    velocidade: v,
                    pausado: p,
                    forcar: f,
                }) => {
                    dt_lote += dt_simulado_s;
                    velocidade = v;
                    pausado = p;
                    forcar |= f;
                }
                Err(_) => break,
            }
        }
        if dt_lote > 0.0 {
            servidor.passo_relogio(dt_lote);
        }
        let balde_ceu = 600.0f64.max(velocidade * 0.2);
        let vence_ceu = forcar
            || (!pausado
                && servidor.tempo_simulado_s - tempo_ultimo_ceu_s >= balde_ceu
                && Instant::now() >= proxima_geracao);
        if !vence_ceu {
            continue;
        }
        let tempo_snapshot = servidor.tempo_simulado_s;
        let hora_snapshot = servidor.hora;
        let largura = largura_ceu_3d(velocidade, forcar);
        let balde_terreno = 3600.0f64.max(velocidade);
        let vence_terreno = forcar
            || tempo_snapshot - tempo_ultimo_terreno_s >= balde_terreno;
        let inicio = Instant::now();
        let gerado = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let ceu = servidor.textura_ceu(largura, largura / 2)?;
            let sois = servidor.sois_atuais()?;
            let (elev, azim, _) = servidor.sol_atual()?;
            let terreno = if vence_terreno {
                let textura =
                    servidor.textura_terreno_ishtar_lado(lado_terreno_3d(velocidade, forcar))?;
                Some(mundo_com_terreno(&servidor, &textura))
            } else {
                None
            };
            Ok::<_, String>((ceu, sois, (elev, azim), terreno))
        }));
        // Mesmo com erro, o balde anda: sem isso o trabalhador
        // tentaria gerar em laco apertado comendo CPU.
        tempo_ultimo_ceu_s = tempo_snapshot;
        proxima_geracao =
            Instant::now() + Duration::from_secs_f32(TRANSICAO_CEU_S * 0.8);
        if vence_terreno {
            tempo_ultimo_terreno_s = tempo_snapshot;
        }
        match gerado {
            Ok(Ok((ceu, sois, sol, terreno))) => {
                let atualizacao = AtualizacaoRelogio3d {
                    ceu,
                    sois,
                    sol,
                    hora: hora_snapshot,
                    tempo_simulado_s: tempo_snapshot,
                    largura_ceu: largura,
                    geracao_ms: inicio.elapsed().as_secs_f64() * 1000.0,
                    terreno,
                    tempo_atm: servidor.tempo_atm,
                    astronomia: servidor.astronomia,
                };
                if tx.send(atualizacao).is_err() {
                    break;
                }
            }
            Ok(Err(erro)) => {
                eprintln!("[simulador] ceu do relogio falhou: {erro}");
            }
            Err(_) => {
                eprintln!("[simulador] ceu do relogio panico contido, seguindo");
            }
        }
    }
}

/// Sobe o trabalhador do relogio 3D com o servidor vivo.
pub fn iniciar_relogio_3d(
    servidor: Servidor,
) -> (Sender<ComandoRelogio3d>, Receiver<AtualizacaoRelogio3d>) {
    let (tx_cmd, rx_cmd) = std::sync::mpsc::channel();
    let (tx_atual, rx_atual) = std::sync::mpsc::channel();
    std::thread::spawn(move || trabalhador_relogio_3d(servidor, rx_cmd, tx_atual));
    (tx_cmd, rx_atual)
}

/// Simulacao headless do caminho do `jogar3d`: quadros de 20 ms
/// reais mandando dt simulado ao trabalhador, coletando as
/// trocas pelo tempo real dado. E a reproducao do bug das
/// nuvens paradas no 3D sem precisar de GPU.
pub fn simular_relogio_3d(
    servidor: Servidor,
    velocidade: f64,
    segundos_reais: f64,
) -> Vec<AtualizacaoRelogio3d> {
    let (tx, rx) = iniciar_relogio_3d(servidor);
    let inicio = Instant::now();
    let mut atualizacoes = Vec::new();
    while inicio.elapsed().as_secs_f64() < segundos_reais {
        let _ = tx.send(ComandoRelogio3d::Avancar {
            dt_simulado_s: 0.02 * velocidade,
            velocidade,
            pausado: false,
            forcar: false,
        });
        while let Ok(atualizacao) = rx.try_recv() {
            atualizacoes.push(atualizacao);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // Colhe a geracao que estava em andamento no fim da janela.
    let fim = Instant::now() + Duration::from_millis(600);
    while Instant::now() < fim {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(atualizacao) => atualizacoes.push(atualizacao),
            Err(_) => break,
        }
    }
    let _ = tx.send(ComandoRelogio3d::Encerrar);
    atualizacoes
}

fn init_gpu(
    format: wgpu::TextureFormat,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<Renderer, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: surface,
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .map_err(|e| format!("sem adapter de GPU: {e}"))?;
    println!("[gpu] {}", adapter.get_info().name);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("dev"),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|e| format!("sem device de GPU: {e}"))?;
    Ok(Renderer::new(device, queue, format))
}

fn altura_maxima(w: &World) -> f32 {
    w.height.iter().fold(0.0f32, |a, &b| a.max(b))
}

fn camera_para(eye: [f32; 3], alvo: [f32; 3]) -> Camera {
    let d = [alvo[0] - eye[0], alvo[1] - eye[1], alvo[2] - eye[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-3);
    Camera {
        eye,
        yaw: d[0].atan2(-d[2]),
        pitch: (d[1] / len).asin(),
        fov: 62f32.to_radians(),
    }
}

/// Visao geral igual a dela: tres quartos a partir do sul, centro do disco.
fn camera_visao_geral(w: &World) -> Camera {
    let tamanho = w.world;
    let hmax = altura_maxima(w);
    camera_para(
        [tamanho * 0.50, hmax * 1.1 + tamanho * 0.03, -tamanho * 0.06],
        [tamanho * 0.50, hmax * 0.30, tamanho * 0.52],
    )
}

/// Andando no spawn dela, olhando para o centro, igual ao `run --walk`.
fn camera_andando(w: &World) -> Camera {
    let (x, z) = enki::terrain::find_spawn(w);
    let c = w.world * 0.5;
    Camera {
        eye: [x, w.ground_at(x, z) + EYE_H, z],
        yaw: (c - x).atan2(-(c - z)),
        pitch: -0.05,
        fov: 62f32.to_radians(),
    }
}

/// Distancia horizontal da camera de teleporte ao centro do
/// assentamento, pelo raio dele: perto o bastante para a
/// cidade encher a vista, longe o bastante para caber.
pub fn distancia_teleporte_m(a: &crate::marduk::Assentamento) -> f32 {
    (a.raio_m as f32 * 2.2).clamp(180.0, 900.0)
}

/// Alvo puro do teleporte e do spawn na cidade: olho a
/// sudoeste do centro, altura segura acima da cota, do chao
/// do olho e do chao do centro, olhando para o centro um
/// pouco acima da cota. Sem GPU nem janela, o smoke confere
/// a conta e a janela so aplica.
pub fn alvo_teleporte_assentamento(
    a: &crate::marduk::Assentamento,
    chao_olho: f32,
    chao_centro: f32,
) -> ([f32; 3], [f32; 3]) {
    let distancia = distancia_teleporte_m(a);
    let passo = distancia * std::f32::consts::FRAC_1_SQRT_2;
    let cota = a.cota_base_m as f32;
    let olho_y = (cota + (a.raio_m as f32 * 0.9 + 60.0).min(700.0))
        .max(chao_olho + 60.0)
        .max(chao_centro + 80.0);
    (
        [
            a.centro_x as f32 - passo,
            olho_y,
            a.centro_z as f32 - passo,
        ],
        [
            a.centro_x as f32,
            cota.max(chao_centro) + 12.0,
            a.centro_z as f32,
        ],
    )
}

/// Camera perto do assentamento olhando para o centro dele,
/// altura segura sobre o terreno real do mundo carregado.
/// E a camera inicial com cidade `mundo_enki`, na capital,
/// e o destino do teleporte pelas teclas T e 1..9.
fn camera_assentamento(a: &crate::marduk::Assentamento, w: &World) -> Camera {
    let distancia = distancia_teleporte_m(a);
    let passo = distancia * std::f32::consts::FRAC_1_SQRT_2;
    let olho_x = a.centro_x as f32 - passo;
    let olho_z = a.centro_z as f32 - passo;
    let (olho, alvo) = alvo_teleporte_assentamento(
        a,
        w.ground_at(olho_x, olho_z),
        w.ground_at(a.centro_x as f32, a.centro_z as f32),
    );
    camera_para(olho, alvo)
}

/// Perto de uma moita de verdade: a celula de 250 m com mais arvores do
/// scatter dela, camera a cerca de 100 m mirando o aglomerado.
fn camera_arvores(servidor: &Servidor) -> (Camera, usize, [f32; 3]) {
    let w = &servidor.mundo_enki;
    let mut baldes: HashMap<(i64, i64), (usize, f32, f32)> = HashMap::new();
    for q in servidor.arvores() {
        let chave = ((q.x / 250.0) as i64, (q.z / 250.0) as i64);
        let e = baldes.entry(chave).or_default();
        e.0 += 1;
        e.1 += q.x;
        e.2 += q.z;
    }
    let (contagem, sx, sz) = baldes
        .values()
        .copied()
        .max_by_key(|v| v.0)
        .unwrap_or((0, w.world * 0.5, w.world * 0.5));
    let (cx, cz) = if contagem > 0 {
        (sx / contagem as f32, sz / contagem as f32)
    } else {
        (sx, sz)
    };
    let chao = w.ground_at(cx, cz);
    let olho = [cx - 72.0, 0.0, cz - 72.0];
    let olho_y = w.ground_at(olho[0], olho[2]).max(chao) + 34.0;
    let cam = camera_para([olho[0], olho_y, olho[2]], [cx, chao + 9.0, cz]);
    (cam, contagem, [cx, chao, cz])
}

/// Tinta forte por especie do catalogo dela: copa e tronco.
/// Cor forte e clara declarada para a Haruna, luz fisica por
/// baixo. So tinta: geometria nenhuma sai daqui.
pub fn parametros_especie(nome: &str) -> ([f32; 3], [f32; 3]) {
    match nome {
        "PineTree" => ([0.05, 0.42, 0.16], [0.32, 0.18, 0.10]),
        "BirchTree" => ([0.35, 0.78, 0.22], [0.92, 0.90, 0.84]),
        "BirchTree_Autumn" => ([0.98, 0.45, 0.06], [0.88, 0.84, 0.78]),
        "PalmTree" => ([0.10, 0.72, 0.28], [0.55, 0.48, 0.40]),
        "Willow" => ([0.45, 0.85, 0.30], [0.38, 0.26, 0.16]),
        _ => ([0.12, 0.62, 0.18], [0.42, 0.26, 0.15]),
    }
}

fn semente_instancia(q: &PropInst) -> f32 {
    let x = (q.pos[0] * 8.0) as i64 as u64;
    let z = (q.pos[2] * 8.0) as i64 as u64;
    hash01(x.wrapping_mul(0x9e3779b97f4a7c15) ^ z.wrapping_mul(0xc2b2ae3d27d4eb4f)
        ^ (q.species as u64).wrapping_mul(0x165667b19e3779f9))
}

/// Chave do modelo da arvore igual a do `set_props` dela:
/// especie mais variante tirada da rotacao, quatro variantes.
pub fn chave_modelo_arvore(q: &PropInst) -> u32 {
    let variante = ((q.rot * 7919.0) as u32) & 3;
    q.species as u32 | (variante << 16)
}

/// Modelo de arvore da Haruna, sem tocar uma virgula: mesma
/// chamada que o `set_props` dela faz, arquétipo, clima medio da
/// especie, estagio, idade pela variante e semente pela chave.
/// Devolve a arvore crescida, madeira e folhinha assada na malha
/// separadas pelo marcador `wood`, os tufos de folha fora da
/// malha e a malha canonica de tufo dela.
pub fn modelo_arvore_enki(
    especie: u16,
    variante: u32,
) -> (enki::tree::Grown, enki::obj::Mesh) {
    let nome = enki::terrain::scatter::species_name(especie);
    let chave = especie as u32 | (variante << 16);
    let a = enki::tree::archetype_for(nome);
    let sp = &enki::terrain::scatter::SPECIES[especie as usize];
    let temp01 = (sp.t.0 + sp.t.1) * 0.5;
    let humid = (sp.h.0 + sp.h.1) * 0.5;
    let stage = enki::tree::mu(a.level);
    let idade = 25.0 + variante as f32 * 30.0;
    let crescida = enki::tree::grow(
        a, nome, temp01, humid, stage, 0.8, idade, chave ^ 0x51ed_270b,
    );
    let tufo = enki::tree::tuft_mesh(chave ^ 0x2545_f491);
    (crescida, tufo)
}

/// Matriz local de tufo igual a do render dela: base do eixo
/// vezes tamanho mais translacao, coluna maior.
fn matriz_tufo(t: &enki::tree::Tuft) -> [f32; 16] {
    let w = enki::render::norm(t.axis);
    let ajuda = if w[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let cruz = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let u = enki::render::norm(cruz(ajuda, w));
    let v = cruz(w, u);
    let s = t.size;
    [
        u[0] * s, u[1] * s, u[2] * s, 0.0,
        v[0] * s, v[1] * s, v[2] * s, 0.0,
        w[0] * s, w[1] * s, w[2] * s, 0.0,
        t.at[0], t.at[1], t.at[2], 1.0,
    ]
}

/// Instancias de arvore agrupadas por modelo dela, sem teto e
/// sem recorte novo: a janela que chega e a mesma que iria para
/// o `set_props` dela. Layout de 16 floats, o do shader:
/// posicao e rotacao, escala, semente, variacao e altura do
/// modelo, tinta da copa e tinta do tronco.
pub fn agrupar_arvores_enki(
    props: &[PropInst],
    alturas_modelo: &HashMap<u32, f32>,
) -> std::collections::BTreeMap<u32, Vec<[f32; 16]>> {
    let mut grupos: std::collections::BTreeMap<u32, Vec<[f32; 16]>> =
        std::collections::BTreeMap::new();
    for q in props {
        if enki::terrain::scatter::species_kind(q.species)
            != enki::terrain::scatter::Kind::Tree
        {
            continue;
        }
        let chave = chave_modelo_arvore(q);
        let Some(&altura_modelo) = alturas_modelo.get(&chave) else {
            continue;
        };
        let nome = enki::terrain::scatter::species_name(q.species);
        let (tinta_copa, tinta_tronco) = parametros_especie(nome);
        let semente = semente_instancia(q);
        let variacao = hash01((semente * 1_000_000.0) as u64 ^ 0x9e3779b9);
        grupos.entry(chave).or_default().push([
            q.pos[0], q.pos[1], q.pos[2], q.rot,
            q.height / altura_modelo.max(1e-4), semente, variacao, altura_modelo,
            tinta_copa[0], tinta_copa[1], tinta_copa[2], 1.0,
            tinta_tronco[0], tinta_tronco[1], tinta_tronco[2], 1.0,
        ]);
    }
    grupos
}

/// Props que seguem para o render dela: tudo menos arvore. A
/// arvore volta no passe de textura do EET com o modelo dela,
/// porque o render dela nao expoe textura externa de prop.
pub fn props_sem_arvores(props: &[PropInst]) -> Vec<PropInst> {
    props
        .iter()
        .copied()
        .filter(|q| {
            enki::terrain::scatter::species_kind(q.species)
                != enki::terrain::scatter::Kind::Tree
        })
        .collect()
}

/// LOD de arvore por distancia ao olho, medido em 2026-12-29:
/// modelo comum dela tem 6942 triangulos de malha e 108 tufos
/// de 86, total 16230 por arvore. Janela sem teto submetia
/// dezenas de milhoes de triangulos com descarte por alfa.
/// Perto modelo inteiro com tufo, meio so malha dela com
/// folhinha assada, longe amostra deterministica da malha e
/// alem da nevoa saturada nada, salvo vista alta amostrada.
pub const ARVORE_TUFO_ATE_M: f32 = 260.0;
pub const ARVORE_MALHA_ATE_M: f32 = 800.0;
pub const ARVORE_LONGE_ATE_M: f32 = 1800.0;

pub fn nivel_arvore(dist_m: f32, semente: f32, altura_olho_m: f32) -> u8 {
    if dist_m <= ARVORE_TUFO_ATE_M {
        0
    } else if dist_m <= ARVORE_MALHA_ATE_M {
        1
    } else if dist_m <= ARVORE_LONGE_ATE_M {
        if semente < 0.34 { 1 } else { 2 }
    } else if altura_olho_m > 500.0 && semente < 0.125 {
        1
    } else {
        2
    }
}

/// Contadores antes e depois do LOD para uma janela: arvores e
/// triangulos submetidos sem LOD contra com LOD, tufos depois.
/// Estatistica por modelo: triangulos de malha e de todos os
/// tufos de uma arvore.
pub fn custo_janela_arvores(
    props: &[PropInst],
    centro: [f32; 3],
    estatisticas: &HashMap<u32, (u64, u64)>,
) -> (usize, u64, usize, u64, u64) {
    let (mut antes_n, mut antes_tri, mut depois_n, mut depois_tri, mut tufos) =
        (0usize, 0u64, 0usize, 0u64, 0u64);
    for q in props {
        if enki::terrain::scatter::species_kind(q.species)
            != enki::terrain::scatter::Kind::Tree
        {
            continue;
        }
        let Some(&(malha, tufo)) = estatisticas.get(&chave_modelo_arvore(q)) else {
            continue;
        };
        antes_n += 1;
        antes_tri += malha + tufo;
        let dx = q.pos[0] - centro[0];
        let dy = q.pos[1] - centro[1];
        let dz = q.pos[2] - centro[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        match nivel_arvore(dist, semente_instancia(q), centro[1] - q.pos[1]) {
            0 => {
                depois_n += 1;
                depois_tri += malha + tufo;
                tufos += tufo;
            }
            1 => {
                depois_n += 1;
                depois_tri += malha;
            }
            _ => {}
        }
    }
    (antes_n, antes_tri, depois_n, depois_tri, tufos)
}

/// Lado do tile espacial das arvores do passe proprio, o
/// mesmo tamanho que o render da Haruna usa nos props dela.
/// Antes o passe desenhava a janela inteira a cada quadro,
/// inclusive arvore atras da camera: o LOD cortava por
/// distancia, mas nada cortava por direcao.
pub const TILE_ARVORE_M: f32 = 512.0;

/// Instancias de um modelo de arvore dentro de um tile, com
/// caixa conservadora para o frustum decidir o desenho
/// inteiro do tile de uma vez. Dentro do tile a ordem e por
/// distancia ao centro da janela, entao as instancias com
/// tufo continuam sendo um prefixo, igual ao desenho unico
/// de antes.
pub struct TileArvores {
    pub instancias: Vec<[f32; 16]>,
    pub instancias_tufo: usize,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// Particiona as instancias de um modelo em tiles de
/// TILE_ARVORE_M no plano XZ. A caixa de cada tile usa o
/// raio local exato do modelo dela, maior distancia XZ de
/// vertice da malha e de tufo ao eixo, vezes a escala da
/// instancia, mais meio metro de folga: rotacao em torno de
/// Y nao muda esse raio, entao a caixa nunca fica menor que
/// a arvore desenhada. Funcao pura para o smoke.
pub fn particionar_arvores_tiles(
    instancias: Vec<[f32; 16]>,
    centro: [f32; 3],
    raio_local_m: f32,
    min_y_local_m: f32,
    max_y_local_m: f32,
) -> Vec<TileArvores> {
    let mut por_tile: std::collections::BTreeMap<(i32, i32), Vec<[f32; 16]>> =
        std::collections::BTreeMap::new();
    for i in instancias {
        let chave = (
            (i[0] / TILE_ARVORE_M).floor() as i32,
            (i[2] / TILE_ARVORE_M).floor() as i32,
        );
        por_tile.entry(chave).or_default().push(i);
    }
    let dist2 = |i: &[f32; 16]| {
        (i[0] - centro[0]).powi(2) + (i[1] - centro[1]).powi(2) + (i[2] - centro[2]).powi(2)
    };
    por_tile
        .into_values()
        .map(|mut lista| {
            lista.sort_by(|a, b| dist2(a).total_cmp(&dist2(b)));
            let instancias_tufo = lista
                .iter()
                .filter(|i| dist2(i).sqrt() <= ARVORE_TUFO_ATE_M)
                .count();
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            for i in &lista {
                let escala = i[4].abs();
                let raio = raio_local_m.abs() * escala + 0.5;
                let y0 = i[1] + min_y_local_m.min(max_y_local_m) * escala - 0.5;
                let y1 = i[1] + min_y_local_m.max(max_y_local_m) * escala + 0.5;
                min[0] = min[0].min(i[0] - raio);
                min[1] = min[1].min(y0);
                min[2] = min[2].min(i[2] - raio);
                max[0] = max[0].max(i[0] + raio);
                max[1] = max[1].max(y1);
                max[2] = max[2].max(i[2] + raio);
            }
            TileArvores {
                instancias: lista,
                instancias_tufo,
                min,
                max,
            }
        })
        .collect()
}

/// Instancias por passo de alinhamento de offset de storage
/// buffer: o bind group de cada tile aponta para uma fatia
/// do buffer unico do modelo, e o offset da fatia precisa
/// respeitar o limite do device. Instancia tem 64 bytes.
pub fn instancias_por_alinhamento(alinhamento_bytes: u32) -> usize {
    let passo = (alinhamento_bytes as usize).max(64);
    passo.div_ceil(64)
}

struct ModeloArvoreGpu {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    icount: u32,
    altura: f32,
    vb_tufo: wgpu::Buffer,
    ib_tufo: wgpu::Buffer,
    icount_tufo: u32,
    mats_tufo: wgpu::Buffer,
    tufos: u32,
    triangulos_malha: u64,
    triangulos_tufos: u64,
    /// Extensao local do modelo dela para a caixa do tile:
    /// maior raio XZ de vertice e de tufo, e faixa de Y.
    raio_local_m: f32,
    min_y_local_m: f32,
    max_y_local_m: f32,
}

/// Fatia de tile no buffer do modelo: comeco, quantidade,
/// quantidade com tufo e caixa do tile.
type FatiaTileArvore = (usize, usize, usize, [f32; 3], [f32; 3]);

/// Um desenho de arvore por tile e modelo: fatia do buffer
/// de instancias do modelo, com caixa para o frustum.
struct DesenhoArvore {
    chave: u32,
    bind: wgpu::BindGroup,
    instancias: u32,
    instancias_tufo: u32,
    min: [f32; 3],
    max: [f32; 3],
}

/// Textura da Ishtar no modelo de arvore da Haruna. Escopo
/// estrito, pedido de Mateus em 2026-12-29: so textura. A
/// geometria e a dela inteira, tronco, galho, folhinha assada e
/// tufo de folha do gerador modular dela, mesma variante, idade,
/// semente e escala do `set_props` dela. Nada de bola,
/// aglomerado ou geometria nova. Madeira recebe casca da
/// Ishtar, folhinha e tufo recebem folha com alfa e copa, tinta
/// forte por especie e variacao por instancia.
pub struct ArvoresIshtar {
    pipe: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    bgl_instancias: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    modelos: HashMap<u32, ModeloArvoreGpu>,
    desenhos: Vec<DesenhoArvore>,
    pub arvores_janela: usize,
    pub troncos: u32,
    pub copas: u32,
    pub triangulos_quadro: u64,
    pub triangulos_sem_lod: u64,
    sol: (f32, f32),
    sois: Vec<SolAtual>,
    mundo_lado: f32,
}

impl ArvoresIshtar {
    pub fn novo(r: &Renderer, format: wgpu::TextureFormat, prep: &Preparado) -> ArvoresIshtar {
        let material = |m: ishtar::Material, escala: f32| {
            ishtar::gerar_material(m, prep.semente, 256, 256, escala)
                .expect("material de arvore da Ishtar")
        };
        let copa = material(ishtar::Material::Copa, 6.0);
        let folha = material(ishtar::Material::Folha, 2.0);
        let tronco = material(ishtar::Material::Tronco, 3.0);
        let lado_sombra = (prep.sombra_vis.len() as f64).sqrt() as u32;
        let sombra_rgba: Vec<u8> = prep
            .sombra_vis
            .iter()
            .flat_map(|&v| {
                let b = (v.clamp(0.0, 1.0) * 255.0) as u8;
                [b, b, b, 255]
            })
            .collect();
        let sombra = ishtar::Textura {
            pedido: ishtar::Pedido::novo(ishtar::Tipo::Classificacao, 0, lado_sombra, lado_sombra),
            rgba: sombra_rgba,
            tempo_geracao: std::time::Duration::ZERO,
        };
        let amost = r.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("arvore-ishtar-amost"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 2,
            ..Default::default()
        });
        let uniform = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("arvore-ishtar-uniform"),
            size: UNIFORM_ARVORE_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let entrada_textura = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let bgl = r.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("arvore-ishtar-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(UNIFORM_ARVORE_BYTES),
                    },
                    count: None,
                },
                entrada_textura(1),
                entrada_textura(2),
                entrada_textura(3),
                entrada_textura(4),
                entrada_textura(5),
                entrada_textura(6),
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let vistas = [
            subir_textura_mips(r, &copa.cor, "arvore-copa", true),
            subir_textura_mips(r, &copa.normal, "arvore-copa-normal", true),
            subir_textura_mips(r, &folha.cor, "arvore-folha", true),
            subir_textura_mips(r, &tronco.cor, "arvore-tronco", true),
            subir_textura_mips(r, &tronco.normal, "arvore-tronco-normal", true),
            subir_textura(r, &sombra, "arvore-sombra"),
        ];
        let mut entradas = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        }];
        for (k, vista) in vistas.iter().enumerate() {
            entradas.push(wgpu::BindGroupEntry {
                binding: k as u32 + 1,
                resource: wgpu::BindingResource::TextureView(vista),
            });
        }
        entradas.push(wgpu::BindGroupEntry {
            binding: 7,
            resource: wgpu::BindingResource::Sampler(&amost),
        });
        let bind = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("arvore-ishtar-bind"),
            layout: &bgl,
            entries: &entradas,
        });
        let entrada_storage = |binding: u32, minimo: u64| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: std::num::NonZeroU64::new(minimo),
            },
            count: None,
        };
        let bgl_instancias = r.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("arvore-ishtar-inst-bgl"),
            entries: &[
                entrada_storage(0, INSTANCIA_ARVORE_BYTES),
                entrada_storage(1, MATRIZ_TUFO_BYTES),
            ],
        });
        let layout = r.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("arvore-ishtar-layout"),
            bind_group_layouts: &[Some(&bgl), Some(&bgl_instancias)],
            immediate_size: 0,
        });
        let sh = r.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("arvore-ishtar"),
            source: wgpu::ShaderSource::Wgsl(include_str!("arvore_ishtar.wgsl").into()),
        });
        let pipe = r.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("arvore-ishtar-pipe"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &sh,
                entry_point: Some("vs"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 28,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3, 1 => Float32x3, 2 => Float32
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sh,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: enki::render::DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        ArvoresIshtar {
            pipe,
            bind,
            bgl_instancias,
            uniform,
            modelos: HashMap::new(),
            desenhos: Vec::new(),
            arvores_janela: 0,
            troncos: 0,
            copas: 0,
            triangulos_quadro: 0,
            triangulos_sem_lod: 0,
            sol: prep.sol,
            sois: prep.sois.clone(),
            mundo_lado: prep.mundo_ishtar.world,
        }
    }

    fn garantir_modelo(&mut self, r: &Renderer, chave: u32) {
        if self.modelos.contains_key(&chave) {
            return;
        }
        let especie = (chave & 0xffff) as u16;
        let variante = chave >> 16;
        let (crescida, tufo) = modelo_arvore_enki(especie, variante);
        let altura = crescida.mesh.height();
        let buffer = |rotulo: &str, bytes: &[u8], uso: wgpu::BufferUsages, minimo: u64| {
            let b = r.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(rotulo),
                size: tamanho_buffer(bytes.len(), minimo),
                usage: uso | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            if !bytes.is_empty() {
                r.queue.write_buffer(&b, 0, bytes);
            }
            b
        };
        // Vertice dela, posicao e normal, mais a parte que o
        // marcador `wood` dela ja separa: 0 madeira, 1 folhinha
        // assada. Anotacao de material, geometria intacta.
        let mut parte_vertice = vec![1.0f32; crescida.mesh.pos.len()];
        for &i in &crescida.mesh.idx[..crescida.wood.min(crescida.mesh.idx.len())] {
            parte_vertice[i as usize] = 0.0;
        }
        let mut dados: Vec<f32> = Vec::with_capacity(crescida.mesh.pos.len() * 7);
        for (k, (p, n)) in crescida.mesh.pos.iter().zip(crescida.mesh.nrm.iter()).enumerate() {
            dados.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2], parte_vertice[k]]);
        }
        let bytes: Vec<u8> = dados.iter().flat_map(|f| f.to_le_bytes()).collect();
        let vb = buffer("arvore-enki-vb", &bytes, wgpu::BufferUsages::VERTEX, 28);
        let bytes: Vec<u8> = crescida.mesh.idx.iter().flat_map(|i| i.to_le_bytes()).collect();
        let ib = buffer("arvore-enki-ib", &bytes, wgpu::BufferUsages::INDEX, 4);
        let mut dados_tufo: Vec<f32> = Vec::with_capacity(tufo.pos.len() * 7);
        for (p, n) in tufo.pos.iter().zip(tufo.nrm.iter()) {
            dados_tufo.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2], 2.0]);
        }
        let bytes: Vec<u8> = dados_tufo.iter().flat_map(|f| f.to_le_bytes()).collect();
        let vb_tufo = buffer("arvore-enki-tufo-vb", &bytes, wgpu::BufferUsages::VERTEX, 28);
        let bytes: Vec<u8> = tufo.idx.iter().flat_map(|i| i.to_le_bytes()).collect();
        let ib_tufo = buffer("arvore-enki-tufo-ib", &bytes, wgpu::BufferUsages::INDEX, 4);
        let mut mats: Vec<[f32; 16]> = crescida.tufts.iter().map(matriz_tufo).collect();
        if mats.is_empty() {
            // Especie sem tufo: o shader declara array de mat4x4
            // e a validacao exige um elemento mesmo sem desenhar
            // tufo. Identidade de reserva, nunca lida no modo
            // malha e o modo tufo e pulado com zero tufos.
            mats.push([
                1.0, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                0.0, 0.0, 0.0, 1.0,
            ]);
        }
        let bytes: Vec<u8> = mats
            .iter()
            .flat_map(|m| m.iter().flat_map(|f| f.to_le_bytes()))
            .collect();
        let mats_tufo = buffer(
            "arvore-enki-tufo-mats",
            &bytes,
            wgpu::BufferUsages::STORAGE,
            MATRIZ_TUFO_BYTES,
        );
        // Extensao local para a caixa conservadora do tile:
        // malha dela e tufos dela, sem tocar a geometria.
        let (mut raio_local_m, mut min_y_local_m, mut max_y_local_m) =
            (0.0f32, f32::INFINITY, f32::NEG_INFINITY);
        for p in &crescida.mesh.pos {
            raio_local_m = raio_local_m.max(p[0].hypot(p[2]));
            min_y_local_m = min_y_local_m.min(p[1]);
            max_y_local_m = max_y_local_m.max(p[1]);
        }
        let norma_tufo = tufo
            .pos
            .iter()
            .map(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt())
            .fold(0.0f32, f32::max);
        for t in &crescida.tufts {
            raio_local_m =
                raio_local_m.max(t.at[0].hypot(t.at[2]) + norma_tufo * t.size.abs());
            min_y_local_m = min_y_local_m.min(t.at[1] - norma_tufo * t.size.abs());
            max_y_local_m = max_y_local_m.max(t.at[1] + norma_tufo * t.size.abs());
        }
        if !min_y_local_m.is_finite() {
            min_y_local_m = 0.0;
        }
        if !max_y_local_m.is_finite() {
            max_y_local_m = altura;
        }
        println!(
            "modelo de arvore da Haruna {} variante {}: madeira {} triangulos, folhinha {} triangulos, {} tufos de {} triangulos, altura {:.1} m",
            enki::terrain::scatter::species_name(especie),
            variante,
            crescida.wood / 3,
            (crescida.mesh.idx.len() - crescida.wood.min(crescida.mesh.idx.len())) / 3,
            crescida.tufts.len(),
            tufo.idx.len() / 3,
            altura
        );
        self.modelos.insert(
            chave,
            ModeloArvoreGpu {
                vb,
                ib,
                icount: crescida.mesh.idx.len() as u32,
                altura,
                vb_tufo,
                ib_tufo,
                icount_tufo: tufo.idx.len() as u32,
                mats_tufo,
                tufos: crescida.tufts.len() as u32,
                triangulos_malha: (crescida.mesh.idx.len() / 3) as u64,
                triangulos_tufos: (crescida.tufts.len() * tufo.idx.len() / 3) as u64,
                raio_local_m,
                min_y_local_m,
                max_y_local_m,
            },
        );
    }

    /// Janela nova de arvores: garante os modelos dela que
    /// faltam, uma vez por especie e variante, agrupa as
    /// instancias e sobe uma vez. Nada por quadro. Devolve
    /// milissegundos da geracao de instancias.
    pub fn definir_janela(&mut self, r: &Renderer, props: &[PropInst], centro: [f32; 3]) -> f64 {
        // Timer desde o inicio: crescimento de modelo tambem
        // e custo da janela, log nao pode esconder o hitch.
        let inicio = Instant::now();
        let chaves: Vec<u32> = props
            .iter()
            .filter(|q| {
                enki::terrain::scatter::species_kind(q.species)
                    == enki::terrain::scatter::Kind::Tree
            })
            .map(chave_modelo_arvore)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        for chave in chaves {
            self.garantir_modelo(r, chave);
        }
        let alturas: HashMap<u32, f32> = self
            .modelos
            .iter()
            .map(|(k, m)| (*k, m.altura))
            .collect();
        let estatisticas: HashMap<u32, (u64, u64)> = self
            .modelos
            .iter()
            .map(|(k, m)| (*k, (m.triangulos_malha, m.triangulos_tufos)))
            .collect();
        let (_, sem_lod, _, com_lod, _) =
            custo_janela_arvores(props, centro, &estatisticas);
        self.triangulos_sem_lod = sem_lod;
        self.triangulos_quadro = com_lod;
        // LOD por distancia como antes, e depois tile
        // espacial para o frustum: dentro do tile perto
        // primeiro, instancias de tufo sao o prefixo. Um
        // buffer por modelo continua, cada tile e uma fatia
        // alinhada dele com bind group proprio, sem buffer
        // novo por tile e sem mudar o shader.
        let mut grupos = agrupar_arvores_enki(props, &alturas);
        for instancias in grupos.values_mut() {
            instancias.retain(|i| {
                let dx = i[0] - centro[0];
                let dy = i[1] - centro[1];
                let dz = i[2] - centro[2];
                nivel_arvore(
                    (dx * dx + dy * dy + dz * dz).sqrt(),
                    i[5],
                    centro[1] - i[1],
                ) < 2
            });
        }
        grupos.retain(|_, g| !g.is_empty());
        self.arvores_janela = grupos.values().map(|g| g.len()).sum();
        self.troncos = self.arvores_janela as u32;
        let passo = instancias_por_alinhamento(
            r.device.limits().min_storage_buffer_offset_alignment,
        );
        let mut desenhos: Vec<DesenhoArvore> = Vec::new();
        let mut copas = 0u32;
        for (chave, instancias) in grupos {
            let modelo = &self.modelos[&chave];
            let tiles = particionar_arvores_tiles(
                instancias,
                centro,
                modelo.raio_local_m,
                modelo.min_y_local_m,
                modelo.max_y_local_m,
            );
            // Fatias alinhadas: enche com instancia zerada
            // entre tiles, nunca desenhada porque o tamanho
            // da fatia no bind group e o do tile.
            let mut todas: Vec<[f32; 16]> = Vec::new();
            let mut fatias: Vec<FatiaTileArvore> = Vec::new();
            for tile in tiles {
                let resto = todas.len() % passo;
                if resto != 0 {
                    todas.resize(todas.len() + (passo - resto), [0.0; 16]);
                }
                let comeco = todas.len();
                copas += tile.instancias_tufo as u32 * modelo.tufos;
                fatias.push((
                    comeco,
                    tile.instancias.len(),
                    tile.instancias_tufo,
                    tile.min,
                    tile.max,
                ));
                todas.extend(tile.instancias);
            }
            let bytes: Vec<u8> = todas
                .iter()
                .flat_map(|i| i.iter().flat_map(|f| f.to_le_bytes()))
                .collect();
            let ibuf = r.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("arvore-ishtar-instancias"),
                size: tamanho_buffer(bytes.len(), INSTANCIA_ARVORE_BYTES),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            r.queue.write_buffer(&ibuf, 0, &bytes);
            for (comeco, quantidade, instancias_tufo, min, max) in fatias {
                let bind = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("arvore-ishtar-inst-bind"),
                    layout: &self.bgl_instancias,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &ibuf,
                                offset: (comeco * 64) as u64,
                                size: std::num::NonZeroU64::new((quantidade * 64) as u64),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: modelo.mats_tufo.as_entire_binding(),
                        },
                    ],
                });
                desenhos.push(DesenhoArvore {
                    chave,
                    bind,
                    instancias: quantidade as u32,
                    instancias_tufo: instancias_tufo as u32,
                    min,
                    max,
                });
            }
        }
        self.copas = copas;
        self.desenhos = desenhos;
        inicio.elapsed().as_secs_f64() * 1000.0
    }

    pub fn atualizar_sois(&mut self, sol: (f32, f32), sois: Vec<SolAtual>) {
        self.sol = sol;
        self.sois = sois;
    }

    fn escrever_uniform(&self, r: &Renderer, cam: &Camera, aspect: f32, far: f32, tempo: f32, modo: f32, densidade_nevoa: f32) {
        let vp = cam.view_proj(aspect, far);
        let mut dados = [0f32; 60];
        dados[..16].copy_from_slice(&vp);
        dados[16..19].copy_from_slice(&cam.eye);
        dados[20] = tempo;
        dados[21] = self.mundo_lado;
        dados[22] = self.sois.len().min(4) as f32;
        dados[23] = modo;
        dados[56] = densidade_nevoa;
        if self.sois.is_empty() {
            let (elev, azim) = self.sol;
            dados[24] = elev.cos() * azim.cos();
            dados[25] = elev.sin();
            dados[26] = elev.cos() * azim.sin();
            dados[27] = 1.0;
            dados[40..43].copy_from_slice(&[1.0, 0.95, 0.85]);
            dados[22] = 1.0;
        }
        for (k, sol) in self.sois.iter().take(4).enumerate() {
            dados[24 + k * 4] = sol.elevacao_rad.cos() * sol.azimute_rad.cos();
            dados[25 + k * 4] = sol.elevacao_rad.sin();
            dados[26 + k * 4] = sol.elevacao_rad.cos() * sol.azimute_rad.sin();
            dados[27 + k * 4] = sol.peso();
            dados[40 + k * 4..43 + k * 4].copy_from_slice(&sol.cor);
            dados[43 + k * 4] = 1.0;
        }
        let bytes: Vec<u8> = dados.iter().flat_map(|f| f.to_le_bytes()).collect();
        r.queue.write_buffer(&self.uniform, 0, &bytes);
    }

    pub fn desenhar(
        &self,
        r: &Renderer,
        view: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        cam: &Camera,
        aspect: f32,
        far: f32,
        tempo: f32,
        densidade_nevoa: f32,
    ) {
        if self.desenhos.is_empty() {
            return;
        }
        // Frustum por tile: tile fora da vista nao entra em
        // nenhum dos dois modos. A caixa ja e conservadora e
        // a margem cobre erro de arredondamento do plano.
        let planos = planos_frustum(&cam.view_proj(aspect, far));
        let visiveis: Vec<&DesenhoArvore> = self
            .desenhos
            .iter()
            .filter(|d| caixa_visivel_frustum(&planos, d.min, d.max, 1.0))
            .collect();
        if visiveis.is_empty() {
            return;
        }
        // Um passe e uma submissao por modo, nao um por modelo:
        // antes eram ate 32 submissoes por quadro. O numero de
        // tufos sai de arrayLength no shader, uniform so muda
        // entre malha e tufo. Modo sem desenho visivel, tufo
        // longe da camera por exemplo, nem abre passe.
        for modo in [0.0f32, 1.0] {
            if modo > 0.5
                && !visiveis.iter().any(|d| {
                    let modelo = &self.modelos[&d.chave];
                    modelo.tufos > 0 && modelo.icount_tufo > 0 && d.instancias_tufo > 0
                })
            {
                continue;
            }
            self.escrever_uniform(r, cam, aspect, far, tempo, modo, densidade_nevoa);
            let mut enc = r.device.create_command_encoder(&Default::default());
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("arvore-ishtar"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.pipe);
                pass.set_bind_group(0, &self.bind, &[]);
                for desenho in &visiveis {
                    let modelo = &self.modelos[&desenho.chave];
                    pass.set_bind_group(1, &desenho.bind, &[]);
                    if modo < 0.5 {
                        pass.set_vertex_buffer(0, modelo.vb.slice(..));
                        pass.set_index_buffer(modelo.ib.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..modelo.icount, 0, 0..desenho.instancias);
                    } else if modelo.tufos > 0
                        && modelo.icount_tufo > 0
                        && desenho.instancias_tufo > 0
                    {
                        pass.set_vertex_buffer(0, modelo.vb_tufo.slice(..));
                        pass.set_index_buffer(modelo.ib_tufo.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(
                            0..modelo.icount_tufo,
                            0,
                            0..desenho.instancias_tufo * modelo.tufos,
                        );
                    }
                }
            }
            r.queue.submit([enc.finish()]);
        }
    }
}

/// Terreno de fundo do mundo inteiro amostrado, sob a regiao
/// detalhada do streaming. Sem ele a camera voava para fora
/// da regiao de 1536 celulas e metade da tela virava
/// horizonte cinza com grade de chunk, foto de Mateus em
/// 2026-12-29. Amostra do minimapa, 512 por lado, em
/// coordenada local da janela e tres metros abaixo do
/// terreno detalhado, para nunca brigar em profundidade.
/// Malha pura do fundo: amostra do mundo inteiro em
/// coordenada local da regiao, normal por gradiente e cor
/// sRGB crua igual a do terreno dela, convertida no shader.
/// Triangulo de terra so nasce com os quatro cantos dentro
/// da mascara. Fora dela nao ha plano nenhum: vazio e ceu
/// no horizonte, sem agua nem chao fora do mundo. Vertice
/// tem posicao, normal, cor e marca de mar, dez floats: mar
/// e horizonte liso na cor do ceu, sem ruido procedural nem
/// textura esticada em listras fora do mundo.
/// Sol do fundo: o mesmo SUN fixo do Renderer dela, que
/// ilumina o terreno detalhado. Sol da hora aqui escurecia
/// o fundo contra o detalhe claro, divisao diagonal da
/// foto de Mateus em 2026-12-29.
pub fn fundo_sol() -> [f32; 3] {
    enki::render::SUN
}

/// Cores do fundo pela mesma textura de terreno da Ishtar
/// que pinta o detalhe, sobre a amostra do mundo inteiro.
pub fn fundo_cores_ishtar(
    amostra: &crate::Mundo,
    semente: i64,
    hora: f32,
) -> Result<Vec<[u8; 3]>, String> {
    let mut servidor = Servidor::novo(amostra.clone(), semente, hora);
    let tex = servidor.textura_terreno_ishtar_lado(amostra.n)?;
    let lado = tex.pedido.largura as usize;
    if lado != amostra.n {
        return Err(format!("textura do fundo {lado} contra amostra {}", amostra.n));
    }
    Ok((0..lado * lado)
        .map(|k| [tex.rgba[k * 4], tex.rgba[k * 4 + 1], tex.rgba[k * 4 + 2]])
        .collect())
}

/// Quad de agua detalhada so nasce com os quatro cantos
/// dentro da mascara real do mundo. Fora dela o horizonte e
/// o mar liso do fundo, sem superficie com textura.
pub fn agua_quad_dentro_mascara(mascara: &[u8], n: usize, cantos: [(usize, usize); 4]) -> bool {
    mascara.len() == n * n
        && cantos
            .iter()
            .all(|&(i, j)| i < n && j < n && mascara[j * n + i] == 1)
}

/// Amostrador canônico do EET sobre o mundo da Haruna:
/// uma leitura só de altura, máscara e normal para fundo,
/// caminhada, água e cidade. Origem no canto, X para
/// leste, Z para sul, célula = lado dividido por n menos
/// um, bilinear na altura, máscara da célula mais próxima
/// e fora da grade preso na borda com máscara decidindo
/// vazio. Fallback local com a mesma conta do `sample_at`
/// do Enki atual, lendo só os campos públicos antigos do
/// `World`: clone local do Enki anterior a esse método
/// compila sem pull, e o valor não muda quando ele atualizar.
pub fn amostra_canonica(w: &World, x_m: f32, z_m: f32) -> (f32, bool, [f32; 3]) {
    let n = w.n.max(1);
    let cs = if n > 1 { w.world / (n - 1) as f32 } else { 1.0 };
    let altura = |x: f32, z: f32| -> f32 {
        if n == 1 || w.height.is_empty() {
            return w.height.first().copied().unwrap_or(0.0);
        }
        let max = (n - 1) as f32;
        let fx = (x / cs).clamp(0.0, max);
        let fz = (z / cs).clamp(0.0, max);
        let i0 = fx.floor() as usize;
        let j0 = fz.floor() as usize;
        let i1 = (i0 + 1).min(n - 1);
        let j1 = (j0 + 1).min(n - 1);
        let u = fx - i0 as f32;
        let v = fz - j0 as f32;
        let h = |i: usize, j: usize| w.height.get(j * n + i).copied().unwrap_or(0.0);
        let a = h(i0, j0) * (1.0 - u) + h(i1, j0) * u;
        let b = h(i0, j1) * (1.0 - u) + h(i1, j1) * u;
        a * (1.0 - v) + b * v
    };
    let i = ((x_m / cs).round().max(0.0) as usize).min(n - 1);
    let j = ((z_m / cs).round().max(0.0) as usize).min(n - 1);
    let dx = (altura(x_m + cs, z_m) - altura(x_m - cs, z_m)) / (2.0 * cs);
    let dz = (altura(x_m, z_m + cs) - altura(x_m, z_m - cs)) / (2.0 * cs);
    let inv = 1.0 / (dx * dx + 1.0 + dz * dz).sqrt();
    (
        altura(x_m, z_m),
        w.mask.get(j * n + i).copied().unwrap_or(0) == 1,
        [-dx * inv, inv, -dz * inv],
    )
}

/// Sag medido do fundo: rebaixamento só onde a curvatura
/// entre amostras vizinhas pode abrir fresta de junção em
/// T, proporcional ao erro de corda medido na célula.
/// Plano desce 0,02 m, relevo quebrado até 0,60 m, normal
/// e cor continuam da altura verdadeira. Fundo inteiro
/// meio metro abaixo virava degrau no perímetro inteiro.
pub fn sag_medido(h: f32, vizinhos: [f32; 4]) -> f32 {
    let erro = vizinhos.iter().map(|v| (h - v).abs()).fold(0.0f32, f32::max);
    (0.02 + erro * 0.08).clamp(0.02, 0.60)
}

/// Detalhe derivado por hash da instância do scatter, sem
/// campo novo no `.bin` e sem tocar no modelo da Haruna:
/// subvegetação, pedra miúda e variação nascem da célula,
/// da seed e do sal, determinísticos em qualquer cliente.
pub fn detalhe_hash(seed: u32, celula: u32, sal: u32) -> f32 {
    // Mesma mistura do `detail_hash` do Enki atual, local
    // para clone antigo compilar sem pull e sem mudar valor.
    let mut x = (celula ^ seed ^ sal).wrapping_mul(0x9e37_79b1);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85eb_ca77);
    x ^= x >> 13;
    x = x.wrapping_mul(0xc2b2_ae3d);
    x ^= x >> 16;
    (x & 0xffff) as f32 / 65535.0
}

/// Estatística do banco de prova de câmera fixa: mediana
/// e p99 de tempo de quadro, com o nível de qualidade
/// registrado junto para desempenho não esconder cena
/// mais pobre. Céu continua HD, qualidade não degrada
/// em silêncio.
pub fn banco_prova_quadros(tempos_ms: &[f64]) -> (f64, f64) {
    if tempos_ms.is_empty() { return (0.0, 0.0); }
    let mut v = tempos_ms.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mediana = v[v.len() / 2];
    let p99 = v[((v.len() as f64 * 0.99).ceil() as usize).saturating_sub(1).min(v.len() - 1)];
    (mediana, p99)
}

pub fn fundo_malha(w: &World, origem_m: [f32; 2]) -> (Vec<f32>, Vec<u32>) {
    let n = w.n;
    let cs = w.world / (n - 1).max(1) as f32;
    let mut verts: Vec<f32> = Vec::with_capacity(n * n * 10);
    for j in 0..n {
        for i in 0..n {
            let k = j * n + i;
            let x = fundo_vertice_local(i as f32 * cs, origem_m[0]);
            let z = fundo_vertice_local(j as f32 * cs, origem_m[1]);
            // Sag medido pela curvatura local, nao fundo
            // inteiro rebaixado: plano quase encosta no
            // detalhe, relevo quebrado desce o bastante
            // para a corda grossa nao abrir fresta. Quem
            // garante fundo atras e o vies de profundidade.
            let sag = sag_medido(w.height[k], [
                w.height[j * n + i.saturating_sub(1)],
                w.height[j * n + (i + 1).min(n - 1)],
                w.height[j.saturating_sub(1) * n + i],
                w.height[(j + 1).min(n - 1) * n + i],
            ]);
            // water do Enki e gabarito, nunca apresentacao:
            // fundo usa altura e nivel do mar, igual a regra
            // da agua da Ishtar no detalhe.
            let y = w.height[k].max(w.sea) - sag;
            let i0 = i.saturating_sub(1);
            let i1 = (i + 1).min(n - 1);
            let j0 = j.saturating_sub(1);
            let j1 = (j + 1).min(n - 1);
            let dx = (w.height[j * n + i1] - w.height[j * n + i0])
                / ((i1 - i0).max(1) as f32 * cs);
            let dz = (w.height[j1 * n + i] - w.height[j0 * n + i])
                / ((j1 - j0).max(1) as f32 * cs);
            let inv = 1.0 / (dx * dx + 1.0 + dz * dz).sqrt();
            let cor = if w.height[k] < w.sea {
                [36.0 / 255.0, 115.0 / 255.0, 199.0 / 255.0]
            } else {
                [
                    w.color[k][0] as f32 / 255.0,
                    w.color[k][1] as f32 / 255.0,
                    w.color[k][2] as f32 / 255.0,
                ]
            };
            let mar = if w.mask[k] == 0 || w.height[k] < w.sea { 1.0 } else { 0.0 };
            verts.extend_from_slice(&[
                x, y, z,
                -dx * inv, inv, -dz * inv,
                cor[0], cor[1], cor[2],
                mar,
            ]);
        }
    }
    let mut idx: Vec<u32> = Vec::new();
    for j in 0..n - 1 {
        for i in 0..n - 1 {
            let a = (j * n + i) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            if w.mask[a as usize] == 1
                && w.mask[b as usize] == 1
                && w.mask[c as usize] == 1
                && w.mask[d as usize] == 1
            {
                idx.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
    }
    // Sem plano de mar largo: fora da mascara e vazio e o
    // horizonte fecha no ceu. O plano cobria o vazio com
    // agua e o chao preenchido aparecia debaixo dela, foto
    // de Mateus em 2026-12-30. Mar so dentro da mascara,
    // onde a altura fica abaixo do nivel dela.
    (verts, idx)
}

pub struct FundoMundo {
    pipe: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    icount: u32,
    pub triangulos: usize,
}

const FUNDO_WGSL: &str = r#"
struct Cam { view_proj: mat4x4<f32>, eye: vec4<f32>, params: vec4<f32> };
@group(0) @binding(0) var<uniform> cam: Cam;
struct VIn { @location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) cor: vec3<f32>, @location(3) mar: f32 };
struct VOut { @builtin(position) clip: vec4<f32>, @location(0) wp: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) cor: vec3<f32>, @location(3) mar: f32 };
@vertex fn vs(i: VIn) -> VOut {
  var o: VOut;
  o.clip = cam.view_proj * vec4<f32>(i.pos, 1.0);
  o.wp = i.pos; o.nrm = i.nrm; o.cor = i.cor; o.mar = i.mar;
  return o;
}
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
  let lo = c / 12.92;
  let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
  return select(hi, lo, c <= vec3<f32>(0.04045));
}
fn hash2(p: vec2<f32>) -> f32 {
  return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn noise2(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  let a = hash2(i);
  let b = hash2(i + vec2<f32>(1.0, 0.0));
  let c = hash2(i + vec2<f32>(0.0, 1.0));
  let d = hash2(i + vec2<f32>(1.0, 1.0));
  return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}
@fragment fn fs(i: VOut) -> @location(0) vec4<f32> {
  // Mesma luz e mesmo detalhe procedural do terrain.wgsl
  // dela, sobre a mesma cor de entrada: textura Ishtar.
  // Cor crua do Enki aqui contra textura Ishtar no detalhe
  // era a divisao diagonal escura, foto de Mateus em
  // 2026-12-29. params.x e a densidade da nevoa, params.yzw
  // a direcao do sol. Posicao mundial para o ruido: wp e
  // local, mas o ruido dela tambem usa wp local da regiao,
  // entao os dois lados da borda quebram igual.
  let mar = clamp(i.mar, 0.0, 1.0);
  let terra = 1.0 - mar;
  let p = i.wp.xz;
  let d1 = noise2(p * 0.55);
  let d2 = noise2(p * 2.7 + vec2<f32>(13.0, 7.0));
  let d3 = noise2(p * 9.0 + vec2<f32>(3.0, 11.0));
  let dcam = distance(i.wp, cam.eye.xyz);
  let dlod = exp(-dcam / 5000.0) * terra;
  let det = mix(0.5, d1 * 0.55 + d2 * 0.3 + d3 * 0.15, dlod);
  let dn = vec3<f32>((d2 - 0.5) * 0.35, 0.0, (d3 - 0.5) * 0.35) * dlod;
  let n = normalize(mix(i.nrm, vec3<f32>(0.0, 1.0, 0.0), mar) + dn);
  let l = normalize(cam.params.yzw);
  var base = srgb_to_linear(i.cor);
  base *= mix(1.0, 0.84 + 0.34 * det, terra);
  base = mix(base, base * vec3<f32>(1.06, 0.98, 0.88),
             clamp((d1 - 0.45) * 1.6, 0.0, 1.0) * 0.5 * terra);
  let ndl = max(dot(n, l), 0.0);
  let sky = vec3<f32>(0.30, 0.42, 0.58);
  let ground = vec3<f32>(0.14, 0.13, 0.11);
  let hemi = mix(ground, sky, n.y * 0.5 + 0.5);
  var col = base * (hemi * 0.62 + vec3<f32>(1.0, 0.94, 0.82) * ndl * 0.95);
  let spec = pow(max(dot(reflect(-l, n), normalize(cam.eye.xyz - i.wp)), 0.0), 24.0);
  col += spec * 0.05 * ndl * terra;
  let d = distance(i.wp, cam.eye.xyz);
  let fog = 1.0 - exp(-pow(d * cam.params.x, 1.7));
  col = mix(col, vec3<f32>(0.58, 0.65, 0.74), clamp(fog, 0.0, 0.92));
  // Horizonte de mar liso na cor do ceu: gradiente so por
  // distancia, sem ruido, sem textura e sem listra de
  // paleta. Fora da mascara o vazio fecha em azul de ceu
  // de horizonte, nao em plano de agua esticada.
  let horizonte = smoothstep(600.0, 9000.0, d);
  let cor_ceu = srgb_to_linear(vec3<f32>(0.34, 0.57, 0.94));
  col = mix(col, cor_ceu, mar * horizonte * 0.82);
  return vec4<f32>(col, 1.0);
}
"#;

impl FundoMundo {
    pub fn novo(r: &Renderer, format: wgpu::TextureFormat, prep: &Preparado) -> Option<FundoMundo> {
        let w = &prep.minimapa_mundo;
        if !fundo_amostra_valida(prep.mundo_total_m, w.world, prep.mundo_ishtar.world) {
            return None;
        }
        let n = w.n;
        let (verts, idx) = fundo_malha(w, prep.origem_m);
        let triangulos = idx.len() / 3;
        let vb = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fundo-mundo-vb"),
            size: (verts.len() * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        r.queue.write_buffer(&vb, 0, &verts.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        let ib = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fundo-mundo-ib"),
            size: (idx.len() * 4) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        r.queue.write_buffer(&ib, 0, &idx.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        let uniform = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fundo-mundo-uniform"),
            size: 96,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bgl = r.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fundo-mundo-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(96),
                },
                count: None,
            }],
        });
        let bind = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fundo-mundo-bind"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let layout = r.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fundo-mundo-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let sh = r.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fundo-mundo"),
            source: wgpu::ShaderSource::Wgsl(FUNDO_WGSL.into()),
        });
        let pipe = r.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fundo-mundo-pipe"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &sh,
                entry_point: Some("vs"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 40,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sh,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                // Fundo sempre atras do detalhe: vies positivo
                // empurra a profundidade dele para longe, entao
                // terreno detalhado cobre o placeholder e fundo
                // so aparece onde nao ha chunk detalhado.
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        eprintln!(
            "[fundo] terreno do mundo inteiro amostrado {}x{}, {} triangulos sob a regiao detalhada",
            n, n, triangulos
        );
        Some(FundoMundo { pipe, bind, uniform, vb, ib, icount: idx.len() as u32, triangulos })
    }

    pub fn desenhar(&self, r: &Renderer, view: &wgpu::TextureView, depth: &wgpu::TextureView,
                    cam: &Camera, aspect: f32, far: f32, densidade_nevoa: f32) {
        let vp = cam.view_proj(aspect, far);
        let mut dados = [0f32; 24];
        dados[..16].copy_from_slice(&vp);
        dados[16] = cam.eye[0]; dados[17] = cam.eye[1]; dados[18] = cam.eye[2];
        dados[20] = densidade_nevoa;
        dados[21..24].copy_from_slice(&fundo_sol());
        r.queue.write_buffer(&self.uniform, 0, &dados.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        let mut enc = r.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("fundo-mundo"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipe);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.vb.slice(..));
            pass.set_index_buffer(self.ib.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.icount, 0, 0..1);
        }
        r.queue.submit([enc.finish()]);
    }
}

/// Chunk residente de um grupo num LOD: buffers proprios,
/// teto de bytes por chunk, nunca a cidade inteira num
/// buffer so. Na UHD 620 o buffer unico do LOD0 pedia
/// 417 MB contra teto de 256 MB e a janela fechava.
struct ChunkCidadeGpu {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    icount: u32,
}

/// Grupo residente na GPU, chunks dele num LOD, bytes
/// somados e ultimo quadro em que foi desejado, para o
/// despejo por orcamento tirar primeiro quem saiu de vista.
struct GrupoResidente {
    chunks: Vec<ChunkCidadeGpu>,
    bytes: usize,
    ultimo_uso: u64,
}

/// Orcamento residente da cidade na GPU, bytes somados de
/// todos os grupos e LODs: perto entra LOD0, longe LOD1,
/// alem do orcamento o grupo mais distante espera em vez
/// de estourar memoria da integrada.
pub const ORCAMENTO_CIDADE_GPU_BYTES: usize = 96 * 1024 * 1024;
/// Teto de um chunk da cidade, vb mais ib somados.
pub const CHUNK_CIDADE_MAX_BYTES: usize = 16 * 1024 * 1024;
/// Teto de subida por quadro, para teleporte nao travar o
/// quadro subindo a cidade inteira de uma vez. O primeiro
/// grupo desejado sempre sobe, mesmo acima do teto.
pub const SUBIDA_CIDADE_QUADRO_BYTES: usize = 40 * 1024 * 1024;

/// Faixa de um grupo num LOD, casada pelo nome do grupo e,
/// sem nome igual, pela posicao quando a contagem bate, o
/// contrato de mesma ordem nos dois LODs. Funcao pura para
/// o smoke conferir o casamento sem GPU.
pub fn faixa_para_grupo<'a>(
    faixas: &'a [crate::marduk::FaixaGrupoGpu],
    nome: &str,
    indice: usize,
    total_grupos: usize,
) -> Option<&'a crate::marduk::FaixaGrupoGpu> {
    faixas
        .iter()
        .find(|f| f.nome == nome)
        .or_else(|| {
            if faixas.len() == total_grupos {
                faixas.get(indice)
            } else {
                None
            }
        })
}

/// Passe da cidade do Marduk, desenhado pelo EET depois do
/// render dela e das arvores, antes do ceu e da agua: malha do
/// gerador transposta para o centro do mundo, textura procedural
/// da Ishtar por material do MTL em array de texturas, tinta Kd,
/// luz somada por sol, sombra do terreno e nevoa do terreno dela no
/// `cidade_marduk.wgsl`. Com grupos nomeados, um por
/// assentamento, cada grupo decide sozinho: perto LOD0,
/// longe LOD1, alem do corte de culling nao desenha, pela
/// funcao pura `marduk::decisao_grupo`. Sem grupos nomeados
/// o comportamento e o antigo, LOD pela distancia ao centro
/// e desenho inteiro. Sem cidade pedida o passe nem nasce
/// e o voo nao paga nada.
pub struct CidadeMarduk {
    pipe: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    /// Pacote da cidade compartilhado, fonte dos chunks sob
    /// demanda: nada sobe na criacao do passe, grupo so entra
    /// na GPU quando a camera chega perto dele.
    pacote: Arc<crate::marduk::PacoteCidade>,
    deslocamento: [f32; 3],
    tem_lod1: bool,
    /// Teto de chunk e orcamento residente derivados do
    /// limite real do device, nunca acima das constantes.
    chunk_max_bytes: usize,
    orcamento_bytes: usize,
    /// Grupos residentes por LOD e nome, com despejo por
    /// orcamento. Interior mutavel porque desenhar recebe
    /// referencia compartilhada nos dois caminhos, janela e
    /// foto offscreen.
    residentes: std::cell::RefCell<HashMap<(usize, String), GrupoResidente>>,
    quadro: std::cell::Cell<u64>,
    /// Grupos do LOD0 com centro e raio no mundo, a lista
    /// que decide culling e LOD por assentamento.
    grupos: Vec<crate::marduk::FaixaGrupoGpu>,
    tem_grupos: bool,
    centro: [f32; 3],
    sol: (f32, f32),
    sois: Vec<SolAtual>,
    mundo_lado: f32,
    pub triangulos_lod0: usize,
    pub triangulos_lod1: usize,
    /// Ultimo resumo desenhado, grupos em LOD0, LOD1 e
    /// cortados, para o log so falar quando muda.
    ultimo_desenho: std::cell::Cell<(usize, usize, usize)>,
    /// LOD anterior por grupo, para histerese na fronteira.
    lod_anterior: Vec<std::cell::Cell<Option<usize>>>,
}

/// Array de texturas dos materiais da Ishtar da cidade, cor ou
/// normal, com mipmaps gerados por caixa 2x2 com volta nos dois
/// eixos, tile periodico dela.
fn subir_array_materiais(
    r: &Renderer,
    texturas: &[ishtar::Textura],
    rotulo: &str,
) -> wgpu::TextureView {
    let (w, h) = (texturas[0].pedido.largura, texturas[0].pedido.altura);
    let niveis = (32 - w.max(h).leading_zeros()).max(1);
    let tex = r.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(rotulo),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: texturas.len() as u32,
        },
        mip_level_count: niveis,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for (camada, textura) in texturas.iter().enumerate() {
        let mut atual = textura.rgba.clone();
        let (mut mw, mut mh) = (w, h);
        for nivel in 0..niveis {
            r.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: nivel,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: camada as u32,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &atual,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(mw * 4),
                    rows_per_image: Some(mh),
                },
                wgpu::Extent3d {
                    width: mw,
                    height: mh,
                    depth_or_array_layers: 1,
                },
            );
            if nivel + 1 == niveis {
                break;
            }
            let (nw, nh) = ((mw / 2).max(1), (mh / 2).max(1));
            let mut prox = vec![0u8; (nw * nh * 4) as usize];
            for y in 0..nh {
                for x in 0..nw {
                    for c in 0..4 {
                        let mut soma = 0u32;
                        for dy in 0..2 {
                            for dx in 0..2 {
                                let sx = (x * 2 + dx) % mw;
                                let sy = (y * 2 + dy) % mh;
                                soma += atual[((sy * mw + sx) * 4 + c) as usize] as u32;
                            }
                        }
                        prox[((y * nw + x) * 4 + c) as usize] = (soma / 4) as u8;
                    }
                }
            }
            atual = prox;
            mw = nw;
            mh = nh;
        }
    }
    tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

impl CidadeMarduk {
    pub fn novo(
        r: &Renderer,
        format: wgpu::TextureFormat,
        prep: &Preparado,
    ) -> Option<CidadeMarduk> {
        let pacote = prep.cidade.as_ref()?;
        let inicio = Instant::now();
        let mut cores: Vec<ishtar::Textura> = Vec::new();
        let mut normais: Vec<ishtar::Textura> = Vec::new();
        for (k, material) in crate::marduk::MATERIAIS_ISHTAR.iter().enumerate() {
            let gerado = ishtar::gerar_material(
                *material,
                prep.semente,
                256,
                256,
                crate::marduk::ESCALA_MATERIAL_M[k],
            )
            .expect("material da cidade da Ishtar");
            cores.push(gerado.cor);
            normais.push(gerado.normal);
        }
        let lado_sombra = (prep.sombra_vis.len() as f64).sqrt() as u32;
        let sombra_rgba: Vec<u8> = prep
            .sombra_vis
            .iter()
            .flat_map(|&v| {
                let b = (v.clamp(0.0, 1.0) * 255.0) as u8;
                [b, b, b, 255]
            })
            .collect();
        let sombra = ishtar::Textura {
            pedido: ishtar::Pedido::novo(ishtar::Tipo::Classificacao, 0, lado_sombra, lado_sombra),
            rgba: sombra_rgba,
            tempo_geracao: std::time::Duration::ZERO,
        };
        let amost = r.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cidade-marduk-amost"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 4,
            ..Default::default()
        });
        let uniform = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cidade-marduk-uniform"),
            size: UNIFORM_CIDADE_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let entrada_array = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            count: None,
        };
        let bgl = r.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cidade-marduk-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(UNIFORM_CIDADE_BYTES),
                    },
                    count: None,
                },
                entrada_array(1),
                entrada_array(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let vista_cor = subir_array_materiais(r, &cores, "cidade-marduk-cor");
        let vista_normal = subir_array_materiais(r, &normais, "cidade-marduk-normal");
        let vista_sombra = subir_textura(r, &sombra, "cidade-marduk-sombra");
        let bind = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cidade-marduk-bind"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&vista_cor),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&vista_normal),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&vista_sombra),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&amost),
                },
            ],
        });
        let layout = r.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cidade-marduk-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let sh = r.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cidade-marduk"),
            source: wgpu::ShaderSource::Wgsl(include_str!("cidade_marduk.wgsl").into()),
        });
        let pipe = r.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cidade-marduk-pipe"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &sh,
                entry_point: Some("vs"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 48,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3
                    ],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sh,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: enki::render::DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                // Vies de profundidade: rua, praca e cais da cidade
                // nao brigam com o terreno dela de longe, sem disco
                // piscando. Edificio ganha o mesmo vies pequeno.
                bias: wgpu::DepthBiasState {
                    constant: -2,
                    slope_scale: -2.0,
                    clamp: 0.0,
                },
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // Nada da cidade sobe aqui: grupo entra na GPU sob
        // demanda, em chunks indexados com teto derivado do
        // limite real do device. Buffer unico do LOD0 pedia
        // 417 MB na UHD 620, teto de 256 MB, e fechava a
        // janela antes do primeiro quadro.
        let limite_buffer = r.device.limits().max_buffer_size as usize;
        let chunk_max_bytes = CHUNK_CIDADE_MAX_BYTES
            .min((limite_buffer / 16).max(1024 * 1024))
            .max(3 * 48 + 3 * 4);
        let orcamento_bytes = ORCAMENTO_CIDADE_GPU_BYTES
            .min((limite_buffer / 2).max(chunk_max_bytes * 2));
        let triangulos = [
            pacote.lod0.triangulos.len(),
            pacote.lod1.as_ref().map(|l| l.triangulos.len()).unwrap_or(0),
        ];
        let d = prep.cidade_deslocamento;
        let grupos_lod0: Vec<crate::marduk::FaixaGrupoGpu> = pacote
            .lod0
            .grupos_info()
            .into_iter()
            .map(|g| crate::marduk::FaixaGrupoGpu {
                nome: g.nome,
                centro: [g.centro[0] + d[0], g.centro[1] + d[1], g.centro[2] + d[2]],
                raio_m: g.raio_m,
                min: [g.min[0] + d[0], g.min[1] + d[1], g.min[2] + d[2]],
                max: [g.max[0] + d[0], g.max[1] + d[1], g.max[2] + d[2]],
                inicio: 0,
                quantidade: g.triangulos * 3,
                triangulos: g.triangulos,
            })
            .collect();
        println!(
            "cidade Marduk sob demanda: LOD0 {} triangulos, LOD1 {} triangulos, {} grupos, chunk ate {} MiB, orcamento residente {} MiB, limite de buffer do device {} MiB",
            triangulos[0],
            triangulos[1],
            grupos_lod0.len(),
            chunk_max_bytes / (1024 * 1024),
            orcamento_bytes / (1024 * 1024),
            limite_buffer / (1024 * 1024),
        );
        let tem_grupos = pacote.lod0.tem_grupos_nomeados();
        let centro_local = pacote.lod0.centro_local();
        let centro = [
            centro_local[0] + prep.cidade_deslocamento[0],
            centro_local[1] + prep.cidade_deslocamento[1],
            centro_local[2] + prep.cidade_deslocamento[2],
        ];
        println!(
            "cidade Marduk pronta em {:.1} ms, centro ({:.0}, {:.0}, {:.0}), materiais da Ishtar {:?}",
            inicio.elapsed().as_secs_f64() * 1000.0,
            centro[0],
            centro[1],
            centro[2],
            crate::marduk::MATERIAIS_ISHTAR
                .iter()
                .map(|m| m.nome())
                .collect::<Vec<_>>()
        );
        let total_grupos = grupos_lod0.len();
        Some(CidadeMarduk {
            pipe,
            bind,
            uniform,
            pacote: prep.cidade.clone().expect("pacote conferido acima"),
            deslocamento: prep.cidade_deslocamento,
            tem_lod1: pacote.lod1.is_some(),
            chunk_max_bytes,
            orcamento_bytes,
            residentes: std::cell::RefCell::new(HashMap::new()),
            quadro: std::cell::Cell::new(0),
            grupos: grupos_lod0,
            tem_grupos,
            centro,
            sol: prep.sol,
            sois: prep.sois.clone(),
            mundo_lado: prep.mundo_ishtar.world,
            triangulos_lod0: triangulos[0],
            triangulos_lod1: triangulos[1],
            ultimo_desenho: std::cell::Cell::new((usize::MAX, usize::MAX, usize::MAX)),
            lod_anterior: (0..total_grupos).map(|_| std::cell::Cell::new(None)).collect(),
        })
    }

    pub fn centro(&self) -> [f32; 3] {
        self.centro
    }

    pub fn atualizar_sois(&mut self, sol: (f32, f32), sois: Vec<SolAtual>) {
        self.sol = sol;
        self.sois = sois;
    }

    pub fn desenhar(
        &self,
        r: &Renderer,
        view: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        cam: &Camera,
        aspect: f32,
        far: f32,
        tempo: f32,
        densidade_nevoa: f32,
    ) {
        // Decisao por grupo: frustum pela caixa do grupo,
        // depois culling e LOD de cada assentamento pela
        // distancia ao centro dele. Sem grupo nomeado o
        // caminho antigo de LOD unico fica, so o frustum
        // corta a cidade inteira quando ela esta atras da
        // camera. Margem cobre a diferenca de caixa entre
        // LOD0 e LOD1 do mesmo grupo.
        let vp = cam.view_proj(aspect, far);
        let planos = planos_frustum(&vp);
        // Desejados neste quadro: LOD, indice do grupo, nome
        // e distancia ate a borda, perto primeiro para a
        // subida e o orcamento servirem quem esta na frente
        // da camera antes de assentamento distante.
        let mut desejados: Vec<(usize, usize, String, f32)> = Vec::new();
        for (indice, grupo) in self.grupos.iter().enumerate() {
            if !grupo_na_janela(grupo.centro, grupo.raio_m, self.mundo_lado) {
                continue;
            }
            let margem = (grupo.raio_m * 0.02).max(4.0);
            if !caixa_visivel_frustum(&planos, grupo.min, grupo.max, margem) {
                continue;
            }
            let dx = cam.eye[0] - grupo.centro[0];
            let dy = cam.eye[1] - grupo.centro[1];
            let dz = cam.eye[2] - grupo.centro[2];
            let distancia = (dx * dx + dy * dy + dz * dz).sqrt();
            if let Some(lod) = crate::marduk::decisao_grupo_histerese(
                distancia,
                grupo.raio_m,
                far,
                self.tem_lod1,
                self.tem_grupos,
                self.lod_anterior.get(indice).and_then(|c| c.get()),
            ) {
                if let Some(c) = self.lod_anterior.get(indice) {
                    c.set(Some(lod));
                }
                let borda = (distancia - grupo.raio_m.max(0.0)).max(0.0);
                desejados.push((lod, indice, grupo.nome.clone(), borda));
            }
        }
        desejados.sort_by(|a, b| a.3.partial_cmp(&b.3).unwrap_or(std::cmp::Ordering::Equal));
        let quadro = self.quadro.get() + 1;
        self.quadro.set(quadro);
        let chaves_desejadas: HashSet<(usize, String)> = desejados
            .iter()
            .map(|(lod, _, nome, _)| (*lod, nome.clone()))
            .collect();
        let mut residentes = self.residentes.borrow_mut();
        for chave in &chaves_desejadas {
            if let Some(g) = residentes.get_mut(chave) {
                g.ultimo_uso = quadro;
            }
        }
        let mut total_residente: usize = residentes.values().map(|g| g.bytes).sum();
        let mut subido_quadro = 0usize;
        for (lod, indice, nome, _) in &desejados {
            let chave = (*lod, nome.clone());
            if residentes.contains_key(&chave) {
                continue;
            }
            if subido_quadro >= SUBIDA_CIDADE_QUADRO_BYTES {
                break;
            }
            let chunks_cpu = self.pacote.cidade_lod(*lod).preparo_gpu_grupo(
                self.deslocamento,
                nome,
                *indice,
                self.chunk_max_bytes,
            );
            if chunks_cpu.is_empty() {
                continue;
            }
            let bytes_grupo: usize = chunks_cpu.iter().map(|c| c.bytes()).sum();
            // Orcamento cheio: despeja quem nao e desejado,
            // mais antigo primeiro, antes de recusar grupo
            // visivel. Sem despejo possivel, grupo distante
            // espera o proximo quadro ou a camera chegar
            // perto, nunca estoura buffer nem memoria.
            while total_residente + bytes_grupo > self.orcamento_bytes {
                let vitima = residentes
                    .iter()
                    .filter(|(k, _)| !chaves_desejadas.contains(*k))
                    .min_by_key(|(_, g)| g.ultimo_uso)
                    .map(|(k, _)| k.clone());
                match vitima {
                    Some(k) => {
                        if let Some(g) = residentes.remove(&k) {
                            total_residente -= g.bytes;
                        }
                    }
                    None => break,
                }
            }
            if total_residente > 0 && total_residente + bytes_grupo > self.orcamento_bytes {
                continue;
            }
            let mut chunks = Vec::with_capacity(chunks_cpu.len());
            for chunk in &chunks_cpu {
                let bytes_v: Vec<u8> =
                    chunk.vertices.iter().flat_map(|f| f.to_le_bytes()).collect();
                let bytes_i: Vec<u8> =
                    chunk.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
                let vb = r.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("cidade-marduk-vb"),
                    size: tamanho_buffer(bytes_v.len(), 48),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                if !bytes_v.is_empty() {
                    r.queue.write_buffer(&vb, 0, &bytes_v);
                }
                let ib = r.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("cidade-marduk-ib"),
                    size: tamanho_buffer(bytes_i.len(), 4),
                    usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                if !bytes_i.is_empty() {
                    r.queue.write_buffer(&ib, 0, &bytes_i);
                }
                chunks.push(ChunkCidadeGpu {
                    vb,
                    ib,
                    icount: chunk.indices.len() as u32,
                });
            }
            eprintln!(
                "[cidade Marduk] grupo {nome} LOD{lod} residente: {} chunks, {:.1} MiB, total residente {:.1} MiB de {} MiB",
                chunks.len(),
                bytes_grupo as f64 / 1048576.0,
                (total_residente + bytes_grupo) as f64 / 1048576.0,
                self.orcamento_bytes / (1024 * 1024),
            );
            total_residente += bytes_grupo;
            subido_quadro += bytes_grupo;
            residentes.insert(
                chave,
                GrupoResidente {
                    chunks,
                    bytes: bytes_grupo,
                    ultimo_uso: quadro,
                },
            );
        }
        // Cache fora de vista so fica enquanto couber no
        // orcamento; acima dele sai o mais antigo.
        while total_residente > self.orcamento_bytes {
            let vitima = residentes
                .iter()
                .filter(|(k, _)| !chaves_desejadas.contains(*k))
                .min_by_key(|(_, g)| g.ultimo_uso)
                .map(|(k, _)| k.clone());
            match vitima {
                Some(k) => {
                    if let Some(g) = residentes.remove(&k) {
                        total_residente -= g.bytes;
                    }
                }
                None => break,
            }
        }
        let plano: Vec<(usize, String)> = desejados
            .iter()
            .map(|(lod, _, nome, _)| (*lod, nome.clone()))
            .filter(|chave| residentes.contains_key(chave))
            .collect();
        let em_lod0 = plano.iter().filter(|(lod, _)| *lod == 0).count();
        let em_lod1 = plano.iter().filter(|(lod, _)| *lod == 1).count();
        let cortados = self.grupos.len().saturating_sub(plano.len());
        if self.ultimo_desenho.get() != (em_lod0, em_lod1, cortados) {
            self.ultimo_desenho.set((em_lod0, em_lod1, cortados));
            eprintln!(
                "[cidade Marduk] grupos desenhados LOD0 {em_lod0} LOD1 {em_lod1} cortados {cortados} de {} grupos, triangulos LOD0 {} LOD1 {}, residente {:.1} MiB",
                self.grupos.len(),
                self.triangulos_lod0,
                self.triangulos_lod1,
                total_residente as f64 / 1048576.0,
            );
        }
        if plano.is_empty() {
            return;
        }
        let mut dados = [0f32; 60];
        dados[..16].copy_from_slice(&vp);
        dados[16..19].copy_from_slice(&cam.eye);
        dados[20] = tempo;
        dados[21] = self.mundo_lado;
        dados[22] = self.sois.len().min(4) as f32;
        dados[23] = if em_lod1 > 0 && em_lod0 == 0 { 1.0 } else { 0.0 };
        dados[56] = densidade_nevoa;
        if self.sois.is_empty() {
            let (elev, azim) = self.sol;
            dados[24] = elev.cos() * azim.cos();
            dados[25] = elev.sin();
            dados[26] = elev.cos() * azim.sin();
            dados[27] = 1.0;
            dados[40..43].copy_from_slice(&[1.0, 0.95, 0.85]);
            dados[22] = 1.0;
        }
        for (k, sol) in self.sois.iter().take(4).enumerate() {
            dados[24 + k * 4] = sol.elevacao_rad.cos() * sol.azimute_rad.cos();
            dados[25 + k * 4] = sol.elevacao_rad.sin();
            dados[26 + k * 4] = sol.elevacao_rad.cos() * sol.azimute_rad.sin();
            dados[27 + k * 4] = sol.peso();
            dados[40 + k * 4..43 + k * 4].copy_from_slice(&sol.cor);
            dados[43 + k * 4] = 1.0;
        }
        let bytes: Vec<u8> = dados.iter().flat_map(|f| f.to_le_bytes()).collect();
        r.queue.write_buffer(&self.uniform, 0, &bytes);
        let mut enc = r.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cidade-marduk"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipe);
            pass.set_bind_group(0, &self.bind, &[]);
            for chave in &plano {
                if let Some(grupo) = residentes.get(chave) {
                    for chunk in &grupo.chunks {
                        pass.set_vertex_buffer(0, chunk.vb.slice(..));
                        pass.set_index_buffer(chunk.ib.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..chunk.icount, 0, 0..1);
                    }
                }
            }
        }
        r.queue.submit([enc.finish()]);
    }
}

/// Passe de superficie de agua da Ishtar, desenhado pelo EET depois do
/// render dela: malha dos quads onde a superficie dela tem
/// profundidade, textura de cor e mapa de normais do nucleo Fortran
/// dela, Fresnel e especular no `agua_ishtar.wgsl`. A malha de agua
/// do `Renderer` dela nasce vazia porque o mundo entregue a ele vai
/// com profundidade zero.
pub struct AguaIshtar {
    pipe: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    icount: u32,
    sol: (f32, f32),
    sois: Vec<SolAtual>,
    lamina_pipe: wgpu::RenderPipeline,
    goticula_pipe: wgpu::RenderPipeline,
    queda_bind: wgpu::BindGroup,
    queda_uniform: wgpu::Buffer,
    lamina_vb: wgpu::Buffer,
    lamina_count: u32,
    goticula_vb: wgpu::Buffer,
    goticula_count: u32,
    pub quedas_desenhadas: usize,
    vento: [f32; 4],
}

/// Teto de goticulas por quadro, nascimento proporcional a vazao.
pub const TETO_GOTICULAS: usize = 20_000;
/// Teto de bordas de queda com lamina desenhada.
pub const TETO_QUEDAS: usize = 512;

fn hash01(mut x: u64) -> f32 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    ((x >> 40) as f32) / 16_777_216.0
}

/// Geometria da queda: lamina curva do topo ao pe e instancias de
/// goticula com origem, velocidade inicial, semente, vida, tamanho
/// e y de impacto. Gerado uma vez na CPU; por quadro a GPU avalia
/// a balistica do Fortran. Devolve lamina, goticulas e bordas.
pub fn geometria_quedas(
    quedas: &[ishtar::Queda],
    teto_goticulas: usize,
) -> (Vec<[f32; 7]>, Vec<[f32; 10]>, usize) {
    // Agrupa bordas vizinhas da mesma queda: vale a de maior vazao
    // num raio de duas larguras, senao cada celula da corredeira
    // vira uma lamina sobreposta.
    let mut bordas: Vec<&ishtar::Queda> = Vec::new();
    for q in quedas {
        let perto = bordas.iter().any(|b: &&ishtar::Queda| {
            let dx = q.x - b.x;
            let dz = q.z - b.z;
            let raio = 2.0 * q.largura.max(b.largura);
            dx * dx + dz * dz < raio * raio
        });
        if !perto {
            bordas.push(q);
            if bordas.len() >= TETO_QUEDAS {
                break;
            }
        }
    }
    let mut lamina: Vec<[f32; 7]> = Vec::new();
    let vazao_max = bordas.iter().map(|q| q.vazao).fold(0.0f32, f32::max).max(1e-6);
    for (qi, q) in bordas.iter().enumerate() {
        let (px, pz) = (-q.dir_z, q.dir_x);
        let meia = q.largura * 0.62;
        // Malha irregular, nada de retangulo: colunas e linhas com
        // jitter deterministico, largura respirando ao longo da
        // queda, pe avancado e espalhado. A borda desfaz no shader
        // com ruido, nao com corte reto.
        let cols = 9usize;
        let linhas = 8usize;
        let mut pontos: Vec<[f32; 7]> = Vec::new();
        for li in 0..linhas {
            let v = li as f32 / (linhas - 1) as f32;
            let y = q.topo + (q.fundo + 0.12 - q.topo) * v.powf(1.25);
            let avanco = v * v * q.largura * 0.55;
            let respiro = 0.72 + 0.55 * v + 0.18 * (hash01(qi as u64 * 977 + li as u64 * 31) - 0.5);
            for ci in 0..cols {
                let u = ci as f32 / (cols - 1) as f32;
                let lado = u * 2.0 - 1.0;
                let jit = (hash01(qi as u64 * 131 + (li * cols + ci) as u64 * 17) - 0.5) * q.largura * 0.16;
                let jit_y = (hash01(qi as u64 * 57 + (li * cols + ci) as u64 * 23) - 0.5) * q.altura * 0.03 * v;
                pontos.push([
                    q.x + px * (meia * respiro * lado + jit) + q.dir_x * avanco,
                    y + jit_y,
                    q.z + pz * (meia * respiro * lado + jit) + q.dir_z * avanco,
                    u,
                    v,
                    (q.vazao / vazao_max).sqrt(),
                    q.altura,
                ]);
            }
        }
        for li in 0..linhas - 1 {
            for ci in 0..cols - 1 {
                let a = pontos[li * cols + ci];
                let b = pontos[li * cols + ci + 1];
                let c = pontos[(li + 1) * cols + ci];
                let d = pontos[(li + 1) * cols + ci + 1];
                lamina.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
    }
    // Nascimento proporcional a raiz da vazao: queda grande ganha
    // mais goticulas sem estourar o teto nem apagar a pequena.
    let pesos: Vec<f32> = bordas.iter().map(|q| q.vazao.max(0.01).sqrt()).collect();
    let peso_total: f32 = pesos.iter().sum();
    let mut goticulas: Vec<[f32; 10]> = Vec::new();
    for (qi, q) in bordas.iter().enumerate() {
        if peso_total <= 0.0 || teto_goticulas == 0 {
            break;
        }
        let conta = ((teto_goticulas as f32 * pesos[qi] / peso_total) as usize)
            .clamp(6, 600)
            .min(teto_goticulas.saturating_sub(goticulas.len()));
        let (px, pz) = (-q.dir_z, q.dir_x);
        let vida_queda = ((2.0 * q.altura.max(0.5) / 9.81).sqrt() * 1.15).clamp(0.35, 3.0);
        // Entropia sem gradificacao: cada atributo sai de um fluxo
        // hash independente e a posicao soma tres uniformes, o que
        // concentra no centro sem alinhar em grade nem repetir
        // padrao entre quedas vizinhas.
        let fluxo = |k: usize, sal: u64| {
            hash01((qi as u64 + 1) * 2_654_435_761 + k as u64 * 40_503 + sal * 97_409)
        };
        let gauss = |k: usize, sal: u64| {
            (fluxo(k, sal) + fluxo(k, sal + 1) + fluxo(k, sal + 2) - 1.5) / 1.5
        };
        for k in 0..conta {
            let semente = fluxo(k, 1);
            let papel = fluxo(k, 7);
            if papel < 0.78 {
                // Nuvem no pe, area mais baixa: nasce no impacto,
                // sobe devagar, expande e dissolve. Tamanho grande
                // e alfa baixo no shader fazem as instancias se
                // fundirem numa nuvem so, sem bolinha legivel.
                // Vida longa e variada, decaimento pelo envelope
                // senoidal do shader.
                let lateral = gauss(k, 11) * q.largura * 0.85;
                let avanco = q.largura * (0.18 + 0.55 * fluxo(k, 17).powf(1.6));
                let raio = (0.30 + 1.15 * fluxo(k, 19).powf(2.2))
                    * (0.55 + 0.45 * (q.vazao / vazao_max).sqrt());
                goticulas.push([
                    q.x + px * lateral + q.dir_x * avanco,
                    q.fundo + 0.15 + fluxo(k, 23).powf(2.0) * (0.4 + q.altura * 0.10).min(2.2),
                    q.z + pz * lateral + q.dir_z * avanco,
                    q.dir_x * (0.25 + 0.9 * fluxo(k, 29)) + px * gauss(k, 31) * 0.55,
                    0.35 + 1.15 * fluxo(k, 37).powf(1.7),
                    q.dir_z * (0.25 + 0.9 * fluxo(k, 41)) + pz * gauss(k, 43) * 0.55,
                    semente,
                    1.8 + 2.9 * fluxo(k, 47).powf(1.4),
                    raio,
                    q.fundo,
                ]);
            } else if papel < 0.90 {
                // Respingo curto no pe, discreto, entre a nuvem e
                // a lamina.
                let lateral = gauss(k, 53) * q.largura * 0.7;
                goticulas.push([
                    q.x + px * lateral + q.dir_x * q.largura * (0.15 + 0.4 * fluxo(k, 59)),
                    q.fundo + 0.15,
                    q.z + pz * lateral + q.dir_z * q.largura * (0.15 + 0.4 * fluxo(k, 61)),
                    q.dir_x * (0.4 + fluxo(k, 67)) + px * gauss(k, 71) * 0.8,
                    0.9 + 2.0 * fluxo(k, 73).powf(1.5),
                    q.dir_z * (0.4 + fluxo(k, 79)) + pz * gauss(k, 83) * 0.8,
                    semente,
                    0.4 + 0.55 * fluxo(k, 89),
                    0.04 + 0.07 * fluxo(k, 97),
                    q.fundo,
                ]);
            } else {
                // Gota em voo, minoria discreta: a lamina ja conta
                // a queda, quem aparece e a nuvem no pe.
                let lateral = gauss(k, 101) * q.largura * 0.55;
                let vel = q.velocidade.clamp(0.3, 4.0);
                goticulas.push([
                    q.x + px * lateral,
                    q.topo + 0.05,
                    q.z + pz * lateral,
                    q.dir_x * vel + px * gauss(k, 103) * 0.4,
                    0.2 * fluxo(k, 107),
                    q.dir_z * vel + pz * gauss(k, 109) * 0.4,
                    semente,
                    vida_queda * (0.85 + 0.3 * fluxo(k, 113)),
                    0.025 + 0.05 * fluxo(k, 127),
                    q.fundo,
                ]);
            }
        }
        if goticulas.len() >= teto_goticulas {
            break;
        }
    }
    (lamina, goticulas, bordas.len())
}

fn subir_textura(r: &Renderer, textura: &ishtar::Textura, rotulo: &str) -> wgpu::TextureView {
    subir_textura_mips(r, textura, rotulo, false)
}

/// Sobe textura com cadeia de mipmaps gerada por caixa 2x2 com
/// volta no eixo u, panorama equiretangular sem costura. Sem
/// mipmap o panorama HD cintilava e parecia baixa qualidade
/// mesmo em 1024x512; com mipmap e anisotropia o ceu longe
/// fica limpo. Custo unico por geracao, cerca de um terco a
/// mais de bytes subidos, amortizado na transicao.
fn subir_textura_mips(
    r: &Renderer,
    textura: &ishtar::Textura,
    rotulo: &str,
    mipmaps: bool,
) -> wgpu::TextureView {
    let (w, h) = (textura.pedido.largura, textura.pedido.altura);
    let niveis = if mipmaps {
        (32 - w.max(h).leading_zeros()).max(1)
    } else {
        1
    };
    let tex = r.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(rotulo),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: niveis,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    r.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &textura.rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 4),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    if mipmaps {
        let mut atual = textura.rgba.clone();
        let (mut mw, mut mh) = (w, h);
        for nivel in 1..niveis {
            let (nw, nh) = ((mw / 2).max(1), (mh / 2).max(1));
            let mut prox = vec![0u8; (nw * nh * 4) as usize];
            for y in 0..nh {
                for x in 0..nw {
                    for c in 0..4 {
                        let mut soma = 0u32;
                        for dy in 0..2 {
                            for dx in 0..2 {
                                let sx = (x * 2 + dx) % mw;
                                let sy = (y * 2 + dy).min(mh - 1);
                                soma += atual[((sy * mw + sx) * 4 + c) as usize] as u32;
                            }
                        }
                        prox[((y * nw + x) * 4 + c) as usize] = (soma / 4) as u8;
                    }
                }
            }
            r.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: nivel,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &prox,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(nw * 4),
                    rows_per_image: Some(nh),
                },
                wgpu::Extent3d {
                    width: nw,
                    height: nh,
                    depth_or_array_layers: 1,
                },
            );
            atual = prox;
            mw = nw;
            mh = nh;
        }
    }
    tex.create_view(&Default::default())
}

/// Passe de ceu proprio do EET com a base verdadeira da camera,
/// correcao da deformacao ao olhar para cima sem alterar o Enki:
/// desenha o panorama da Ishtar so onde a profundidade e 1.
pub struct CeuIshtar {
    pipe: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
    bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    /// Panorama atual e o proximo, mistura suave entre os dois
    /// no shader: ceu dinamico sem salto seco entre geracoes.
    vista_atual: wgpu::TextureView,
    vista_nova: Option<wgpu::TextureView>,
    transicao_inicio: Option<Instant>,
    /// Relogio real do veu de nuvem animado e vento dele.
    inicio: Instant,
    vento: [f32; 2],
}

impl CeuIshtar {
    pub fn novo(r: &Renderer, format: wgpu::TextureFormat, textura: &ishtar::Textura) -> CeuIshtar {
        let uniform = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ceu-ishtar-uniform"),
            size: UNIFORM_CEU_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = r.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ceu-ishtar-amost"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let bgl = r.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ceu-ishtar-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(UNIFORM_CEU_BYTES),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let vista = subir_textura_mips(r, textura, "ceu-ishtar-panorama", true);
        let bind = Self::montar_bind(r, &bgl, &uniform, &vista, &vista, &sampler);
        let layout = r.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ceu-ishtar-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let sh = r.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ceu-ishtar"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ceu_ishtar.wgsl").into()),
        });
        let pipe = r.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ceu-ishtar-pipe"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &sh,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sh,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: enki::render::DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Equal),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        CeuIshtar {
            pipe,
            bgl,
            bind,
            uniform,
            sampler,
            vista_atual: vista,
            vista_nova: None,
            transicao_inicio: None,
            inicio: Instant::now(),
            vento: [0.8, 0.6],
        }
    }

    fn montar_bind(
        r: &Renderer,
        bgl: &wgpu::BindGroupLayout,
        uniform: &wgpu::Buffer,
        atual: &wgpu::TextureView,
        nova: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        r.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ceu-ishtar-bind"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(atual) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(nova) },
            ],
        })
    }

    /// Vento do veu de nuvem animado, direcao em graus e forca.
    pub fn definir_vento(&mut self, direcao_graus: f32, forca: f32) {
        let rad = direcao_graus.to_radians();
        let escala = (forca / 6.0).clamp(0.0, 3.0);
        self.vento = [rad.cos() * escala, rad.sin() * escala];
    }

    /// Panorama novo entra como proximo e mistura suave com o
    /// atual ao longo de TRANSICAO_CEU_S, sem salto seco. Se
    /// outra geracao chegar no meio, a anterior e promovida e
    /// a mistura recomeca dela, salto no maximo do resto que
    /// faltava, declarado.
    pub fn atualizar(&mut self, r: &Renderer, textura: &ishtar::Textura) {
        if let Some(nova) = self.vista_nova.take() {
            self.vista_atual = nova;
        }
        let vista = subir_textura_mips(r, textura, "ceu-ishtar-panorama", true);
        self.bind = Self::montar_bind(
            r,
            &self.bgl,
            &self.uniform,
            &self.vista_atual,
            &vista,
            &self.sampler,
        );
        self.vista_nova = Some(vista);
        self.transicao_inicio = Some(Instant::now());
    }

    pub fn desenhar(
        &mut self,
        r: &Renderer,
        view: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        cam: &Camera,
        aspect: f32,
    ) {
        let fwd = cam.dir();
        // right horizontal e up da camera perpendicular ao fwd,
        // a base que o sky.wgsl dela nao recebe.
        let rl = (fwd[2] * fwd[2] + fwd[0] * fwd[0]).sqrt().max(1e-4);
        let right = [-fwd[2] / rl, 0.0, fwd[0] / rl];
        let up = [
            right[1] * fwd[2] - right[2] * fwd[1],
            right[2] * fwd[0] - right[0] * fwd[2],
            right[0] * fwd[1] - right[1] * fwd[0],
        ];
        // Mistura da transicao, smoothstep no tempo real. Fim
        // da transicao promove o panorama novo a atual.
        let mistura = match self.transicao_inicio {
            Some(inicio) => {
                let t = inicio.elapsed().as_secs_f32() / TRANSICAO_CEU_S;
                if t >= 1.0 {
                    if let Some(nova) = self.vista_nova.take() {
                        self.vista_atual = nova;
                        self.bind = Self::montar_bind(
                            r,
                            &self.bgl,
                            &self.uniform,
                            &self.vista_atual,
                            &self.vista_atual,
                            &self.sampler,
                        );
                    }
                    self.transicao_inicio = None;
                    0.0
                } else {
                    mistura_suave(t)
                }
            }
            None => 0.0,
        };
        let mut dados = [0f32; 20];
        dados[0..3].copy_from_slice(&fwd);
        dados[4..7].copy_from_slice(&right);
        dados[8..11].copy_from_slice(&up);
        dados[12] = (cam.fov * 0.5).tan();
        dados[13] = aspect;
        dados[14] = 0.18;
        dados[15] = mistura;
        dados[16] = self.inicio.elapsed().as_secs_f32();
        dados[17] = self.vento[0];
        dados[18] = self.vento[1];
        dados[19] = 1.0;
        let bytes: Vec<u8> = dados.iter().flat_map(|f| f.to_le_bytes()).collect();
        r.queue.write_buffer(&self.uniform, 0, &bytes);
        let mut enc = r.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ceu-ishtar"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipe);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        r.queue.submit([enc.finish()]);
    }
}

impl AguaIshtar {
    pub fn novo(r: &Renderer, format: wgpu::TextureFormat, prep: &Preparado, mesh: usize, vento_dir: f32, vento_forca: f32, altura_onda: f32) -> AguaIshtar {
        let w = &prep.mundo_ishtar;
        let n = w.n;
        let cs = w.cell_size();
        // LOD da agua respeitando --mesh: mundo maior que a malha pedida
        // usa um vertice a cada `stride` celulas (ultimo indice sempre
        // incluido) em vez da grade cheia n x n.
        let stride = ((n.saturating_sub(1)).div_ceil(mesh.max(2).saturating_sub(1))).max(1);
        let mut amostras: Vec<usize> = (0..n).step_by(stride).collect();
        if amostras.last().copied() != Some(n - 1) {
            amostras.push(n - 1);
        }
        let m = amostras.len();
        // vertices na grade amostrada, so onde a Ishtar tem agua ou na
        // borda dela, nivel dela onde molhado e chao onde seco
        let mut mapa = vec![-1i32; m * m];
        let mut verts: Vec<[f32; 10]> = Vec::new();
        let vertice = |si: usize, sj: usize, mapa: &mut Vec<i32>, verts: &mut Vec<[f32; 10]>| -> u32 {
            let sm = sj * m + si;
            if mapa[sm] < 0 {
                mapa[sm] = verts.len() as i32;
                let i = amostras[si];
                let j = amostras[sj];
                let k = j * n + i;
                let y = prep.superficie_nivel[k].max(w.height[k]) + 0.06;
                let vk = |sol: usize| {
                    prep.sombras_sois
                        .get(sol)
                        .and_then(|v| v.get(k).copied())
                        .unwrap_or(0.0)
                };
                verts.push([
                    i as f32 * cs,
                    y,
                    j as f32 * cs,
                    prep.superficie_profundidade[k],
                    prep.fluxo_vx.get(k).copied().unwrap_or(0.0),
                    prep.fluxo_vy.get(k).copied().unwrap_or(0.0),
                    vk(0), vk(1), vk(2), vk(3),
                ]);
            }
            mapa[sm] as u32
        };
        // Mascara real, nao a cheia do mundo entregue ao
        // render: fora do mundo nao nasce superficie de agua
        // com textura esticada no vazio, foto de Mateus em
        // 2026-12-29. Horizonte fora da mascara e o mar liso
        // do fundo, cor do ceu.
        let mascara = if prep.mascara_mundo.len() == n * n {
            prep.mascara_mundo.as_slice()
        } else {
            w.mask.as_slice()
        };
        let mut idx: Vec<u32> = Vec::new();
        for sj in 0..m - 1 {
            for si in 0..m - 1 {
                let cantos = [(si, sj), (si + 1, sj), (si, sj + 1), (si + 1, sj + 1)];
                let molhado = cantos.iter().any(|&(ai, aj)| {
                    let ci = amostras[ai];
                    let cj = amostras[aj];
                    prep.superficie_profundidade[cj * n + ci] > 0.05
                });
                let dentro = agua_quad_dentro_mascara(
                    mascara,
                    n,
                    cantos.map(|(ai, aj)| (amostras[ai], amostras[aj])),
                );
                if !molhado || !dentro {
                    continue;
                }
                let ia = vertice(si, sj, &mut mapa, &mut verts);
                let ib = vertice(si + 1, sj, &mut mapa, &mut verts);
                let ic = vertice(si, sj + 1, &mut mapa, &mut verts);
                let id = vertice(si + 1, sj + 1, &mut mapa, &mut verts);
                idx.extend_from_slice(&[ia, ic, ib, ib, ic, id]);
            }
        }
        println!(
            "superficie de agua da Ishtar: {} vertices, {} triangulos (estrato {}, grade amostrada {} de {})",
            verts.len(),
            idx.len() / 3,
            stride,
            m,
            n
        );
        let vb = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("agua-ishtar-vb"),
            size: tamanho_buffer(verts.len() * 40, 40),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let verts_bytes: Vec<u8> = verts.iter().flat_map(|v| v.iter().flat_map(|f| f.to_le_bytes())).collect();
        r.queue.write_buffer(&vb, 0, &verts_bytes);
        let ib = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("agua-ishtar-ib"),
            size: tamanho_buffer(idx.len() * 4, 4),
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let idx_bytes: Vec<u8> = idx.iter().flat_map(|v| v.to_le_bytes()).collect();
        r.queue.write_buffer(&ib, 0, &idx_bytes);
        let uniform = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("agua-ishtar-uniform"),
            size: UNIFORM_AGUA_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let vista_cor = subir_textura(r, &prep.textura_agua, "agua-ishtar-cor");
        let vista_normal = subir_textura(r, &prep.textura_normal, "agua-ishtar-normal");
        let amost = r.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("agua-ishtar-amost"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bgl = r.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("agua-ishtar-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(UNIFORM_AGUA_BYTES),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("agua-ishtar-bind"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&vista_cor) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&vista_normal) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&amost) },
            ],
        });
        let layout = r.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("agua-ishtar-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let sh = r.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("agua-ishtar"),
            source: wgpu::ShaderSource::Wgsl(include_str!("agua_ishtar.wgsl").into()),
        });
        let pipe = r.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("agua-ishtar-pipe"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &sh,
                entry_point: Some("vs"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 40,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x2, 3 => Float32x4],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sh,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: enki::render::DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        // Queda dagua: lamina e goticulas, geometria uma vez e
        // balistica na GPU por quadro, sem upload nem passo de CPU.
        let t_queda = Instant::now();
        let (lamina, goticulas, bordas) = geometria_quedas(&prep.quedas, TETO_GOTICULAS);
        println!(
            "queda dagua Ishtar: {} bordas com lamina, {} goticulas (teto {}), geometria {:.1} ms",
            bordas,
            goticulas.len(),
            TETO_GOTICULAS,
            t_queda.elapsed().as_secs_f64() * 1000.0
        );
        let buffer_f32 = |rotulo: &str, dados: &[[f32; 7]]| -> wgpu::Buffer {
            let buf = r.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(rotulo),
                size: (dados.len().max(1) * 28) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bytes: Vec<u8> = dados.iter().flat_map(|v| v.iter().flat_map(|f| f.to_le_bytes())).collect();
            if !bytes.is_empty() {
                r.queue.write_buffer(&buf, 0, &bytes);
            }
            buf
        };
        let lamina_vb = buffer_f32("queda-lamina-vb", &lamina);
        let goticula_vb = {
            let buf = r.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("queda-goticula-vb"),
                size: (goticulas.len().max(1) * 40) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bytes: Vec<u8> = goticulas.iter().flat_map(|v| v.iter().flat_map(|f| f.to_le_bytes())).collect();
            if !bytes.is_empty() {
                r.queue.write_buffer(&buf, 0, &bytes);
            }
            buf
        };
        let queda_uniform = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("queda-uniform"),
            size: UNIFORM_QUEDA_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let queda_bgl = r.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("queda-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(UNIFORM_QUEDA_BYTES),
                },
                count: None,
            }],
        });
        let queda_bind = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("queda-bind"),
            layout: &queda_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: queda_uniform.as_entire_binding(),
            }],
        });
        let queda_layout = r.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("queda-layout"),
            bind_group_layouts: &[Some(&queda_bgl)],
            immediate_size: 0,
        });
        let queda_sh = r.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("queda-ishtar"),
            source: wgpu::ShaderSource::Wgsl(include_str!("queda_ishtar.wgsl").into()),
        });
        let alvo = [Some(wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let profundidade = Some(wgpu::DepthStencilState {
            format: enki::render::DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        });
        let lamina_pipe = r.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("queda-lamina-pipe"),
            layout: Some(&queda_layout),
            vertex: wgpu::VertexState {
                module: &queda_sh,
                entry_point: Some("vs_lamina"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 28,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x2],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &queda_sh,
                entry_point: Some("fs_lamina"),
                targets: &alvo,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: profundidade.clone(),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let goticula_pipe = r.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("queda-goticula-pipe"),
            layout: Some(&queda_layout),
            vertex: wgpu::VertexState {
                module: &queda_sh,
                entry_point: Some("vs_goticula"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 40,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &queda_sh,
                entry_point: Some("fs_goticula"),
                targets: &alvo,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: profundidade,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        AguaIshtar {
            pipe,
            bind,
            uniform,
            vb,
            ib,
            icount: idx.len() as u32,
            sol: prep.sol,
            sois: prep.sois.clone(),
            lamina_pipe,
            goticula_pipe,
            queda_bind,
            queda_uniform,
            lamina_vb,
            lamina_count: lamina.len() as u32,
            goticula_vb,
            goticula_count: goticulas.len() as u32,
            quedas_desenhadas: bordas,
            vento: [vento_dir.to_radians().cos(), vento_dir.to_radians().sin(), vento_forca.clamp(0.0, 30.0), altura_onda.clamp(0.0, 3.0)],
        }
    }

    /// Sois atuais do relogio: Esol e brilho da agua acompanham
    /// a troca de ceu, sem ficar nos sois do preparo inicial.
    pub fn atualizar_sois(&mut self, sol: (f32, f32), sois: Vec<SolAtual>) {
        self.sol = sol;
        self.sois = sois;
    }

    /// Desenha a superficie sobre o quadro ja renderizado por ela.
    pub fn desenhar(
        &self,
        r: &Renderer,
        view: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        cam: &Camera,
        aspect: f32,
        far: f32,
        tempo: f32,
        goticulas: bool,
        densidade_nevoa: f32,
    ) {
        if self.icount == 0 && self.lamina_count == 0 {
            return;
        }
        let vp = cam.view_proj(aspect, far);
        let (elev, azim) = self.sol;
        let sun = [elev.cos() * azim.cos(), elev.sin(), elev.cos() * azim.sin()];
        let mut dados = [0f32; 64];
        dados[..16].copy_from_slice(&vp);
        dados[16..19].copy_from_slice(&cam.eye);
        dados[20..23].copy_from_slice(&sun);
        dados[23] = tempo;
        dados[24] = densidade_nevoa;
        dados[25] = 256.0;
        dados[26] = self.sois.len().min(4) as f32;
        dados[28..32].copy_from_slice(&self.vento);
        for (k, sol) in self.sois.iter().take(4).enumerate() {
            let dir = [
                sol.elevacao_rad.cos() * sol.azimute_rad.cos(),
                sol.elevacao_rad.sin(),
                sol.elevacao_rad.cos() * sol.azimute_rad.sin(),
            ];
            dados[32 + k * 4..35 + k * 4].copy_from_slice(&dir);
            dados[35 + k * 4] = sol.peso();
            dados[48 + k * 4..51 + k * 4].copy_from_slice(&sol.cor);
            dados[51 + k * 4] = 1.0;
        }
        let bytes: Vec<u8> = dados.iter().flat_map(|f| f.to_le_bytes()).collect();
        r.queue.write_buffer(&self.uniform, 0, &bytes);
        let mut enc = r.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("agua-ishtar"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipe);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.vb.slice(..));
            if self.icount > 0 {
                pass.set_pipeline(&self.pipe);
                pass.set_bind_group(0, &self.bind, &[]);
                pass.set_vertex_buffer(0, self.vb.slice(..));
                pass.set_index_buffer(self.ib.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..self.icount, 0, 0..1);
            }
            // lamina e goticulas da queda, mesmo passe e profundidade
            let d = cam.dir();
            let right_raw = [-d[2], 0.0, d[0]];
            let rl = (right_raw[0] * right_raw[0] + right_raw[2] * right_raw[2]).sqrt().max(1e-4);
            let right = [right_raw[0] / rl, 0.0, right_raw[2] / rl];
            let up = [
                right[1] * d[2] - right[2] * d[1],
                right[2] * d[0] - right[0] * d[2],
                right[0] * d[1] - right[1] * d[0],
            ];
            let mut qdados = [0f32; 36];
            qdados[..16].copy_from_slice(&vp);
            qdados[16..19].copy_from_slice(&cam.eye);
            qdados[19] = tempo;
            qdados[20..23].copy_from_slice(&sun);
            qdados[23] = if goticulas { 1.0 } else { 0.0 };
            qdados[24] = densidade_nevoa;
            qdados[28..31].copy_from_slice(&right);
            qdados[32..35].copy_from_slice(&up);
            let qbytes: Vec<u8> = qdados.iter().flat_map(|f| f.to_le_bytes()).collect();
            r.queue.write_buffer(&self.queda_uniform, 0, &qbytes);
            if self.lamina_count > 0 {
                pass.set_pipeline(&self.lamina_pipe);
                pass.set_bind_group(0, &self.queda_bind, &[]);
                pass.set_vertex_buffer(0, self.lamina_vb.slice(..));
                pass.draw(0..self.lamina_count, 0..1);
            }
            if goticulas && self.goticula_count > 0 {
                pass.set_pipeline(&self.goticula_pipe);
                pass.set_bind_group(0, &self.queda_bind, &[]);
                pass.set_vertex_buffer(0, self.goticula_vb.slice(..));
                pass.draw(0..6, 0..self.goticula_count);
            }
        }
        r.queue.submit([enc.finish()]);
    }
}

/// Renderiza um quadro offscreen e devolve RGBA e chunks desenhados.
fn quadro(
    r: &mut Renderer,
    cam: &Camera,
    largura: u32,
    altura: u32,
    far: f32,
    agua: Option<&AguaIshtar>,
    tempo: f32,
    goticulas: bool,
    densidade_nevoa: f32,
) -> Result<(Vec<u8>, usize, usize), String> {
    quadro_ceu(r, cam, largura, altura, far, agua, None, None, None, None, tempo, goticulas, densidade_nevoa)
}

#[allow(clippy::too_many_arguments)]
fn quadro_ceu(
    r: &mut Renderer,
    cam: &Camera,
    largura: u32,
    altura: u32,
    far: f32,
    agua: Option<&AguaIshtar>,
    ceu: Option<&mut CeuIshtar>,
    arvores: Option<&ArvoresIshtar>,
    cidade: Option<&CidadeMarduk>,
    fundo: Option<&FundoMundo>,
    tempo: f32,
    goticulas: bool,
    densidade_nevoa: f32,
) -> Result<(Vec<u8>, usize, usize), String> {
    let fmt = wgpu::TextureFormat::Rgba8UnormSrgb;
    let alvo = r.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d {
            width: largura,
            height: altura,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: fmt,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let tview = alvo.create_view(&Default::default());
    let dview = make_depth(&r.device, largura, altura);
    let aspect = largura as f32 / altura as f32;
    r.prefetch(cam, aspect, far);
    r.render(&tview, &dview, cam, aspect, far);
    if let Some(fundo) = fundo {
        fundo.desenhar(r, &tview, &dview, cam, aspect, far, densidade_nevoa);
    }
    if let Some(arvores) = arvores {
        arvores.desenhar(r, &tview, &dview, cam, aspect, far, tempo, densidade_nevoa);
    }
    if let Some(cidade) = cidade {
        cidade.desenhar(r, &tview, &dview, cam, aspect, far, tempo, densidade_nevoa);
    }
    if let Some(ceu) = ceu {
        ceu.desenhar(r, &tview, &dview, cam, aspect);
    }
    if let Some(agua) = agua {
        agua.desenhar(r, &tview, &dview, cam, aspect, far, tempo, goticulas, densidade_nevoa);
    }
    let (desenhados, residentes) = r.stats();

    let bpr = (largura * 4).div_ceil(256) * 256;
    let buf = r.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("read"),
        size: (bpr * altura) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = r.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &alvo,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bpr),
                rows_per_image: Some(altura),
            },
        },
        wgpu::Extent3d {
            width: largura,
            height: altura,
            depth_or_array_layers: 1,
        },
    );
    r.queue.submit([enc.finish()]);
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    r.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| format!("poll da GPU: {e:?}"))?;
    let dados = slice
        .get_mapped_range()
        .map_err(|e| format!("leitura do quadro: {e:?}"))?
        .to_vec();
    let mut rgba = Vec::with_capacity((largura * altura * 4) as usize);
    for y in 0..altura as usize {
        let ini = y * bpr as usize;
        rgba.extend_from_slice(&dados[ini..ini + largura as usize * 4]);
    }
    Ok((rgba, desenhados, residentes))
}

fn gravar_png(rgba: Vec<u8>, largura: u32, altura: u32, caminho: &Path) -> Result<(), String> {
    let textura = ishtar::Textura {
        pedido: ishtar::Pedido::novo(ishtar::Tipo::Classificacao, 0, largura, altura),
        rgba,
        tempo_geracao: std::time::Duration::ZERO,
    };
    ishtar::escrever_png(&textura, caminho).map_err(|e| e.to_string())
}

fn diferenca_media(a: &[u8], b: &[u8]) -> f64 {
    let n = a.len().min(b.len());
    if n == 0 {
        return 0.0;
    }
    let soma: u64 = (0..n)
        .map(|k| (a[k] as i32 - b[k] as i32).unsigned_abs() as u64)
        .sum();
    soma as f64 / n as f64
}

/// Janela com LOD: todas as instancias ate `perto`, e na coroa
/// `perto..longe` so uma em cada `passo` (deterministico pelo indice
/// global) para cortar props e tufos distantes sem mexer no primeiro
/// plano.
pub fn props_janela_pub(
    props: &[PropInst],
    centro: [f32; 3],
    perto: f32,
    longe: f32,
    passo: usize,
) -> Vec<PropInst> {
    props_janela(props, centro, perto, longe, passo)
}

fn props_janela(
    props: &[PropInst],
    centro: [f32; 3],
    perto: f32,
    longe: f32,
    passo: usize,
) -> Vec<PropInst> {
    let passo = passo.max(1);
    let (r0, r1) = (perto * perto, longe * longe);
    props
        .iter()
        .enumerate()
        .filter_map(|(k, q)| {
            let dx = q.pos[0] - centro[0];
            let dz = q.pos[2] - centro[2];
            let d2 = dx * dx + dz * dz;
            if d2 <= r0 || (d2 <= r1 && k % passo == 0) {
                Some(*q)
            } else {
                None
            }
        })
        .collect()
}

/// Amostra deterministica do mundo inteiro para a visao geral, onde
/// cada arvore e subpixel e a floresta vira textura.
fn props_amostra(props: &[PropInst], passo: usize) -> Vec<PropInst> {
    props.iter().copied().step_by(passo.max(1)).collect()
}

/// Janela de props do modo voo: tudo ate `VOO_PERTO` metros e amostra
/// esparsa ate o raio de `longe_voo`. A distancia e medida no plano XZ.
const VOO_PERTO: f32 = 600.0;
const VOO_LONGE: f32 = 2500.0;
/// Alvo de instancias no anel distante do voo: o passo sai da densidade
/// do scatter e da area coberta, entao o custo nao depende da altura
/// nem do tamanho do mundo.
const VOO_ALVO: f32 = 10_000.0;

/// Raio da janela de voo conforme a altura do olho acima do chao: no
/// chao e o mesmo do walking; alto o bastante para enxergar o mundo da
/// visao geral, mas nao mais que `world_size * 1.5`.
fn longe_voo(altura: f32, world_size: f32) -> f32 {
    (altura.max(0.0) * 14.0).clamp(VOO_LONGE, world_size * 1.5)
}

/// Passo deterministico do anel distante do voo: estima quantos props
/// caem no disco de raio `longe` pela densidade media do scatter e
/// amostra 1 em cada `passo` para ficar perto de `VOO_ALVO`.
fn passo_voo(longe: f32, world_size: f32, total: usize) -> usize {
    let area = (world_size * world_size).max(1.0);
    let fracao = (std::f32::consts::PI * longe * longe / area).min(1.0);
    let no_disco = total as f32 * fracao;
    ((no_disco / VOO_ALVO).round() as usize).clamp(4, 1024)
}

/// `eet shot3d`: tres quadros 960x540 com Ishtar dentro do render dela
/// e arvores do scatter dela, mais a diferenca media de cor contra o
/// mesmo quadro sem Ishtar, cor original do `.bin` e ceu procedural
/// dela, na camera da visao geral.
pub fn shot3d(op: &Opcoes3d) -> Result<Vec<PathBuf>, String> {
    let (servidor, prep) = preparar(op)?;
    shot3d_preparado(op, servidor, prep)
}

/// `shot3d` sobre uma regiao extraida em streaming de mundo grande.
pub fn shot3d_de_mundo(op: &Opcoes3d, mundo: crate::Mundo) -> Result<Vec<PathBuf>, String> {
    let (servidor, prep) = preparar_de_mundo(mundo, op)?;
    shot3d_preparado(op, servidor, prep)
}

fn shot3d_preparado(op: &Opcoes3d, servidor: Servidor, prep: Preparado) -> Result<Vec<PathBuf>, String> {
    let inicio = Instant::now();
    std::fs::create_dir_all(&op.saida).map_err(|e| e.to_string())?;
    let (largura, altura) = (960u32, 540u32);
    let view = if op.view > 0.0 {
        op.view
    } else if prep.mundo_total_m > prep.mundo_ishtar.world + 1.0 {
        prep.mundo_total_m * 1.2
    } else {
        0.0
    };
    let far = far_efetivo(view, prep.mundo_total_m, prep.mundo_ishtar.world);
    let densidade_nevoa = densidade_nevoa_vista(view, prep.mundo_ishtar.world);

    let (cam_arvores, na_moita, centro_moita) = camera_arvores(&servidor);
    println!(
        "moita mais densa do scatter dela: {na_moita} arvores em 250x250 m em torno de ({:.0}, {:.0}, {:.0})",
        centro_moita[0], centro_moita[1], centro_moita[2]
    );
    let cam_geral = camera_visao_geral(&prep.mundo_ishtar);
    let cam_andando = camera_andando(&prep.mundo_ishtar);
    // instancias por quadro: amostra do mundo inteiro na visao geral,
    // janela ao redor da camera andando e perto da moita
    let cameras: [(&str, Camera, Vec<PropInst>); 3] = [
        ("3d-ishtar-visao-geral", cam_geral, props_amostra(&prep.props, 48)),
        (
            "3d-ishtar-andando",
            cam_andando,
            props_janela(&prep.props, cam_andando.eye, 600.0, 1500.0, 2),
        ),
        (
            "3d-ishtar-arvores",
            cam_arvores,
            props_janela(&prep.props, centro_moita, 400.0, 900.0, 2),
        ),
    ];

    // quadro sem Ishtar primeiro, sem ENKI_SKY: cor do .bin e ceu dela
    std::env::remove_var("ENKI_SKY");
    let mut sem = init_gpu(wgpu::TextureFormat::Rgba8UnormSrgb, None)?;
    sem.set_world(prep.mundo_original.clone(), op.mesh, view);
    sem.set_props(&cameras[0].2);
    let (rgba_sem, chunks_sem, _) = quadro(&mut sem, &cameras[0].1, largura, altura, far, None, op.tempo_animacao, false, densidade_nevoa)?;
    println!("sem Ishtar, visao geral: {chunks_sem} chunks desenhados");
    drop(sem);

    // com Ishtar: ENKI_SKY apontado antes do Renderer::new
    std::env::set_var("ENKI_SKY", &prep.ceu_png);
    let mut r = init_gpu(wgpu::TextureFormat::Rgba8UnormSrgb, None)?;
    r.set_world(prep.mundo_ishtar.clone(), op.mesh, view);
    let agua = AguaIshtar::novo(&r, wgpu::TextureFormat::Rgba8UnormSrgb, &prep, op.mesh, op.vento_dir, op.vento_forca, op.altura_onda);
    let mut ceu_pass = CeuIshtar::novo(&r, wgpu::TextureFormat::Rgba8UnormSrgb, &prep.ceu_textura);
    let mut arvores_pass = ArvoresIshtar::novo(&r, wgpu::TextureFormat::Rgba8UnormSrgb, &prep);
    let cidade_pass = CidadeMarduk::novo(&r, wgpu::TextureFormat::Rgba8UnormSrgb, &prep);
    let fundo_pass = FundoMundo::novo(&r, wgpu::TextureFormat::Rgba8UnormSrgb, &prep);

    let mut caminhos = Vec::new();
    for (nome, cam, props_quadro) in &cameras {
        r.set_props(&props_sem_arvores(props_quadro));
        let t_arv = arvores_pass.definir_janela(&r, props_quadro, cam.eye);
        println!(
            "arvores Ishtar {}: {} na janela, {} arvores do modelo dela, {} tufos de folha, instancias {:.1} ms",
            nome, arvores_pass.arvores_janela, arvores_pass.troncos, arvores_pass.copas, t_arv
        );
        let t = Instant::now();
        let (rgba, desenhados, residentes) = quadro_ceu(&mut r, cam, largura, altura, far, Some(&agua), Some(&mut ceu_pass), Some(&arvores_pass), cidade_pass.as_ref(), fundo_pass.as_ref(), op.tempo_animacao, op.goticulas, densidade_nevoa)?;
        let caminho = op.saida.join(format!("{nome}.png"));
        if *nome == "3d-ishtar-visao-geral" {
            println!(
                "diferenca media de cor com Ishtar contra sem, mesma camera: {:.2} por canal (0 a 255)",
                diferenca_media(&rgba, &rgba_sem)
            );
        }
        gravar_png(rgba, largura, altura, &caminho)?;
        println!(
            "{} {}x{} olho ({:.0}, {:.0}, {:.0}) {} instancias de props no quadro, {} chunks desenhados, {} na GPU, {:.1} ms -> {}",
            nome,
            largura,
            altura,
            cam.eye[0],
            cam.eye[1],
            cam.eye[2],
            props_quadro.len(),
            desenhados,
            residentes,
            t.elapsed().as_secs_f64() * 1000.0,
            caminho.display()
        );
        caminhos.push(caminho);
    }
    // Cidade do Marduk de perto, quando pedida: camera perto
    // da capital, primeiro assentamento, olhando para ela,
    // props da janela ao redor. Quadro proprio para conferir
    // a cidade sobre o mundo dela sem depender da visao geral
    // nem cair no vazio entre assentamentos.
    if let Some(cidade) = &cidade_pass {
        let inicial = prep
            .cidade_assentamentos
            .get(op.assentamento_inicial)
            .or_else(|| prep.cidade_assentamentos.first());
        let (centro, cam_cidade) = match inicial {
            Some(capital) => {
                let local = assentamento_local(capital, prep.origem_m);
                (
                    [
                        local.centro_x as f32,
                        local.cota_base_m as f32,
                        local.centro_z as f32,
                    ],
                    camera_assentamento(&local, &prep.mundo_ishtar),
                )
            }
            None => {
                let centro = cidade.centro();
                (
                    centro,
                    camera_para(
                        [centro[0] - 185.0, centro[1] + 95.0, centro[2] - 185.0],
                        [centro[0], centro[1] + 4.0, centro[2]],
                    ),
                )
            }
        };
        let props_cidade = props_janela(&prep.props, centro, 500.0, 1200.0, 2);
        r.set_props(&props_sem_arvores(&props_cidade));
        arvores_pass.definir_janela(&r, &props_cidade, cam_cidade.eye);
        let t = Instant::now();
        let (rgba, desenhados, residentes) = quadro_ceu(&mut r, &cam_cidade, largura, altura, far, Some(&agua), Some(&mut ceu_pass), Some(&arvores_pass), Some(cidade), fundo_pass.as_ref(), op.tempo_animacao, op.goticulas, densidade_nevoa)?;
        let caminho = op.saida.join("3d-marduk-cidade.png");
        gravar_png(rgba, largura, altura, &caminho)?;
        println!(
            "cidade Marduk de perto {}x{} olho ({:.0}, {:.0}, {:.0}) centro ({:.0}, {:.0}, {:.0}) LOD0 {} triangulos, {} instancias de props, {} chunks desenhados, {} na GPU, {:.1} ms -> {}",
            largura, altura, cam_cidade.eye[0], cam_cidade.eye[1], cam_cidade.eye[2],
            centro[0], centro[1], centro[2], cidade.triangulos_lod0,
            props_cidade.len(), desenhados, residentes,
            t.elapsed().as_secs_f64() * 1000.0, caminho.display()
        );
        caminhos.push(caminho);
    }
    // Olhando para cima: pitch alto, onde o ceu dela deformava.
    {
        let mut cam_cima = cam_andando;
        cam_cima.pitch = 1.30;
        r.set_props(&props_sem_arvores(&cameras[1].2));
        arvores_pass.definir_janela(&r, &cameras[1].2, cam_cima.eye);
        let t = Instant::now();
        let (rgba, _, _) = quadro_ceu(&mut r, &cam_cima, largura, altura, far, Some(&agua), Some(&mut ceu_pass), Some(&arvores_pass), cidade_pass.as_ref(), fundo_pass.as_ref(), op.tempo_animacao, op.goticulas, densidade_nevoa)?;
        let caminho = op.saida.join("3d-ishtar-olhando-cima.png");
        gravar_png(rgba, largura, altura, &caminho)?;
        println!(
            "olhando para cima pitch 1.30 rad, passe de ceu proprio, {:.1} ms -> {}",
            t.elapsed().as_secs_f64() * 1000.0,
            caminho.display()
        );
        caminhos.push(caminho);
    }
    if op.sequencia > 0 {
        r.set_props(&props_sem_arvores(&cameras[2].2));
        arvores_pass.definir_janela(&r, &cameras[2].2, cameras[2].1.eye);
        let mut anterior: Option<Vec<u8>> = None;
        for passo in 0..=op.sequencia {
            let tempo = op.tempo_animacao + passo as f32 * 0.5;
            let t = Instant::now();
            let (rgba, _, _) = quadro(&mut r, &cameras[2].1, largura, altura, far, Some(&agua), tempo, op.goticulas, densidade_nevoa)?;
            let dif = anterior.as_ref().map(|a| diferenca_media(&rgba, a)).unwrap_or(0.0);
            let caminho = op.saida.join(format!("agua-tempo-{passo}.png"));
            gravar_png(rgba.clone(), largura, altura, &caminho)?;
            println!(
                "sequencia agua t {:.1} s diferenca do quadro anterior {:.3} por canal, {:.1} ms -> {}",
                tempo, dif, t.elapsed().as_secs_f64() * 1000.0, caminho.display()
            );
            anterior = Some(rgba);
            caminhos.push(caminho);
        }
    }
    println!(
        "shot3d inteiro em {:.1} ms, props {} no scatter completo dela, arvores {}",
        inicio.elapsed().as_secs_f64() * 1000.0,
        prep.props.len(),
        servidor.total_arvores()
    );
    Ok(caminhos)
}

// ---------------------------------------------------------------- janela

/// Janela do `jogar3d`: laco do EET espelhando os controles dela,
/// WASD, Shift corre, Espaco pula andando e sobe voando, Ctrl agacha
/// andando e desce voando, F alterna andar e voar, roda muda a
/// velocidade, clique captura o mouse, Esc libera ou sai. Gravidade,
/// pulo, colisao com subida limitada e agua que freia e nada, contas
/// iguais as do app dela. O desenho e o `Renderer` dela, com a cor e
/// o ceu da Ishtar e os props do scatter dela ja dentro.
/// Regiao detalhada nova pronta para troca atomica: servidor
/// vivo para o relogio, preparo completo e centro pedido.
struct RegiaoPreparada {
    servidor: Servidor,
    prep: Preparado,
    centro_celulas: (i64, i64),
    geracao_ms: f64,
}

struct Jogo {
    mundo: Arc<World>,
    /// Mascara real da regiao atual, sem o preenchimento que
    /// o mundo entregue ao render recebe fora dela.
    mascara_mundo: Arc<Vec<u8>>,
    /// Nivel da superficie da Ishtar na grade do mundo, para nadar.
    superficie_nivel: Vec<f32>,
    /// Texturas da agua da Ishtar e sol, para o passe de superficie.
    textura_agua: ishtar::Textura,
    textura_normal: ishtar::Textura,
    superficie_profundidade: Vec<f32>,
    fluxo_vx: Vec<f32>,
    fluxo_vy: Vec<f32>,
    sombra_vis: Vec<f32>,
    sol: (f32, f32),
    sois: Vec<SolAtual>,
    sombras_sois: Vec<Vec<f32>>,
    ceu_textura: ishtar::Textura,
    ceu_gpu: Option<CeuIshtar>,
    /// Trabalhador permanente do relogio: o servidor mora nele
    /// e a janela manda dt simulado em lote, recebendo trocas
    /// atomicas de ceu, sois e terreno. O relogio nao congela
    /// esperando geracao, bug das nuvens paradas no 3D.
    relogio_tx: Option<Sender<ComandoRelogio3d>>,
    relogio_rx: Option<Receiver<AtualizacaoRelogio3d>>,
    relogio_velocidade: f64,
    relogio_pausado: bool,
    hora_simulada: f32,
    tempo_simulado_s: f64,
    tempo_atm_atual: Option<ishtar::TempoAtmosferico>,
    astronomia_atual: Option<ishtar::Astronomia>,
    /// Streaming continuo da regiao detalhada: mundo aberto,
    /// lado em celulas e preparo da regiao seguinte em
    /// segundo plano. A troca e atomica no quadro, com o
    /// olho global preservado e convertido para a origem
    /// nova. Sem isso a caminhada chegava na borda fixa da
    /// regiao e a parte escura virava fora do mundo.
    streaming: Option<Arc<crate::streaming::MundoStream>>,
    regiao_lado: usize,
    regiao_pendente: Option<Receiver<Result<RegiaoPreparada, String>>>,
    regiao_pedida_centro: Option<(i64, i64)>,
    regiao_falha: Option<((i64, i64), Instant)>,
    regiao_ultima_troca: Instant,
    aviso_margem_regiao: bool,
    /// dt real acumulado entre envios ao trabalhador, em lote
    /// a cada 50 ms para nao encher o canal quadro a quadro.
    dt_real_acumulado_s: f64,
    /// Terreno novo esperando a troca limitada a uma por
    /// segundo real, para nao reconstruir chunk sem parar.
    terreno_pendente: Option<Arc<World>>,
    ultima_troca_terreno: Instant,
    relogio_morto: std::cell::Cell<bool>,
    agua_gpu: Option<AguaIshtar>,
    arvores_gpu: Option<ArvoresIshtar>,
    cidade: Option<Arc<crate::marduk::PacoteCidade>>,
    cidade_deslocamento: [f32; 3],
    /// Colisao da cidade em grade espacial, coordenadas da
    /// malha: a troca de regiao so muda o deslocamento,
    /// o indice nao e reconstruido no streaming.
    cidade_colisao: Arc<crate::marduk::ColisaoCidade>,
    cidade_gpu: Option<CidadeMarduk>,
    fundo_gpu: Option<FundoMundo>,
    /// Assentamentos no mundo, capital primeiro, e o atual
    /// do teleporte. Titulo da janela e log mostram o nome,
    /// sem HUD novo.
    assentamentos: Vec<crate::marduk::Assentamento>,
    assentamento_atual: Option<usize>,
    /// Origem da janela no mundo inteiro, lado total e
    /// amostra dele para o minimapa. Cena em local, HUD em
    /// global.
    origem_m: [f32; 2],
    mundo_total_m: f32,
    minimapa_mundo: Arc<World>,
    /// Opcoes para reiniciar centrado num assentamento fora
    /// da janela carregada, recarregando o terreno dele.
    op_reinicio: Opcoes3d,
    sair_apos_reinicio: bool,
    /// Minimapa superior esquerdo e bussola compacta
    /// inferior, modulo proprio em alta densidade.
    minimapa_gpu: Option<crate::minimapa::MinimapaGpu>,
    minimapa_rgba: Vec<u8>,
    bussola_rgba: Vec<u8>,
    minimapa_ultima: Option<Instant>,
    /// Chave quantizada do ultimo raster do HUD: olho,
    /// rumo e assentamento. Parado nao rasteriza de novo.
    minimapa_chave: Option<(i64, i64, i64, Option<usize>)>,
    cursor: (f64, f64),
    semente: i64,
    animacao: bool,
    velocidade_tempo: f32,
    goticulas: bool,
    vento_dir: f32,
    vento_forca: f32,
    altura_onda: f32,
    tempo_agua: f32,
    quedas: Vec<ishtar::Queda>,
    /// Scatter completo dela convertido; o quadro recebe a janela.
    props: Vec<PropInst>,
    props_centro: Option<(f32, f32)>,
    props_passo: usize,
    mesh: usize,
    gpu: Option<Renderer>,
    window: Option<Arc<Window>>,
    surface: Option<wgpu::Surface<'static>>,
    config: Option<wgpu::SurfaceConfiguration>,
    depth: Option<wgpu::TextureView>,
    cam: Camera,
    keys: HashSet<KeyCode>,
    last: Instant,
    grabbed: bool,
    world_size: f32,
    walking: bool,
    vy: f32,
    grounded: bool,
    walk_speed: f32,
    speed_mult: f32,
    walk_view: f32,
    fly_view: f32,
    win: (u32, u32),
}

impl Jogo {
    /// Raio e passo da janela de voo para a posicao atual do olho.
    fn voo_passo(&self) -> (f32, usize) {
        let chao = self.mundo.ground_at(self.cam.eye[0], self.cam.eye[2]);
        let altura = (self.cam.eye[1] - chao).max(0.0);
        let longe = longe_voo(altura, self.mundo.world);
        (longe, passo_voo(longe, self.mundo.world, self.props.len()))
    }

    fn olho_global_m(&self) -> [f32; 2] {
        [
            self.cam.eye[0] + self.origem_m[0],
            self.cam.eye[2] + self.origem_m[1],
        ]
    }

    fn dentro_regiao_detalhada(&self, x: f32, z: f32) -> bool {
        x >= 0.0 && x <= self.world_size && z >= 0.0 && z <= self.world_size
    }

    /// Chao de colisao em coordenada local da regiao. Dentro
    /// dela e o terreno detalhado. Fora, so acontece ao
    /// alternar para caminhada depois de voar para longe ou
    /// enquanto a regiao nova prepara: usa a amostra do
    /// mundo inteiro em coordenada global como aproximacao
    /// temporaria, nunca a borda presa do detalhe.
    fn chao_at(&self, x: f32, z: f32) -> f32 {
        if self.dentro_regiao_detalhada(x, z)
            || self.mundo_total_m <= self.world_size + 1.0
        {
            self.mundo.ground_at(x, z)
        } else {
            self.minimapa_mundo
                .ground_at(x + self.origem_m[0], z + self.origem_m[1])
        }
    }

    /// Chao de caminhada: terreno ou piso da cidade ate um
    /// degrau acima dos pes, tabuleiro de ponte, rua,
    /// plataforma, piso interior e topo de muralha. Sem
    /// cidade e o terreno de sempre.
    fn chao_caminhada_at(&self, x: f32, z: f32, pes_y: f32) -> f32 {
        self.cidade_colisao.chao_em(
            x,
            z,
            pes_y,
            self.cidade_deslocamento,
            &|x, z| self.chao_at(x, z),
        )
    }

    /// Nivel da agua da Ishtar em coordenada local, bilinear.
    /// Fora da regiao detalhada nao inventa lago da borda:
    /// mar aberto no nivel do mar e terra seca no chao.
    fn nivel_agua_at(&self, x: f32, z: f32) -> f32 {
        if !self.dentro_regiao_detalhada(x, z)
            && self.mundo_total_m > self.world_size + 1.0
        {
            let chao = self.chao_at(x, z);
            return if chao < self.mundo.sea {
                self.mundo.sea
            } else {
                chao
            };
        }
        let n = self.mundo.n;
        let cs = self.mundo.cell_size();
        let max = (n - 1) as f32;
        let fx = (x / cs).clamp(0.0, max);
        let fz = (z / cs).clamp(0.0, max);
        let (i0, j0) = (fx.floor() as usize, fz.floor() as usize);
        let (i1, j1) = ((i0 + 1).min(n - 1), (j0 + 1).min(n - 1));
        let (u, v) = (fx - i0 as f32, fz - j0 as f32);
        let a = self.superficie_nivel[j0 * n + i0] * (1.0 - u)
            + self.superficie_nivel[j0 * n + i1] * u;
        let b = self.superficie_nivel[j1 * n + i0] * (1.0 - u)
            + self.superficie_nivel[j1 * n + i1] * u;
        a * (1.0 - v) + b * v
    }

    fn current_view(&self) -> f32 {
        if self.walking {
            self.walk_view
        } else {
            self.fly_view
        }
    }

    /// Janela de props do quadro: sempre um raio ao redor do olho,
    /// atualizada quando a camera se afasta ou muda de altura. Voando,
    /// o anel distante e amostrado conforme a altura acima do chao.
    fn refresh_props(&mut self) {
        let (lista, passo) = if self.walking {
            self.props_centro = Some((self.cam.eye[0], self.cam.eye[2]));
            (props_janela(&self.props, self.cam.eye, 700.0, 2500.0, 3), 3)
        } else {
            let (longe, passo) = self.voo_passo();
            self.props_centro = Some((self.cam.eye[0], self.cam.eye[2]));
            (
                props_janela(&self.props, self.cam.eye, VOO_PERTO, longe, passo),
                passo,
            )
        };
        self.props_passo = passo;
        let olho = self.cam.eye;
        if let Some(g) = self.gpu.as_mut() {
            g.set_props(&props_sem_arvores(&lista));
            let mut arvores_log = String::new();
            if let Some(arvores) = self.arvores_gpu.as_mut() {
                let t = arvores.definir_janela(g, &lista, olho);
                arvores_log = format!(
                    ", arvores Ishtar {} arvores do modelo dela {} tufos, triangulos {} de {} sem LOD, em {:.1} ms",
                    arvores.troncos, arvores.copas, arvores.triangulos_quadro,
                    arvores.triangulos_sem_lod, t
                );
            }
            eprintln!(
                "[props] {} instancias no quadro (passo {}), de {} no scatter dela{}",
                lista.len(),
                passo,
                self.props.len(),
                arvores_log
            );
        }
    }

    /// Manda dt simulado ao trabalhador do relogio, com a
    /// velocidade e a pausa atuais. Canal morto avisa uma vez.
    fn enviar_relogio(&self, dt_simulado_s: f64, forcar: bool) {
        let Some(tx) = &self.relogio_tx else { return };
        let comando = ComandoRelogio3d::Avancar {
            dt_simulado_s,
            velocidade: self.relogio_velocidade,
            pausado: self.relogio_pausado,
            forcar,
        };
        if tx.send(comando).is_err() && !self.relogio_morto.get() {
            self.relogio_morto.set(true);
            eprintln!("[simulador] trabalhador do relogio morreu, ceu parado no ultimo panorama");
        }
    }

    /// Titulo da janela com o assentamento atual, o HUD de
    /// texto que ja existe sem inventar painel novo.
    fn titulo_assentamento(&self, indice: usize) -> String {
        match self.assentamentos.get(indice) {
            Some(a) => format!(
                "EET: {} ({}) centro ({:.0}, {:.0}), tecla T proximo assentamento",
                a.nome, a.tipo, a.centro_x, a.centro_z
            ),
            None => "EET: mundo do Enki com Ishtar e arvores".to_string(),
        }
    }

    /// Teleporte para perto do assentamento, olhando para o
    /// centro dele em altura segura. Nome e coordenadas no
    /// log e no titulo da janela.
    fn teleportar_assentamento(&mut self, indice: usize) {
        let Some(a) = self.assentamentos.get(indice).cloned() else {
            return;
        };
        let local = assentamento_local(&a, self.origem_m);
        // Fora da janela de terreno carregada nao ha chao em
        // baixo: reinicia o processo centrado no assentamento
        // em vez de teleportar para ilha flutuando.
        if self.op_reinicio.bin.is_some()
            && !grupo_na_janela(
                [local.centro_x as f32, 0.0, local.centro_z as f32],
                0.0,
                self.world_size,
            )
        {
            if self.reiniciar_no_assentamento(indice, &a) {
                self.sair_apos_reinicio = true;
                return;
            }
        }
        self.cam = camera_assentamento(&local, &self.mundo);
        self.assentamento_atual = Some(indice);
        self.vy = 0.0;
        self.grounded = false;
        self.props_centro = None;
        eprintln!(
            "[cidade Marduk] assentamento {}/{} {} ({}) centro ({:.0}, {:.0}) cota {:.1} m raio {:.0} m, camera em ({:.0}, {:.0}, {:.0}), tecla T proximo, teclas 1..9 direto",
            indice + 1,
            self.assentamentos.len(),
            a.nome,
            a.tipo,
            a.centro_x,
            a.centro_z,
            a.cota_base_m,
            a.raio_m,
            self.cam.eye[0],
            self.cam.eye[1],
            self.cam.eye[2]
        );
        if let Some(win) = self.window.as_ref() {
            win.set_title(&self.titulo_assentamento(indice));
        }
    }

    /// Reinicia o jogar3d centrado no assentamento global,
    /// mesma cidade e mesmo mundo, para a regiao de terreno
    /// dele entrar carregada. Devolve se o processo novo
    /// subiu.
    fn reiniciar_no_assentamento(
        &self,
        indice: usize,
        a: &crate::marduk::Assentamento,
    ) -> bool {
        let (Some(bin), Some(cidade)) =
            (self.op_reinicio.bin.as_ref(), self.op_reinicio.cidade.as_ref())
        else {
            return false;
        };
        let exe = match std::env::current_exe() {
            Ok(e) => e,
            Err(_) => return false,
        };
        // Reusa os argumentos originais para nao perder
        // tempo atmosferico, astronomia, nucleos nem sets:
        // so centro, assentamento e hora sao trocados.
        let _ = (bin, cidade);
        let mut cmd = std::process::Command::new(exe);
        let originais: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let mut i = 0;
        while i < originais.len() {
            let arg = originais[i].to_string_lossy();
            if matches!(
                arg.as_ref(),
                "--centro-x-m" | "--centro-z-m" | "--assentamento" | "--hora"
                    | "--centro-i" | "--centro-j"
            ) {
                i += 2;
                continue;
            }
            cmd.arg(&originais[i]);
            i += 1;
        }
        if originais.first().map(|a| a.to_string_lossy() != "jogar3d").unwrap_or(true) {
            return false;
        }
        cmd.arg("--centro-x-m").arg(format!("{:.1}", a.centro_x))
            .arg("--centro-z-m").arg(format!("{:.1}", a.centro_z))
            .arg("--assentamento").arg(format!("{}", indice + 1))
            .arg("--hora").arg(format!("{}", self.hora_simulada));
        match cmd.spawn() {
            Ok(_) => {
                eprintln!(
                    "[cidade Marduk] {} fora da janela carregada: recarregando regiao centrada em ({:.0}, {:.0})",
                    a.nome, a.centro_x, a.centro_z
                );
                true
            }
            Err(e) => {
                eprintln!("[cidade Marduk] nao consegui recarregar regiao: {e}");
                false
            }
        }
    }

    fn toggle_walk(&mut self) {
        self.walking = !self.walking;
        self.vy = 0.0;
        self.grounded = false;
        let view = self.current_view();
        if let Some(g) = self.gpu.as_mut() {
            g.set_view(view);
        }
        self.refresh_props();
        eprintln!(
            "[modo] {}",
            if self.walking {
                "andando (F para voar)"
            } else {
                "voando (F para andar)"
            }
        );
    }

    /// Preparado minimo para recriar os passes GPU depois de
    /// uma troca de regiao, com o estado vivo da janela.
    fn preparado_passes(&self) -> Preparado {
        Preparado {
            mundo_ishtar: self.mundo.clone(),
            mundo_original: self.mundo.clone(),
            mascara_mundo: self.mascara_mundo.clone(),
            props: Vec::new(),
            ceu_png: PathBuf::new(),
            superficie_nivel: self.superficie_nivel.clone(),
            superficie_profundidade: self.superficie_profundidade.clone(),
            fluxo_vx: self.fluxo_vx.clone(),
            fluxo_vy: self.fluxo_vy.clone(),
            sombra_vis: self.sombra_vis.clone(),
            sois: self.sois.clone(),
            sombras_sois: self.sombras_sois.clone(),
            ceu_textura: self.ceu_textura.clone(),
            textura_agua: self.textura_agua.clone(),
            textura_normal: self.textura_normal.clone(),
            sol: self.sol,
            quedas: self.quedas.clone(),
            semente: self.semente,
            cidade: self.cidade.clone(),
            cidade_deslocamento: self.cidade_deslocamento,
            cidade_assentamentos: self.assentamentos.clone(),
            origem_m: self.origem_m,
            mundo_total_m: self.mundo_total_m,
            minimapa_mundo: self.minimapa_mundo.clone(),
        }
    }

    /// Pede a regiao detalhada seguinte em segundo plano
    /// quando o olho entra na margem da atual. O centro
    /// desejado leva a velocidade em conta, com antecipacao
    /// curta e teto de um quarto da regiao, para voo rapido
    /// nao pedir regiao ja vencida.
    fn talvez_pedir_regiao(&mut self, velocidade_xz: [f32; 2]) {
        if self.regiao_pendente.is_some() {
            return;
        }
        let Some(stream) = self.streaming.clone() else {
            return;
        };
        let celula_m = stream.cab.celula_m();
        let olho = self.olho_global_m();
        let antecipacao_s = if self.walking { 2.0 } else { 3.0 };
        let teto = self.world_size * 0.25;
        let previsto = [
            olho[0] + (velocidade_xz[0] * antecipacao_s).clamp(-teto, teto),
            olho[1] + (velocidade_xz[1] * antecipacao_s).clamp(-teto, teto),
        ];
        let Some(centro) = centro_regiao_seguinte(
            previsto,
            self.origem_m,
            self.regiao_lado,
            celula_m,
            stream.cab.n,
        ) else {
            return;
        };
        if let Some((falha_centro, quando)) = self.regiao_falha {
            if falha_centro == centro && quando.elapsed() < Duration::from_secs(10) {
                return;
            }
        }
        let mut op = self.op_reinicio.clone();
        op.hora = self.hora_simulada;
        op.tempo_simulado_s = self.tempo_simulado_s;
        op.tempo_atm = self.tempo_atm_atual.or(op.tempo_atm);
        op.astronomia = self.astronomia_atual.or(op.astronomia);
        op.relogio_velocidade = self.relogio_velocidade;
        op.relogio_pausado = self.relogio_pausado;
        op.walk = self.walking;
        op.assentamento_inicial = self.assentamento_atual.unwrap_or(0);
        op.preparo_regiao_rapido = true;
        op.cidade_pacote = self.cidade.clone();
        op.textura_agua_reuso = Some(self.textura_agua.clone());
        op.textura_normal_reuso = Some(self.textura_normal.clone());
        op.minimapa_mundo = Some(self.minimapa_mundo.clone());
        let lado = self.regiao_lado;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let inicio = Instant::now();
            let resultado = stream
                .extrair_mundo(centro.0, centro.1, lado)
                .and_then(|mundo| preparar_de_mundo(mundo, &op))
                .map(|(servidor, prep)| RegiaoPreparada {
                    servidor,
                    prep,
                    centro_celulas: centro,
                    geracao_ms: inicio.elapsed().as_secs_f64() * 1000.0,
                });
            let _ = tx.send(resultado);
        });
        self.regiao_pendente = Some(rx);
        self.regiao_pedida_centro = Some(centro);
        eprintln!(
            "[streaming] olho global ({:.0}, {:.0}) entrou na margem da regiao detalhada: preparando regiao centrada em celulas ({}, {}) em segundo plano",
            olho[0], olho[1], centro.0, centro.1
        );
    }

    /// Colhe a regiao preparada e troca atomicamente. Olho
    /// global, rumo, modo, velocidade, relogio, ceu e agua
    /// animada ficam; origem, terreno, scatter, superficie,
    /// cidade convertida e fundo passam para a regiao nova.
    fn colher_regiao(&mut self) {
        let Some(rx) = self.regiao_pendente.as_ref() else {
            return;
        };
        let resultado = match rx.try_recv() {
            Ok(resultado) => resultado,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                let centro = self.regiao_pedida_centro.take();
                self.regiao_pendente = None;
                if let Some(centro) = centro {
                    self.regiao_falha = Some((centro, Instant::now()));
                }
                eprintln!("[streaming] trabalhador da regiao morreu sem entregar, tentando de novo em 10 s");
                return;
            }
        };
        self.regiao_pendente = None;
        let centro_pedido = self.regiao_pedida_centro.take();
        let preparada = match resultado {
            Ok(preparada) => preparada,
            Err(erro) => {
                if let Some(centro) = centro_pedido {
                    self.regiao_falha = Some((centro, Instant::now()));
                }
                eprintln!("[streaming] preparo da regiao seguinte falhou: {erro}");
                return;
            }
        };
        let olho_global = self.olho_global_m();
        let nova_origem = preparada.prep.origem_m;
        let novo_lado_m = preparada.prep.mundo_ishtar.world;
        let local_novo = [
            olho_global[0] - nova_origem[0],
            olho_global[1] - nova_origem[1],
        ];
        if local_novo[0] < 0.0
            || local_novo[0] > novo_lado_m
            || local_novo[1] < 0.0
            || local_novo[1] > novo_lado_m
        {
            self.regiao_falha = Some((centro_pedido.unwrap_or((0, 0)), Instant::now()));
            eprintln!(
                "[streaming] regiao preparada descartada: olho global ({:.0}, {:.0}) ja saiu dela durante o preparo, cooldown antes de pedir outra",
                olho_global[0], olho_global[1]
            );
            return;
        }

        let RegiaoPreparada {
            servidor,
            prep,
            centro_celulas,
            geracao_ms,
        } = preparada;
        let cidade_generica = self
            .cidade
            .as_ref()
            .map(|pacote| !pacote.coordenadas_mundo_enki())
            .unwrap_or(false);
        let deslocamento_anterior = self.cidade_deslocamento;
        let origem_anterior = self.origem_m;
        let assentamentos_anteriores = self.assentamentos.clone();

        if let Some(tx) = self.relogio_tx.take() {
            let _ = tx.send(ComandoRelogio3d::Encerrar);
        }
        self.relogio_rx = None;
        self.terreno_pendente = None;

        self.mundo = prep.mundo_ishtar.clone();
        self.mascara_mundo = prep.mascara_mundo.clone();
        self.superficie_nivel = prep.superficie_nivel;
        self.superficie_profundidade = prep.superficie_profundidade;
        self.fluxo_vx = prep.fluxo_vx;
        self.fluxo_vy = prep.fluxo_vy;
        self.sombra_vis = prep.sombra_vis;
        self.sois = prep.sois;
        self.sombras_sois = prep.sombras_sois;
        self.sol = prep.sol;
        self.quedas = prep.quedas;
        self.props = prep.props;
        self.props_centro = None;
        self.cidade = prep.cidade;
        self.cidade_deslocamento = if cidade_generica {
            // Cidade generica fica no mesmo lugar global:
            // deslocamento local compensa a origem nova.
            [
                deslocamento_anterior[0] + origem_anterior[0] - prep.origem_m[0],
                deslocamento_anterior[1],
                deslocamento_anterior[2] + origem_anterior[1] - prep.origem_m[1],
            ]
        } else {
            prep.cidade_deslocamento
        };
        self.assentamentos = if cidade_generica {
            assentamentos_anteriores
        } else {
            prep.cidade_assentamentos
        };
        if self.cidade.is_some() && self.cidade_colisao.total_malha == 0 {
            if let Some(pacote) = &self.cidade {
                self.cidade_colisao =
                    Arc::new(crate::marduk::ColisaoCidade::de_cidade(&pacote.lod0));
            }
        }
        self.origem_m = prep.origem_m;
        self.mundo_total_m = prep.mundo_total_m;
        self.world_size = prep.mundo_ishtar.world;
        self.cam.eye[0] = local_novo[0];
        self.cam.eye[2] = local_novo[1];
        self.aviso_margem_regiao = false;
        self.regiao_ultima_troca = Instant::now();

        if self.walking {
            // Chao com piso da cidade: trocar de regiao em
            // cima da ponte nao derruba o player no rio.
            let chao = self.chao_caminhada_at(
                self.cam.eye[0],
                self.cam.eye[2],
                self.cam.eye[1] - EYE_H,
            );
            let nivel = self.nivel_agua_at(self.cam.eye[0], self.cam.eye[2]);
            let alvo = if nivel > chao + 1.2 {
                nivel + 0.35
            } else {
                chao + EYE_H
            };
            if self.grounded || self.cam.eye[1] < alvo {
                self.cam.eye[1] = alvo;
                self.vy = 0.0;
                self.grounded = true;
            }
        }

        let (tx, rx) = iniciar_relogio_3d(servidor);
        self.relogio_tx = Some(tx);
        self.relogio_rx = Some(rx);
        self.relogio_morto.set(false);

        if let Some(mut renderer) = self.gpu.take() {
            let formato = self
                .config
                .as_ref()
                .map(|cfg| cfg.format)
                .unwrap_or(wgpu::TextureFormat::Bgra8UnormSrgb);
            renderer.set_world(self.mundo.clone(), self.mesh, self.current_view());
            let prep_passes = self.preparado_passes();
            self.agua_gpu = Some(AguaIshtar::novo(
                &renderer,
                formato,
                &prep_passes,
                self.mesh,
                self.vento_dir,
                self.vento_forca,
                self.altura_onda,
            ));
            self.arvores_gpu = Some(ArvoresIshtar::novo(&renderer, formato, &prep_passes));
            self.cidade_gpu = CidadeMarduk::novo(&renderer, formato, &prep_passes);
            self.fundo_gpu = FundoMundo::novo(&renderer, formato, &prep_passes);
            self.gpu = Some(renderer);
            self.refresh_props();
        }
        eprintln!(
            "[streaming] regiao detalhada trocou em {:.0} ms de preparo: centro celulas ({}, {}), origem global ({:.0}, {:.0}), olho global ({:.0}, {:.0}) local ({:.0}, {:.0}), fundo amostrado so alem da regiao",
            geracao_ms,
            centro_celulas.0,
            centro_celulas.1,
            self.origem_m[0],
            self.origem_m[1],
            olho_global[0],
            olho_global[1],
            self.cam.eye[0],
            self.cam.eye[2]
        );
    }

    /// Um passo de caminhada, espelho do app dela: colisao com o chao,
    /// subida limitada, gravidade, pulo e agua.
    fn walk(&mut self, dt: f32, fwd: [f32; 2], right: [f32; 2], axes: [f32; 2], jump: bool, crouch: bool) {
        let mut mv = [
            fwd[0] * axes[1] + right[0] * axes[0],
            fwd[1] * axes[1] + right[1] * axes[0],
        ];
        let (ex, ez) = (self.cam.eye[0], self.cam.eye[2]);
        let eye_h_atual = if crouch { EYE_H * 0.45 } else { EYE_H };
        let pes_y = self.cam.eye[1] - eye_h_atual;
        // Sobre o tabuleiro da ponte nao nada: profundidade
        // e contra o chao de caminhada, nao contra o leito.
        let depth_here =
            (self.nivel_agua_at(ex, ez) - self.chao_caminhada_at(ex, ez, pes_y)).max(0.0);
        // Roda do mouse e velocidade de voo: andando o
        // multiplicador tem teto, pe nao vira aviao.
        let mut spd = self.walk_speed * self.speed_mult.min(4.0);
        if self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight) {
            spd *= 3.0;
        }
        if crouch {
            spd *= 0.5;
        }
        if depth_here > 0.3 {
            spd *= 0.6;
        }
        if depth_here > 1.2 {
            spd *= 0.6;
        }
        let len = (mv[0] * mv[0] + mv[1] * mv[1]).sqrt();
        if len > 1e-4 {
            let step = spd * dt;
            let mag = len.min(1.0);
            mv = [mv[0] / len * mag, mv[1] / len * mag];
            let mut delta = [mv[0] * step, mv[1] * step];
            // Chao de caminhada e a regiao detalhada. A
            // recentragem dispara a cerca de 650 m da borda
            // e prepara em segundo plano; se o player chegar
            // antes, espera na margem em vez de pisar no
            // fundo amostrado. Ja fora da regiao, vindo do
            // voo, so o limite do mundo inteiro vale ate a
            // troca chegar.
            let (minimo, maximo) = if self.dentro_regiao_detalhada(ex, ez) {
                limites_caminhada(self.origem_m, self.world_size, self.mundo_total_m)
            } else {
                (
                    [2.0 - self.origem_m[0], 2.0 - self.origem_m[1]],
                    [
                        self.mundo_total_m - 2.0 - self.origem_m[0],
                        self.mundo_total_m - 2.0 - self.origem_m[1],
                    ],
                )
            };
            let delta_preso = [
                delta[0].clamp(minimo[0] - ex, maximo[0] - ex),
                delta[1].clamp(minimo[1] - ez, maximo[1] - ez),
            ];
            if delta_preso != delta
                && self.dentro_regiao_detalhada(ex, ez)
                && !self.aviso_margem_regiao
            {
                self.aviso_margem_regiao = true;
                eprintln!(
                    "[streaming] margem da regiao detalhada: aguardando a regiao seguinte para nao pisar no fundo amostrado"
                );
            }
            delta = delta_preso;
            // Parede, muralha e estrutura seguram, vao de
            // porta e portao passam, ponte e piso: capsula
            // contra a malha do Marduk em grade espacial,
            // eixo a eixo deslizando, subpasso curto para
            // nao atravessar plano fino correndo.
            let altura = if crouch { 0.95 } else { 1.85 };
            let resultado = self.cidade_colisao.mover(
                [ex, pes_y, ez],
                delta,
                altura,
                self.cidade_deslocamento,
                &|x, z| self.chao_at(x, z),
            );
            self.cam.eye[0] = resultado.xz[0];
            self.cam.eye[2] = resultado.xz[1];
        }
        let (x, z) = (self.cam.eye[0], self.cam.eye[2]);
        let g = self.chao_caminhada_at(x, z, pes_y);
        let wl = self.nivel_agua_at(x, z);
        let eye_h = if crouch { EYE_H * 0.45 } else { EYE_H };
        let target = if wl > g + 1.2 { wl + 0.35 } else { g + eye_h };
        if self.grounded && jump {
            self.vy = JUMP_V;
            self.grounded = false;
        }
        if self.grounded && self.vy <= 0.0 && self.cam.eye[1] - target < 0.8 {
            self.cam.eye[1] = target;
        } else {
            self.vy = (self.vy - GRAVITY * dt).max(-70.0);
            self.cam.eye[1] += self.vy * dt;
        }
        if self.cam.eye[1] <= target {
            self.cam.eye[1] = target;
            self.vy = 0.0;
            self.grounded = true;
        } else if self.cam.eye[1] - target > 0.05 && self.vy != 0.0 {
            self.grounded = false;
        }
    }
}

fn srgb_format(f: wgpu::TextureFormat) -> bool {
    matches!(
        f,
        wgpu::TextureFormat::Rgba8UnormSrgb
            | wgpu::TextureFormat::Bgra8UnormSrgb
            | wgpu::TextureFormat::Rgb10a2Unorm
    )
}

impl ApplicationHandler for Jogo {
    fn resumed(&mut self, ev: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let titulo = match self.assentamento_atual {
            Some(i) => self.titulo_assentamento(i),
            None => "EET: mundo do Enki com Ishtar e arvores".to_string(),
        };
        let attrs = Window::default_attributes()
            .with_title(titulo)
            .with_inner_size(winit::dpi::PhysicalSize::new(self.win.0, self.win.1));
        let window = Arc::new(ev.create_window(attrs).expect("janela"));
        let size = window.inner_size();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(Arc::clone(&window)).expect("surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .expect("adapter");
        eprintln!("[gpu] {}", adapter.get_info().name);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("dev"),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .expect("device");
        let mut config = surface
            .get_default_config(&adapter, size.width, size.height)
            .expect("cfg");
        if let Some(srgb) = surface
            .get_capabilities(&adapter)
            .formats
            .iter()
            .copied()
            .find(|&f| srgb_format(f))
        {
            config.format = srgb;
        }
        surface.configure(&device, &config);
        // ENKI_SKY ja apontado em preparar, antes deste Renderer::new
        let mut renderer = Renderer::new(device, queue, config.format);
        renderer.set_world(self.mundo.clone(), self.mesh, self.current_view());
        // passe de superficie da Ishtar, com as texturas dela
        let prep_agua = Preparado {
            mundo_ishtar: self.mundo.clone(),
            mundo_original: self.mundo.clone(),
            mascara_mundo: self.mascara_mundo.clone(),
            props: Vec::new(),
            ceu_png: PathBuf::new(),
            superficie_nivel: self.superficie_nivel.clone(),
            superficie_profundidade: self.superficie_profundidade.clone(),
            fluxo_vx: self.fluxo_vx.clone(),
            fluxo_vy: self.fluxo_vy.clone(),
            sombra_vis: self.sombra_vis.clone(),
            sois: self.sois.clone(),
            sombras_sois: self.sombras_sois.clone(),
            ceu_textura: ishtar::Textura {
                pedido: self.ceu_textura.pedido,
                rgba: self.ceu_textura.rgba.clone(),
                tempo_geracao: std::time::Duration::ZERO,
            },
            textura_agua: ishtar::Textura {
                pedido: self.textura_agua.pedido,
                rgba: self.textura_agua.rgba.clone(),
                tempo_geracao: std::time::Duration::ZERO,
            },
            textura_normal: ishtar::Textura {
                pedido: self.textura_normal.pedido,
                rgba: self.textura_normal.rgba.clone(),
                tempo_geracao: std::time::Duration::ZERO,
            },
            sol: self.sol,
            quedas: self.quedas.clone(),
            semente: self.semente,
            cidade: self.cidade.clone(),
            cidade_deslocamento: self.cidade_deslocamento,
            cidade_assentamentos: self.assentamentos.clone(),
            origem_m: self.origem_m,
            mundo_total_m: self.mundo_total_m,
            minimapa_mundo: self.minimapa_mundo.clone(),
        };
        self.agua_gpu = Some(AguaIshtar::novo(&renderer, config.format, &prep_agua, self.mesh, self.vento_dir, self.vento_forca, self.altura_onda));
        let mut ceu_gpu = CeuIshtar::novo(&renderer, config.format, &self.ceu_textura);
        ceu_gpu.definir_vento(self.vento_dir, self.vento_forca);
        self.ceu_gpu = Some(ceu_gpu);
        self.arvores_gpu = Some(ArvoresIshtar::novo(&renderer, config.format, &prep_agua));
        self.cidade_gpu = CidadeMarduk::novo(&renderer, config.format, &prep_agua);
        self.fundo_gpu = FundoMundo::novo(&renderer, config.format, &prep_agua);
        self.minimapa_gpu = Some(crate::minimapa::MinimapaGpu::novo(&renderer, config.format));
        self.gpu = Some(renderer);
        self.refresh_props();
        let renderer = self.gpu.take().unwrap();
        self.depth = Some(make_depth(&renderer.device, size.width, size.height));
        self.gpu = Some(renderer);
        self.config = Some(config);
        self.surface = Some(surface);
        self.window = Some(window);
        if let Some(win) = self.window.as_ref() {
            win.set_cursor_visible(true);
        }
        eprintln!("[controles] WASD move, Shift corre, Espaco pula (andando) / sobe (voando), Ctrl agacha (andando) / desce (voando)");
        eprintln!("[controles] F alterna andar/voar, roda do mouse muda a velocidade, clique captura o mouse, Esc libera/sai");
        eprintln!("[simulador] P pausa o relogio, colchetes mudam a velocidade do tempo, ponto avanca 10 min simulados");
        if !self.assentamentos.is_empty() {
            eprintln!(
                "[cidade Marduk] {} assentamentos, camera inicial perto do primeiro: tecla T cicla, teclas 1..9 vao direto",
                self.assentamentos.len()
            );
            for (i, a) in self.assentamentos.iter().enumerate() {
                let dx = a.centro_x - self.cam.eye[0] as f64;
                let dz = a.centro_z - self.cam.eye[2] as f64;
                eprintln!(
                    "[cidade Marduk]   {}. {} ({}) centro ({:.0}, {:.0}) cota {:.1} m raio {:.0} m, {:.0} m da camera",
                    i + 1,
                    a.nome,
                    a.tipo,
                    a.centro_x,
                    a.centro_z,
                    a.cota_base_m,
                    a.raio_m,
                    (dx * dx + dz * dz).sqrt()
                );
            }
        }
    }

    fn device_event(&mut self, _ev: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event {
            if self.grabbed {
                self.cam.yaw = (self.cam.yaw + delta.0 as f32 * 0.0022).rem_euclid(std::f32::consts::TAU);
                self.cam.pitch -= delta.1 as f32 * 0.0022;
                self.cam.pitch = self.cam.pitch.clamp(-1.45, 1.45);
            }
        }
    }

    fn window_event(&mut self, ev: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => ev.exit(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            if code == KeyCode::Escape && self.grabbed {
                                self.grabbed = false;
                                if let Some(win) = self.window.as_ref() {
                                    let _ = win.set_cursor_grab(CursorGrabMode::None);
                                    win.set_cursor_visible(true);
                                }
                            } else if code == KeyCode::Escape {
                                ev.exit();
                            }
                            if code == KeyCode::KeyF && !event.repeat {
                                self.toggle_walk();
                            }
                            if !event.repeat && !self.assentamentos.is_empty() {
                                if code == KeyCode::KeyT {
                                    if let Some(i) = crate::marduk::proximo_assentamento(
                                        self.assentamento_atual,
                                        self.assentamentos.len(),
                                    ) {
                                        self.teleportar_assentamento(i);
                                    }
                                } else {
                                    let digito = match code {
                                        KeyCode::Digit1 => Some(1),
                                        KeyCode::Digit2 => Some(2),
                                        KeyCode::Digit3 => Some(3),
                                        KeyCode::Digit4 => Some(4),
                                        KeyCode::Digit5 => Some(5),
                                        KeyCode::Digit6 => Some(6),
                                        KeyCode::Digit7 => Some(7),
                                        KeyCode::Digit8 => Some(8),
                                        KeyCode::Digit9 => Some(9),
                                        _ => None,
                                    };
                                    if let Some(i) = digito.and_then(|d| {
                                        crate::marduk::assentamento_da_tecla(
                                            d,
                                            self.assentamentos.len(),
                                        )
                                    }) {
                                        self.teleportar_assentamento(i);
                                    }
                                }
                            }
                            if !event.repeat {
                                // Tecla manda no espelho do relogio
                                // na janela e avisa o trabalhador.
                                // Pausar e passo forcam panorama
                                // cheio 1024x512 de volta.
                                match code {
                                    KeyCode::KeyP => {
                                        self.relogio_pausado = !self.relogio_pausado;
                                        eprintln!("[simulador] relogio {}", if self.relogio_pausado { "pausado" } else { "andando" });
                                        self.enviar_relogio(0.0, self.relogio_pausado);
                                    }
                                    KeyCode::BracketRight | KeyCode::BracketLeft => {
                                        let fator = if code == KeyCode::BracketRight { 2.0 } else { 0.5 };
                                        self.relogio_velocidade = (self.relogio_velocidade * fator).clamp(1.0, 86400.0);
                                        eprintln!("[simulador] velocidade do tempo x{:.0}", self.relogio_velocidade);
                                        self.enviar_relogio(0.0, false);
                                    }
                                    KeyCode::Period => {
                                        self.hora_simulada = (self.hora_simulada + 600.0 / 3600.0).rem_euclid(24.0);
                                        eprintln!("[simulador] passo de 10 min, hora {:.2}", self.hora_simulada);
                                        self.enviar_relogio(600.0, true);
                                    }
                                    _ => {}
                                }
                            }
                            self.keys.insert(code);
                        }
                        ElementState::Released => {
                            self.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::Focused(false) => {
                self.grabbed = false;
                self.keys.clear();
                if let Some(win) = self.window.as_ref() {
                    let _ = win.set_cursor_grab(CursorGrabMode::None);
                    win.set_cursor_visible(true);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: winit::event::MouseButton::Left,
                ..
            } => {
                // Clique num marcador do minimapa teleporta e
                // nao captura o mouse; fora dele, clique captura
                // como antes.
                let alvo = if self.grabbed {
                    None
                } else {
                    crate::minimapa::assentamento_do_clique(
                        self.cursor,
                        self.win,
                        self.mundo_total_m,
                        &self.assentamentos,
                    )
                };
                if let Some(i) = alvo {
                    self.teleportar_assentamento(i);
                } else if !self.grabbed {
                    if let Some(win) = self.window.as_ref() {
                        let grab = win
                            .set_cursor_grab(CursorGrabMode::Locked)
                            .or_else(|_| win.set_cursor_grab(CursorGrabMode::Confined));
                        if grab.is_ok() {
                            win.set_cursor_visible(false);
                            self.grabbed = true;
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let notches = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                self.speed_mult = (self.speed_mult * 1.2f32.powf(notches)).clamp(0.05, 200.0);
                eprintln!("[velocidade] x{:.2}", self.speed_mult);
            }
            WindowEvent::Resized(size) => {
                if let (Some(cfg), Some(s), Some(g)) =
                    (self.config.as_mut(), self.surface.as_ref(), self.gpu.as_ref())
                {
                    if size.width > 0 && size.height > 0 {
                        cfg.width = size.width;
                        cfg.height = size.height;
                        s.configure(&g.device, cfg);
                        self.depth = Some(make_depth(&g.device, size.width, size.height));
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                // Refresh curto: tufo vive a 260 m do olho, entao
                // janela centrada 600 m atras deixava arvore da
                // frente sem tufo. Andando renova a 150 m, voando
                // a 400 m, LOD sempre em volta do olho atual.
                let (raio, passo_atual) = if self.walking {
                    (150.0, 3)
                } else {
                    let (_longe, passo) = self.voo_passo();
                    (400.0, passo)
                };
                let longe = match self.props_centro {
                    Some((cx, cz)) => {
                        let dx = self.cam.eye[0] - cx;
                        let dz = self.cam.eye[2] - cz;
                        dx * dx + dz * dz > raio * raio || passo_atual != self.props_passo
                    }
                    None => true,
                };
                if longe {
                    self.refresh_props();
                }
                let now = Instant::now();
                let dt = (now - self.last).as_secs_f32().min(0.1);
                self.last = now;
                let mut axes = [0.0f32; 2];
                if self.keys.contains(&KeyCode::KeyW) {
                    axes[1] += 1.0;
                }
                if self.keys.contains(&KeyCode::KeyS) {
                    axes[1] -= 1.0;
                }
                if self.keys.contains(&KeyCode::KeyD) {
                    axes[0] += 1.0;
                }
                if self.keys.contains(&KeyCode::KeyA) {
                    axes[0] -= 1.0;
                }
                let jump = self.keys.contains(&KeyCode::Space);
                let crouch = self.keys.contains(&KeyCode::ControlLeft) || self.keys.contains(&KeyCode::ControlRight);
                let axes = [axes[0].clamp(-1.0, 1.0), axes[1].clamp(-1.0, 1.0)];
                let d = self.cam.dir();
                let flat = (d[0] * d[0] + d[2] * d[2]).sqrt().max(1e-3);
                let fwd = [d[0] / flat, d[2] / flat];
                let right = [-fwd[1], fwd[0]];
                let olho_antes = self.cam.eye;
                if self.walking {
                    // Subpassos de no maximo 1/120 s: dt grande
                    // nao atravessa crista fina nem sobe parede
                    // num passo so de colisao.
                    let passos = ((dt / (1.0 / 120.0)).ceil() as usize).clamp(1, 12);
                    for _ in 0..passos {
                        self.walk(dt / passos as f32, fwd, right, axes, jump, crouch);
                    }
                } else {
                    let mut speed = 260.0 * (self.world_size / 4096.0) * dt * self.speed_mult;
                    if self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight) {
                        speed *= 6.0;
                    }
                    self.cam.eye[0] += (fwd[0] * axes[1] + right[0] * axes[0]) * speed;
                    self.cam.eye[2] += (fwd[1] * axes[1] + right[1] * axes[0]) * speed;
                    if jump {
                        self.cam.eye[1] += speed;
                    }
                    if crouch {
                        self.cam.eye[1] -= speed;
                    }
                }
                if !self.walking {
                    // Voo preso ao mundo inteiro e a altura
                    // sã: olho fora nao dispara preparo em loop.
                    self.cam.eye[0] = self.cam.eye[0].clamp(2.0 - self.origem_m[0], self.mundo_total_m - 2.0 - self.origem_m[0]);
                    self.cam.eye[2] = self.cam.eye[2].clamp(2.0 - self.origem_m[1], self.mundo_total_m - 2.0 - self.origem_m[1]);
                    self.cam.eye[1] = self.cam.eye[1].clamp(-50.0, 20000.0);
                }
                // Streaming continuo: pede a regiao seguinte
                // na margem e colhe a pronta antes de desenhar.
                // Fundo amostrado fica so alem do detalhe.
                let velocidade_xz = if dt > 1e-5 {
                    [
                        (self.cam.eye[0] - olho_antes[0]) / dt,
                        (self.cam.eye[2] - olho_antes[2]) / dt,
                    ]
                } else {
                    [0.0, 0.0]
                };
                self.talvez_pedir_regiao(velocidade_xz);
                self.colher_regiao();
                if let (Some(s), Some(g), Some(cfg), Some(depth)) = (
                    self.surface.as_ref(),
                    self.gpu.as_mut(),
                    self.config.as_ref(),
                    self.depth.as_ref(),
                ) {
                    let frame = match s.get_current_texture() {
                        wgpu::CurrentSurfaceTexture::Success(f) => f,
                        wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                        wgpu::CurrentSurfaceTexture::Outdated
                        | wgpu::CurrentSurfaceTexture::Lost => {
                            s.configure(&g.device, cfg);
                            return;
                        }
                        _ => return,
                    };
                    // Relogio do simulador: a janela manda dt
                    // simulado em lote ao trabalhador permanente
                    // e recebe trocas atomicas prontas. Geracao
                    // nunca roda no quadro e o relogio nao
                    // congela esperando panorama 1024, que a
                    // 86400 voltava sempre a mesma hora.
                    self.dt_real_acumulado_s += dt as f64;
                    if self.dt_real_acumulado_s >= 0.05 {
                        let dt_real = self.dt_real_acumulado_s;
                        self.dt_real_acumulado_s = 0.0;
                        let dt_simulado = if self.relogio_pausado {
                            0.0
                        } else {
                            dt_real * self.relogio_velocidade
                        };
                        if dt_simulado > 0.0 {
                            self.tempo_simulado_s += dt_simulado;
                            self.hora_simulada = (self.hora_simulada as f64
                                + dt_simulado / 3600.0)
                                .rem_euclid(24.0) as f32;
                        }
                        if let Some(tx) = self.relogio_tx.clone() {
                            let _ = tx.send(ComandoRelogio3d::Avancar {
                                dt_simulado_s: dt_simulado,
                                velocidade: self.relogio_velocidade,
                                pausado: self.relogio_pausado,
                                forcar: false,
                            });
                        }
                    }
                    // Agua anda em tempo real, nao no relogio do
                    // simulador: pausar o ceu nao congela o rio e
                    // 86400 nao vira agua estroboscopica. Sem
                    // animacao fica parada de verdade.
                    if self.animacao {
                        self.tempo_agua = (self.tempo_agua as f64
                            + dt as f64 * self.velocidade_tempo as f64)
                            .rem_euclid(3600.0) as f32;
                    }
                    // Drena trocas e fica com a mais nova: ceu
                    // atrasado nao entra depois do novo.
                    let mut atualizacao: Option<AtualizacaoRelogio3d> = None;
                    if let Some(rx) = self.relogio_rx.as_ref() {
                        loop {
                            match rx.try_recv() {
                                Ok(nova) => {
                                    if nova.terreno.is_some() {
                                        self.terreno_pendente = nova.terreno.clone();
                                    }
                                    atualizacao = Some(nova);
                                }
                                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                    if !self.relogio_morto.get() {
                                        self.relogio_morto.set(true);
                                        eprintln!("[simulador] trabalhador do relogio morreu, ceu parado no ultimo panorama");
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    if let Some(atualizacao) = atualizacao {
                        // Panorama gerado de snapshot antigo nao
                        // faz a hora voltar: tempo so anda para
                        // frente, hora acompanha o maior tempo.
                        if atualizacao.tempo_simulado_s >= self.tempo_simulado_s {
                            self.hora_simulada = atualizacao.hora;
                            self.tempo_simulado_s = atualizacao.tempo_simulado_s;
                        }
                        self.tempo_atm_atual = atualizacao.tempo_atm;
                        self.astronomia_atual = atualizacao.astronomia;
                        self.sol = atualizacao.sol;
                        self.sois = atualizacao.sois.clone();
                        if let Some(agua) = self.agua_gpu.as_mut() {
                            agua.atualizar_sois(atualizacao.sol, atualizacao.sois.clone());
                        }
                        if let Some(arvores) = self.arvores_gpu.as_mut() {
                            arvores.atualizar_sois(atualizacao.sol, atualizacao.sois.clone());
                        }
                        if let Some(cidade) = self.cidade_gpu.as_mut() {
                            cidade.atualizar_sois(atualizacao.sol, atualizacao.sois.clone());
                        }
                        if let Some(ceu_gpu) = self.ceu_gpu.as_mut() {
                            ceu_gpu.atualizar(g, &atualizacao.ceu);
                        }
                        eprintln!(
                            "[simulador] ceu novo trocado hora {:.2} simulado {:.0} s panorama {}x{} geracao {:.0} ms",
                            atualizacao.hora,
                            atualizacao.tempo_simulado_s,
                            atualizacao.largura_ceu,
                            atualizacao.largura_ceu / 2,
                            atualizacao.geracao_ms
                        );
                        self.ceu_textura = atualizacao.ceu;
                    }
                    // Terreno e sombra novos no maximo uma troca
                    // por segundo real: set_world limpa o cache
                    // de chunks dela e reconstruir sem parar
                    // custaria o quadro. Chunks voltam pelo
                    // orcamento dela, 24 por quadro.
                    if self.terreno_pendente.is_some()
                        && self.ultima_troca_terreno.elapsed() >= Duration::from_secs(1)
                    {
                        if let Some(mundo) = self.terreno_pendente.take() {
                            self.mundo = mundo.clone();
                            let vista = if self.walking { self.walk_view } else { self.fly_view };
                            let mesh = self.mesh;
                            g.set_world(mundo, mesh, vista);
                            self.ultima_troca_terreno = Instant::now();
                            // Props recarregam no proximo quadro
                            // pelo caminho normal de janela.
                            self.props_centro = None;
                            eprintln!("[simulador] terreno e sombra novos, hora {:.2}", self.hora_simulada);
                        }
                    }
                    let view = frame.texture.create_view(&Default::default());
                    let aspect = cfg.width as f32 / cfg.height as f32;
                    let vista_atual = if self.walking { self.walk_view } else { self.fly_view };
                    let far = far_efetivo(vista_atual, self.mundo_total_m, self.world_size);
                    g.render(&view, depth, &self.cam, aspect, far);
                    if let Some(fundo) = self.fundo_gpu.as_ref() {
                        fundo.desenhar(g, &view, depth, &self.cam, aspect, far,
                                       densidade_nevoa_vista(vista_atual, self.world_size));
                    }
                    let densidade_nevoa =
                        densidade_nevoa_vista(vista_atual, self.world_size);
                    if let Some(arvores) = self.arvores_gpu.as_ref() {
                        arvores.desenhar(g, &view, depth, &self.cam, aspect, far, self.tempo_agua, densidade_nevoa);
                    }
                    if let Some(cidade) = self.cidade_gpu.as_ref() {
                        cidade.desenhar(g, &view, depth, &self.cam, aspect, far, self.tempo_agua, densidade_nevoa);
                    }
                    if let Some(ceu_gpu) = self.ceu_gpu.as_mut() {
                        ceu_gpu.desenhar(g, &view, depth, &self.cam, aspect);
                    }
                    if let Some(agua) = self.agua_gpu.as_ref() {
                        agua.desenhar(g, &view, depth, &self.cam, aspect, far, self.tempo_agua, self.goticulas, densidade_nevoa);
                    }
                    // Minimapa superior esquerdo e bussola
                    // compacta inferior, alta densidade.
                    // Raster no maximo a cada 100 ms, textura
                    // so sobe quando muda. Olho global para
                    // casar com assentamentos globais.
                    let olho_global = [
                        self.cam.eye[0] + self.origem_m[0],
                        self.cam.eye[1],
                        self.cam.eye[2] + self.origem_m[1],
                    ];
                    // Raster do HUD so quando olho, rumo ou
                    // assentamento mudam de verdade, no maximo
                    // a cada 100 ms. Parado, zero raster e zero
                    // upload de textura por quadro.
                    let chave_hud = (
                        (olho_global[0] / 10.0).round() as i64,
                        (olho_global[2] / 10.0).round() as i64,
                        (self.cam.yaw.to_degrees() / 2.0).round() as i64,
                        self.assentamento_atual,
                    );
                    let atualizar_minimapa = self.minimapa_rgba.is_empty()
                        || (self.minimapa_chave != Some(chave_hud)
                            && self.minimapa_ultima.map(|t| t.elapsed() >= Duration::from_millis(100)).unwrap_or(true));
                    if atualizar_minimapa {
                        self.minimapa_chave = Some(chave_hud);
                        self.minimapa_rgba = crate::minimapa::gerar_mapa_rgba(
                            &self.minimapa_mundo,
                            &self.assentamentos,
                            olho_global,
                            self.cam.yaw.to_degrees() as f64,
                            self.assentamento_atual,
                        );
                        self.bussola_rgba = crate::minimapa::gerar_bussola_rgba(
                            &self.assentamentos,
                            olho_global,
                            self.cam.yaw.to_degrees() as f64,
                            self.assentamento_atual,
                        );
                        self.minimapa_ultima = Some(Instant::now());
                    }
                    if let Some(minimapa) = self.minimapa_gpu.as_mut() {
                        let janela = (cfg.width, cfg.height);
                        self.win = janela;
                        minimapa.desenhar(
                            g,
                            &view,
                            janela,
                            &self.minimapa_rgba,
                            &self.bussola_rgba,
                        );
                    }
                    g.queue.present(frame);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, ev: &ActiveEventLoop) {
        if self.sair_apos_reinicio {
            ev.exit();
            return;
        }
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
    }
}

/// `eet jogar3d`: janela com Ishtar dentro do render dela e arvores do
/// scatter dela. Sem display nao abre, e o erro diz isso sem panic.
pub fn jogar3d(op: &Opcoes3d) -> Result<(), String> {
    let (servidor, prep) = preparar(op)?;
    jogar3d_preparado(op, prep, Some(servidor))
}

/// `jogar3d` sobre uma regiao extraida em streaming de mundo grande:
/// a janela anda dentro da regiao carregada, sem o mundo inteiro.
pub fn jogar3d_de_mundo(op: &Opcoes3d, mundo: crate::Mundo) -> Result<(), String> {
    let (servidor, prep) = preparar_de_mundo(mundo, op)?;
    jogar3d_preparado(op, prep, Some(servidor))
}

fn jogar3d_preparado(op: &Opcoes3d, prep: Preparado, servidor: Option<Servidor>) -> Result<(), String> {
    let world_size = prep.mundo_ishtar.world;
    // Com cidade do Marduk a camera inicial nasce perto da
    // capital, primeiro assentamento, olhando para ela em
    // altura segura: spawn garantido visivel em vez de
    // visao geral de mundo de 12 km onde a cidade some.
    // Sem cidade, andar e voar como antes.
    let assentamentos = prep.cidade_assentamentos.clone();
    let indice_inicial = if assentamentos.is_empty() {
        None
    } else {
        Some(op.assentamento_inicial.min(assentamentos.len() - 1))
    };
    let cam = match indice_inicial.and_then(|i| assentamentos.get(i)) {
        Some(capital) => {
            let local = assentamento_local(capital, prep.origem_m);
            let cam = camera_assentamento(&local, &prep.mundo_ishtar);
            eprintln!(
                "[cidade Marduk] camera inicial perto de {} ({}) centro ({:.0}, {:.0}) cota {:.1} m, olho ({:.0}, {:.0}, {:.0}) olhando para o assentamento, tecla T cicla, teclas 1..9 vao direto",
                capital.nome,
                capital.tipo,
                capital.centro_x,
                capital.centro_z,
                capital.cota_base_m,
                cam.eye[0],
                cam.eye[1],
                cam.eye[2]
            );
            cam
        }
        None if op.walk => camera_andando(&prep.mundo_ishtar),
        None => camera_visao_geral(&prep.mundo_ishtar),
    };
    let assentamento_atual = indice_inicial;
    let vista_total = prep.mundo_total_m.max(world_size) * 1.2;
    let walk_view = if op.view > 0.0 { op.view } else { vista_total.max(9_000.0) };
    let fly_view = if op.view > 0.0 { op.view } else { vista_total };
    let (relogio_tx, relogio_rx) = match servidor {
        Some(servidor) => {
            let (tx, rx) = iniciar_relogio_3d(servidor);
            (Some(tx), Some(rx))
        }
        None => (None, None),
    };
    let cidade_colisao = match &prep.cidade {
        Some(pacote) => {
            let inicio = Instant::now();
            let colisao = crate::marduk::ColisaoCidade::de_cidade(&pacote.lod0);
            eprintln!(
                "[cidade Marduk] colisao do jogador: {} triangulos da malha, {} pisos caminhaveis, {} bloqueios de parede, muralha e estrutura, {} sem colisao, {} entradas na grade espacial, em {:.1} ms; vao de porta e portao livres, ponte caminhavel",
                colisao.total_malha,
                colisao.pisos,
                colisao.bloqueios,
                colisao.ignorados,
                colisao.entradas_grade,
                inicio.elapsed().as_secs_f64() * 1000.0
            );
            Arc::new(colisao)
        }
        None => Arc::new(crate::marduk::ColisaoCidade::vazia()),
    };
    let mut jogo = Jogo {
        mundo: prep.mundo_ishtar,
        mascara_mundo: prep.mascara_mundo,
        superficie_nivel: prep.superficie_nivel,
        textura_agua: prep.textura_agua,
        textura_normal: prep.textura_normal,
        superficie_profundidade: prep.superficie_profundidade,
        fluxo_vx: prep.fluxo_vx,
        fluxo_vy: prep.fluxo_vy,
        sombra_vis: prep.sombra_vis,
        sol: prep.sol,
        sois: prep.sois,
        sombras_sois: prep.sombras_sois,
        ceu_textura: prep.ceu_textura,
        ceu_gpu: None,
        relogio_tx,
        relogio_rx,
        relogio_velocidade: op.relogio_velocidade,
        relogio_pausado: op.relogio_pausado,
        hora_simulada: op.hora,
        tempo_simulado_s: op.tempo_simulado_s,
        tempo_atm_atual: op.tempo_atm,
        astronomia_atual: op.astronomia,
        streaming: op.streaming.clone(),
        regiao_lado: op.regiao_lado,
        regiao_pendente: None,
        regiao_pedida_centro: None,
        regiao_falha: None,
        regiao_ultima_troca: Instant::now(),
        aviso_margem_regiao: false,
        dt_real_acumulado_s: 0.0,
        terreno_pendente: None,
        ultima_troca_terreno: Instant::now(),
        relogio_morto: std::cell::Cell::new(false),
        quedas: prep.quedas,
        animacao: op.animacao,
        velocidade_tempo: op.velocidade_tempo,
        goticulas: op.goticulas,
        vento_dir: op.vento_dir,
        vento_forca: op.vento_forca,
        altura_onda: op.altura_onda,
        tempo_agua: op.tempo_animacao,
        agua_gpu: None,
        arvores_gpu: None,
        cidade: prep.cidade,
        cidade_deslocamento: prep.cidade_deslocamento,
        cidade_colisao,
        cidade_gpu: None,
        fundo_gpu: None,
        assentamentos,
        assentamento_atual,
        origem_m: prep.origem_m,
        mundo_total_m: prep.mundo_total_m,
        minimapa_mundo: prep.minimapa_mundo,
        op_reinicio: op.clone(),
        sair_apos_reinicio: false,
        minimapa_gpu: None,
        minimapa_rgba: Vec::new(),
        bussola_rgba: Vec::new(),
        minimapa_ultima: None,
        minimapa_chave: None,
        cursor: (0.0, 0.0),
        semente: prep.semente,
        props: prep.props,
        props_centro: None,
        props_passo: 0,
        mesh: op.mesh,
        gpu: None,
        window: None,
        surface: None,
        config: None,
        depth: None,
        cam,
        keys: HashSet::new(),
        last: Instant::now(),
        grabbed: false,
        world_size,
        walking: op.walk,
        vy: 0.0,
        grounded: false,
        walk_speed: op.speed,
        speed_mult: 1.0,
        walk_view,
        fly_view,
        win: (op.width, op.height),
    };
    let ev = EventLoop::new().map_err(|e| format!("sem janela (display?): {e}"))?;
    ev.run_app(&mut jogo)
        .map_err(|e| format!("laco de janela: {e}"))
}

#[cfg(test)]
mod testes_frustum {
    use super::*;

    fn camera() -> Camera {
        Camera {
            eye: [0.0, 10.0, 0.0],
            yaw: 0.0,
            pitch: 0.0,
            fov: 62f32.to_radians(),
        }
    }

    #[test]
    fn frente_fica_atras_e_lado_saem() {
        let planos = planos_frustum(&camera().view_proj(16.0 / 9.0, 5000.0));
        assert!(caixa_visivel_frustum(
            &planos,
            [-10.0, 0.0, -110.0],
            [10.0, 20.0, -90.0],
            0.0
        ));
        assert!(!caixa_visivel_frustum(
            &planos,
            [-10.0, 0.0, 90.0],
            [10.0, 20.0, 110.0],
            0.0
        ));
        assert!(!caixa_visivel_frustum(
            &planos,
            [500.0, 0.0, -110.0],
            [520.0, 20.0, -90.0],
            0.0
        ));
        // Caixa cruzando a borda esquerda continua visivel.
        assert!(caixa_visivel_frustum(
            &planos,
            [-200.0, 0.0, -110.0],
            [0.0, 20.0, -90.0],
            0.0
        ));
    }

    #[test]
    fn girar_a_camera_troca_o_lado_visivel() {
        let mut cam = camera();
        cam.yaw = std::f32::consts::PI;
        let planos = planos_frustum(&cam.view_proj(16.0 / 9.0, 5000.0));
        assert!(caixa_visivel_frustum(
            &planos,
            [-10.0, 0.0, 90.0],
            [10.0, 20.0, 110.0],
            0.0
        ));
        assert!(!caixa_visivel_frustum(
            &planos,
            [-10.0, 0.0, -110.0],
            [10.0, 20.0, -90.0],
            0.0
        ));
    }

    #[test]
    fn tile_mantem_tufo_como_prefixo_e_caixa_conservadora() {
        let instancia = |x: f32, z: f32| {
            let mut i = [0.0f32; 16];
            i[0] = x;
            i[2] = z;
            i[4] = 2.0;
            i
        };
        // Mesmo tile: uma perto com tufo, uma longe sem.
        let tiles = particionar_arvores_tiles(
            vec![instancia(0.0, -400.0), instancia(0.0, -100.0)],
            [0.0, 10.0, 0.0],
            5.0,
            0.0,
            15.0,
        );
        assert_eq!(tiles.len(), 1);
        assert_eq!(tiles[0].instancias_tufo, 1);
        assert_eq!(tiles[0].instancias[0][2], -100.0);
        // Raio local 5 vezes escala 2 mais folga, altura 15
        // vezes escala 2 mais folga.
        assert_eq!(tiles[0].min[0], -10.5);
        assert_eq!(tiles[0].max[1], 30.5);
    }
}
