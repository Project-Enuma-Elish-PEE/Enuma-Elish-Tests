//! Enuma Elish Tests (EET).
//!
//! Servidor e cliente juntos, numa ferramenta so, para testar o mundo
//! do Enki com os shaders da Ishtar, a geracao de arvores e o pacote
//! de transmissao, antes de tudo isso entrar no Temenanki-Server.
//!
//! Responsabilidades, corrigidas pela Haruna e por Mateus em
//! 2026-12-28: o Enki gera o mundo e espalha a natureza
//! (`terrain::scatter::scatter` de verdade, sem copia nem versao
//! simplificada aqui), a Ishtar so mostra (textura, iluminacao, ceu,
//! apresentacao das arvores geradas por ele e a agua inteira, regra,
//! textura, normal, Fresnel, especular e superficie), e o EET junta
//! e mostra, no mapa e no 3D (`render3d`, com o `Renderer` dela para
//! malha, chunks, props e camera, e passe proprio para a agua da
//! Ishtar). O campo `water` do `.bin` e so gabarito de teste: entra
//! na concordancia medida, nunca na agua apresentada.
//!
//! O que e proposta do EET: a composicao das camadas, o protocolo
//! local servidor para cliente, a fixture sintetica de teste e o
//! laco de janela do `jogar3d` espelhando os controles dela, porque
//! o app dela nao expoe injecao de textura nem props locais.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::Instant;

use enki::terrain::scatter::{species_height, species_kind, species_name, Kind, Prop};
use enki::terrain::{Params, World};
use ishtar::{
    Astronomia, CamposEnki, EstadoAstronomia, GeneroNuvem, MarcaArvore, Mecanismo, Pedido,
    SuperficieAgua, TempoAtmosferico, Textura, Tipo,
};

pub mod render3d;
pub mod streaming;

// ---------------------------------------------------------------- mundo

/// Mundo carregado de um `.bin` do Enki.
///
/// Formato real, lido em `persist.rs` do Enki: assinatura `TMNKWRLD`,
/// formato u32 igual a 2, chave u64, grade `n` u64, `world` f32 e
/// `sea` f32 em metros, depois cinco vetores f32 little-endian
/// (`height`, `water`, `river`, `temp`, `humid`), cor RGB por celula
/// e mascara u8. Cabecalho de 36 bytes, indice `j * n + i`.
pub struct Mundo {
    pub n: usize,
    pub mundo_m: f32,
    pub mar_m: f32,
    pub chave: u64,
    pub height: Vec<f32>,
    /// Campo `water` do `.bin`: gabarito de teste da concordancia,
    /// nunca entrada da agua da Ishtar.
    pub water: Vec<f32>,
    pub river: Vec<f32>,
    pub temp: Vec<f32>,
    pub humid: Vec<f32>,
    pub color: Vec<[u8; 3]>,
    pub mask: Vec<u8>,
}

const ASSINATURA: &[u8; 8] = b"TMNKWRLD";
const FORMATO: u32 = 2;
const CABECALHO: usize = 36;

impl Mundo {
    pub fn celula_m(&self) -> f32 {
        self.mundo_m / (self.n as f32 - 1.0)
    }
    pub fn idx(&self, i: usize, j: usize) -> usize {
        j * self.n + i
    }
    /// Terra seca pelo campo de teste `water`. So estatistica de
    /// conferencia, nao manda em nada apresentado.
    pub fn terra_seca_teste(&self) -> usize {
        (0..self.n * self.n)
            .filter(|&k| {
                self.mask[k] == 1 && self.height[k] > self.mar_m && self.height[k] >= self.water[k]
            })
            .count()
    }
    /// Celulas com agua pelo campo de teste `water`, gabarito da
    /// concordancia com a superficie da Ishtar.
    pub fn agua_teste(&self) -> usize {
        (0..self.n * self.n)
            .filter(|&k| self.mask[k] == 1 && self.water[k] > self.height[k])
            .count()
    }
}

fn u32_em(dados: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([dados[o], dados[o + 1], dados[o + 2], dados[o + 3]])
}
fn u64_em(dados: &[u8], o: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&dados[o..o + 8]);
    u64::from_le_bytes(a)
}

/// Carrega um `.bin` especifico do Enki, com as mesmas validacoes do
/// `load_file` dele: assinatura, formato, grade e tamanho exato do
/// arquivo contra a grade declarada. Erro limpo, sem panic.
pub fn carregar_bin(caminho: &Path) -> Result<Mundo, String> {
    let dados = std::fs::read(caminho)
        .map_err(|e| format!("nao consegui ler {}: {e}", caminho.display()))?;
    carregar_bin_bytes(&dados)
}

pub fn carregar_bin_bytes(dados: &[u8]) -> Result<Mundo, String> {
    if dados.len() < CABECALHO {
        return Err("arquivo menor que o cabecalho".to_string());
    }
    if &dados[0..8] != ASSINATURA {
        return Err("nao e um mundo do Enki (assinatura invalida)".to_string());
    }
    let formato = u32_em(dados, 8);
    if formato != FORMATO {
        return Err(format!("formato {formato} nao suportado (esperado {FORMATO})"));
    }
    let chave = u64_em(dados, 12);
    let n = u64_em(dados, 20) as usize;
    if !(2..=65_535).contains(&n) {
        return Err(format!("grade invalida no cabecalho: {n}"));
    }
    let nn = n.checked_mul(n).ok_or("grade grande demais")?;
    let esperado = CABECALHO + nn * 4 * 5 + nn * 3 + nn;
    if dados.len() != esperado {
        return Err(format!(
            "tamanho do arquivo nao confere com a grade {n}x{n} (truncado ou de outra versao)"
        ));
    }
    let mundo_m = f32::from_bits(u32_em(dados, 28));
    let mar_m = f32::from_bits(u32_em(dados, 32));
    let mut pos = CABECALHO;
    let campo = |pos: &mut usize| -> Vec<f32> {
        let mut v = Vec::with_capacity(nn);
        for k in 0..nn {
            v.push(f32::from_bits(u32_em(dados, *pos + k * 4)));
        }
        *pos += nn * 4;
        v
    };
    let height = campo(&mut pos);
    let water = campo(&mut pos);
    let river = campo(&mut pos);
    let temp = campo(&mut pos);
    let humid = campo(&mut pos);
    let mut color = Vec::with_capacity(nn);
    for k in 0..nn {
        color.push([dados[pos + k * 3], dados[pos + k * 3 + 1], dados[pos + k * 3 + 2]]);
    }
    pos += nn * 3;
    let mask = dados[pos..pos + nn].to_vec();
    Ok(Mundo {
        n,
        mundo_m,
        mar_m,
        chave,
        height,
        water,
        river,
        temp,
        humid,
        color,
        mask,
    })
}

/// Grava um mundo no formato real do Enki. Serve para a fixture do
/// EET e para ida e volta do formato no smoke.
pub fn gravar_bin(mundo: &Mundo, caminho: &Path) -> Result<(), String> {
    let mut out = Vec::new();
    out.extend_from_slice(ASSINATURA);
    out.extend_from_slice(&FORMATO.to_le_bytes());
    out.extend_from_slice(&mundo.chave.to_le_bytes());
    out.extend_from_slice(&(mundo.n as u64).to_le_bytes());
    out.extend_from_slice(&mundo.mundo_m.to_le_bytes());
    out.extend_from_slice(&mundo.mar_m.to_le_bytes());
    for campo in [&mundo.height, &mundo.water, &mundo.river, &mundo.temp, &mundo.humid] {
        for v in campo {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    for c in &mundo.color {
        out.extend_from_slice(c);
    }
    out.extend_from_slice(&mundo.mask);
    std::fs::write(caminho, out).map_err(|e| format!("nao consegui gravar {}: {e}", caminho.display()))
}

// ---------------------------------------------------------------- ruido

/// Hash deterministico 0..1, exposto para a fixture grande em
/// streaming usar a mesma realizacao de ruido.
pub fn hash01_publico(semente: i64, x: i64, y: i64) -> f64 {
    hash01(semente, x, y)
}

fn hash01(semente: i64, x: i64, y: i64) -> f64 {
    let mut h = (semente as u64) ^ 0x9E37_79B9_7F4A_7C15;
    h ^= (x as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= (y as u64).wrapping_mul(0x2545_F491_4F6C_DD1D);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 32;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

fn ruido_valor(semente: i64, x: f64, y: f64) -> f64 {
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let suave = |t: f64| t * t * (3.0 - 2.0 * t);
    let (u, v) = (suave(fx), suave(fy));
    let a = hash01(semente, x0, y0);
    let b = hash01(semente, x0 + 1, y0);
    let c = hash01(semente, x0, y0 + 1);
    let d = hash01(semente, x0 + 1, y0 + 1);
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}

fn fbm(semente: i64, x: f64, y: f64, oitavas: u32) -> f64 {
    let mut soma = 0.0;
    let mut amp = 0.5;
    let mut freq = 1.0;
    let mut norma = 0.0;
    for o in 0..oitavas {
        soma += amp * ruido_valor(semente + o as i64 * 101, x * freq, y * freq);
        norma += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    soma / norma
}

/// Fixture sintetica no formato real do `.bin` do Enki, gerada pelo
/// EET para teste sem depender de um mundo pronto. Nao e saida do
/// Enki: relevo, clima e rio aqui sao proposta simples do EET. Para
/// testar mundo de verdade, abra um `.bin` gerado pelo Enki.
pub fn fixture(semente: i64, n: usize) -> Mundo {
    let mundo_m = 12_000.0f32;
    let mar_m = 0.0f32;
    let nn = n * n;
    let mut height = vec![0f32; nn];
    let mut water = vec![0f32; nn];
    let mut river = vec![0f32; nn];
    let mut temp = vec![0f32; nn];
    let mut humid = vec![0f32; nn];
    let mut color = vec![[0u8; 3]; nn];
    let mut mask = vec![0u8; nn];
    for j in 0..n {
        for i in 0..n {
            let k = j * n + i;
            let (u, v) = (i as f64 / (n - 1) as f64, j as f64 / (n - 1) as f64);
            let (dx, dy) = (u - 0.5, v - 0.5);
            let raio = (dx * dx + dy * dy).sqrt() * 2.0;
            mask[k] = if raio <= 0.98 { 1 } else { 0 };
            let relevo = fbm(semente, u * 6.0, v * 6.0, 6);
            let detalhe = fbm(semente + 7, u * 24.0, v * 24.0, 4);
            let queda = (1.0 - raio * raio).max(0.0);
            let h = (relevo * 0.75 + detalhe * 0.25 - 0.42) * 2600.0 * queda - 120.0 * raio;
            height[k] = h as f32;
            // rio simples: faixa sinuosa descendo do centro para o sul
            let centro_rio = 0.5 + 0.12 * ((v * 9.0).sin());
            let dist_rio = (u - centro_rio).abs();
            let rio = if h > 0.0 && dist_rio < 0.006 {
                (1.0 - dist_rio / 0.006) as f32
            } else {
                0.0
            };
            river[k] = rio;
            water[k] = if h < 0.0 {
                0.0
            } else if rio > 0.3 {
                h as f32 - 1.0
            } else {
                h as f32
            };
            let t = (0.78 - (h.max(0.0) / 2200.0) * 0.55 - v * 0.18
                + (fbm(semente + 21, u * 3.0, v * 3.0, 3) - 0.5) * 0.16)
                .clamp(0.0, 1.0);
            temp[k] = t as f32;
            let um = (0.35 + queda * 0.35 + (fbm(semente + 33, u * 4.0, v * 4.0, 3) - 0.5) * 0.4
                + rio as f64 * 0.25)
                .clamp(0.0, 1.0);
            humid[k] = um as f32;
            color[k] = cor_bioma(h as f32, t as f32, um as f32, rio);
        }
    }
    Mundo {
        n,
        mundo_m,
        mar_m,
        chave: semente as u64,
        height,
        water,
        river,
        temp,
        humid,
        color,
        mask,
    }
}

fn cor_bioma(h: f32, t: f32, um: f32, rio: f32) -> [u8; 3] {
    if h < 0.0 {
        return [24, 62, 110];
    }
    if rio > 0.3 {
        return [42, 96, 150];
    }
    if h > 1500.0 {
        return [235, 238, 242];
    }
    if h < 25.0 {
        return [214, 196, 140];
    }
    let verde = (70.0 + um * 90.0) as u8;
    let vermelho = (120.0 - um * 60.0 + t * 30.0) as u8;
    [vermelho, verde, 52]
}

// ---------------------------------------------------------------- scatter dela

/// Monta o `World` do Enki a partir do mundo carregado ou da fixture,
/// campo a campo, sem reinterpretar nada: e esse mundo que o scatter
/// real dela e o render dela consomem.
pub fn mundo_enki(mundo: &Mundo) -> World {
    World {
        n: mundo.n,
        world: mundo.mundo_m,
        sea: mundo.mar_m,
        height: mundo.height.clone(),
        water: mundo.water.clone(),
        river: mundo.river.clone(),
        temp: mundo.temp.clone(),
        humid: mundo.humid.clone(),
        color: mundo.color.clone(),
        mask: mundo.mask.clone(),
    }
}

// ---------------------------------------------------------------- camadas

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Camada {
    Tipo,
    Iluminacao,
    Agua,
    Ceu,
    Arvores,
    Composto,
    Sombra,
    Fluxo,
}

impl Camada {
    pub fn nome(self) -> &'static str {
        match self {
            Camada::Tipo => "tipo",
            Camada::Iluminacao => "iluminacao",
            Camada::Agua => "agua",
            Camada::Ceu => "ceu",
            Camada::Arvores => "arvores",
            Camada::Composto => "composto",
            Camada::Sombra => "sombra",
            Camada::Fluxo => "fluxo",
        }
    }
    pub fn de_nome(nome: &str) -> Option<Camada> {
        match nome {
            "tipo" => Some(Camada::Tipo),
            "iluminacao" => Some(Camada::Iluminacao),
            "agua" => Some(Camada::Agua),
            "ceu" => Some(Camada::Ceu),
            "arvores" => Some(Camada::Arvores),
            "composto" => Some(Camada::Composto),
            "sombra" => Some(Camada::Sombra),
            "fluxo" => Some(Camada::Fluxo),
            _ => None,
        }
    }
    pub fn todas() -> [Camada; 8] {
        [
            Camada::Tipo,
            Camada::Iluminacao,
            Camada::Agua,
            Camada::Ceu,
            Camada::Arvores,
            Camada::Composto,
            Camada::Sombra,
            Camada::Fluxo,
        ]
    }
}

/// Parametros declarados do sol do mundo, nao de um lugar real:
/// latitude em graus e dia do ano para a conta esferica da Ishtar,
/// declinacao pela formula do especialista. Dia 80 em latitude
/// -20: nasce perto das 6h, culmina a 70,5 graus para o norte ao
/// meio-dia e se poe perto das 18h, noite com elevacao negativa.
/// Trocar o mundo e trocar estes dois numeros. Pergunta aberta
/// para a Haruna: nivel de precisao que ela exige e o que sera
/// avaliado, registrado nos docs.
pub const LAT_SOL_GRAUS: f64 = -20.0;
pub const DIA_SOL: i32 = 80;

/// Hora solar para elevacao e azimute, angulo horario esferico no
/// Fortran da Ishtar com os parametros declarados acima.
pub fn sol_da_hora(hora: f32) -> (f32, f32) {
    ishtar::sol_posicao_dia(hora as f64, LAT_SOL_GRAUS, DIA_SOL, 0.0, 0.0, false)
}

/// Matriz de confusao da agua da Ishtar contra o gabarito de teste.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConcordanciaAgua {
    pub verdadeiros_positivos: usize,
    pub falsos_positivos: usize,
    pub falsos_negativos: usize,
    pub verdadeiros_negativos: usize,
}

impl ConcordanciaAgua {
    pub fn precisao(&self) -> f64 {
        let d = self.verdadeiros_positivos + self.falsos_positivos;
        if d == 0 { 0.0 } else { self.verdadeiros_positivos as f64 / d as f64 }
    }
    pub fn revocacao(&self) -> f64 {
        let d = self.verdadeiros_positivos + self.falsos_negativos;
        if d == 0 { 0.0 } else { self.verdadeiros_positivos as f64 / d as f64 }
    }
    pub fn acuracia(&self) -> f64 {
        let total = self.verdadeiros_positivos + self.falsos_positivos
            + self.falsos_negativos + self.verdadeiros_negativos;
        if total == 0 {
            0.0
        } else {
            (self.verdadeiros_positivos + self.verdadeiros_negativos) as f64 / total as f64
        }
    }
    pub fn iou(&self) -> f64 {
        let d = self.verdadeiros_positivos + self.falsos_positivos + self.falsos_negativos;
        if d == 0 { 0.0 } else { self.verdadeiros_positivos as f64 / d as f64 }
    }
}

/// Servidor embutido do EET: guarda o mundo, a semente, a hora do sol,
/// os props do scatter real do Enki e o mecanismo da Ishtar com cache.
/// O cliente pede camada, o servidor calcula e devolve o pacote
/// pronto, igual ao desenho do Temenanki-Server futuro, so que no
/// mesmo processo ou em loopback. Espalhamento nao mora aqui: quem
/// decide onde cada prop nasce e o `scatter` dela.
/// Escurece a textura pela visibilidade do sol, ambiente azulado
/// na sombra. A direta ja vem multiplicada no Fortran; aqui entra
/// a parte das copas que o gerar_campos nao conhece.
/// Visibilidade com a intensidade do sol principal da efemeride:
/// a direta escala pela intensidade ja descontado o eclipse, com
/// piso de ambiente maior para a noite de lua e estrelas nao virar
/// preto. Sem astronomia, os fatores sao os de antes, exatos.
fn aplicar_vis_luz(tex: &mut Textura, vis: &[f32], intensidade: Option<f32>) {
    let (ambiente, direta, amb_azul, dir_azul) = match intensidade {
        None => (0.45, 0.55, 0.65, 0.35),
        Some(i) => (0.32, 0.68 * i.clamp(0.0, 1.25), 0.55, 0.45 * i.clamp(0.0, 1.25)),
    };
    for (k, &v) in vis.iter().enumerate() {
        if k * 4 + 2 >= tex.rgba.len() {
            break;
        }
        let v = v.clamp(0.0, 1.0);
        let f = (ambiente + direta * v).min(1.0);
        tex.rgba[k * 4] = (tex.rgba[k * 4] as f32 * f) as u8;
        tex.rgba[k * 4 + 1] = (tex.rgba[k * 4 + 1] as f32 * f) as u8;
        tex.rgba[k * 4 + 2] =
            (tex.rgba[k * 4 + 2] as f32 * (amb_azul + dir_azul * v).min(1.0)) as u8;
    }
}

pub struct Servidor {
    pub mundo: Mundo,
    pub semente: i64,
    pub hora: f32,
    /// Genero de nuvem do ceu fisico da Ishtar.
    pub genero_nuvem: GeneroNuvem,
    /// Tempo atmosferico do ceu, quando o genero e Tempo.
    pub tempo_atm: Option<TempoAtmosferico>,
    /// Astronomia do ceu da Ishtar: com preset ativo, a efemeride
    /// manda no panorama e o sol principal alimenta sombra e
    /// iluminacao. Sem ela, o caminho e o de antes, hora e sol
    /// esferico declarado.
    pub astronomia: Option<Astronomia>,
    /// Estado da efemeride em cache, chaveado pelo valor exato da
    /// astronomia: trocar t ou fase invalida sozinho.
    estado_astro: Option<(Astronomia, EstadoAstronomia)>,
    mecanismo: Mecanismo,
    /// Mundo no tipo dela, o mesmo que o scatter e o render consomem.
    pub mundo_enki: World,
    /// Props do scatter real dela, arvores, arbustos, pedras, gramineas
    /// e animais, na ordem que ela devolveu.
    pub props: Vec<Prop>,
    /// Superficie de agua decidida pela Ishtar, sem o campo `water`.
    pub superficie: SuperficieAgua,
    /// Fluxo da agua da Ishtar em m/s por celula, calculado uma vez.
    pub fluxo: ishtar::FluxoAgua,
    /// Quedas dagua detectadas pela Ishtar, maior vazao primeiro.
    pub quedas: Vec<ishtar::Queda>,
    /// Tempo de animacao da agua em segundos, avanca na interface
    /// e no 3D sem recalcular superficie nem fluxo.
    pub tempo_animacao: f32,
    pub vento_dir: f32,
    pub vento_forca: f32,
    pub altura_onda: f32,
    /// Cache de sombra por (lado, chave do sol): hora quantizada
    /// em 0,1 h no caminho antigo, hash da astronomia com t e fase
    /// quantizados no caminho da efemeride.
    sombra_cache: HashMap<(usize, u64), Vec<f32>>,
    /// Campos amostrados por lado de preview, montados uma vez e
    /// reaproveitados a cada mudanca de hora, genero ou camada. E o
    /// que tira o preview ao vivo do caminho de grade cheia.
    preview_cache: HashMap<usize, CamposPreview>,
    /// Overlay de arvores por (lado, seed): desenhar 110 mil marcas
    /// a cada mudanca de hora era custo repetido sem mudanca visual.
    overlay_cache: HashMap<(usize, i64), Textura>,
}

/// Campos do mundo amostrados numa grade menor, para preview.
struct CamposPreview {
    n: usize,
    height: Vec<f32>,
    river: Vec<f32>,
    temp: Vec<f32>,
    humid: Vec<f32>,
    mask: Vec<u8>,
    color: Vec<[u8; 3]>,
    profundidade: Vec<f32>,
    fluxo_vx: Vec<f32>,
    fluxo_vy: Vec<f32>,
}

impl Servidor {
    pub fn novo(mundo: Mundo, semente: i64, hora: f32) -> Servidor {
        let t0 = Instant::now();
        let mundo_enki = mundo_enki(&mundo);
        let t_clone = t0.elapsed();
        let params = Params {
            seed: semente as u32,
            n: mundo.n,
            world: mundo.mundo_m,
            sea: mundo.mar_m,
            ..Params::default()
        };
        let t1 = Instant::now();
        let props = enki::terrain::scatter::scatter(&mundo_enki, &params);
        let t_scatter = t1.elapsed();
        let campos = CamposEnki {
            n: mundo.n,
            mundo_m: mundo.mundo_m as f64,
            mar_m: mundo.mar_m as f64,
            height: &mundo.height,
            river: &mundo.river,
            temp: &mundo.temp,
            humid: &mundo.humid,
            mask: &mundo.mask,
        };
        let t2 = Instant::now();
        let superficie = ishtar::superficie_agua(&campos)
            .expect("superficie de agua da Ishtar sobre o mundo carregado");
        let t_fluxo = Instant::now();
        let fluxo = ishtar::fluxo_agua(&campos, &superficie)
            .expect("fluxo de agua da Ishtar sobre o mundo carregado");
        println!(
            "fluxo agua Ishtar: maxima {:.2} m/s, media molhada {:.3} m/s, {:.1} ms",
            fluxo.maxima(),
            fluxo.media_molhada(&superficie.profundidade),
            t_fluxo.elapsed().as_secs_f64() * 1000.0
        );
        let t_quedas = Instant::now();
        let quedas = ishtar::detectar_quedas(&campos, &superficie, &fluxo, 4096)
            .expect("quedas da Ishtar sobre o mundo carregado");
        println!(
            "quedas dagua Ishtar: {} bordas, vazao total {:.1} m3/s, maior {:.1} m3/s, {:.1} ms",
            quedas.len(),
            quedas.iter().map(|q| q.vazao as f64).sum::<f64>(),
            quedas.first().map(|q| q.vazao).unwrap_or(0.0),
            t_quedas.elapsed().as_secs_f64() * 1000.0
        );
        println!(
            "tempo servidor: clone campos {:.1} ms, scatter {} props {:.1} ms, superficie agua {:.1} ms",
            t_clone.as_secs_f64() * 1000.0,
            props.len(),
            t_scatter.as_secs_f64() * 1000.0,
            t2.elapsed().as_secs_f64() * 1000.0
        );
        Servidor {
            mundo,
            semente,
            hora,
            genero_nuvem: GeneroNuvem::Cumulus,
            tempo_atm: None,
            astronomia: None,
            estado_astro: None,
            mecanismo: Mecanismo::novo(),
            mundo_enki,
            props,
            superficie,
            fluxo,
            quedas,
            tempo_animacao: 0.0,
            vento_dir: 35.0,
            vento_forca: 6.0,
            altura_onda: 0.35,
            sombra_cache: HashMap::new(),
            preview_cache: HashMap::new(),
            overlay_cache: HashMap::new(),
        }
    }

    /// Troca seed, hora e genero sem recarregar o mundo. Seed nova
    /// refaz so o scatter dela, que e a parte cara medida; hora e
    /// genero sao so campos. Devolve o tempo do scatter, se houve.
    pub fn atualizar(&mut self, semente: i64, hora: f32, genero: GeneroNuvem) -> f64 {
        self.hora = hora;
        self.genero_nuvem = genero;
        if semente == self.semente {
            return 0.0;
        }
        self.semente = semente;
        let t = Instant::now();
        let params = Params {
            seed: semente as u32,
            n: self.mundo.n,
            world: self.mundo.mundo_m,
            sea: self.mundo.mar_m,
            ..Params::default()
        };
        self.props = enki::terrain::scatter::scatter(&self.mundo_enki, &params);
        t.elapsed().as_secs_f64() * 1000.0
    }

    /// Estado da efemeride, calculado uma vez por valor de
    /// astronomia e reaproveitado por ceu, sombra e iluminacao.
    pub fn estado_astronomia(&mut self) -> Result<Option<&EstadoAstronomia>, String> {
        let Some(astro) = self.astronomia else {
            return Ok(None);
        };
        let atual = matches!(&self.estado_astro, Some((a, _)) if *a == astro);
        if !atual {
            let estado = ishtar::definir_astronomia(&astro)?;
            self.estado_astro = Some((astro, estado));
        }
        Ok(self.estado_astro.as_ref().map(|(_, e)| e))
    }

    /// Sol que ilumina e sombreia: sem astronomia, o sol esferico
    /// da hora sem intensidade, caminho antigo intacto. Com
    /// astronomia, o sol principal da efemeride, maior intensidade
    /// ja descontado o eclipse, com elevacao e azimute dele e a
    /// intensidade relativa ao sol de referencia da Ishtar
    /// (E_SOL igual a 20 no nucleo, L igual a 1 a 1 UA vale 1
    /// aqui). O segundo sol entra no ceu e na atmosfera da Ishtar;
    /// a sombra do terreno segue uma direcao so, a do principal,
    /// declarado.
    pub fn sol_atual(&mut self) -> Result<(f32, f32, Option<f32>), String> {
        if self.astronomia.is_none() {
            let (elev, azim) = sol_da_hora(self.hora);
            return Ok((elev, azim, None));
        }
        let estado = self.estado_astronomia()?.expect("astronomia ativa");
        let principal = estado
            .sois
            .iter()
            .max_by(|a, b| a.intensidade.total_cmp(&b.intensidade))
            .ok_or("efemeride sem sol")?;
        Ok((
            principal.elevacao_rad as f32,
            principal.azimute_rad as f32,
            Some((principal.intensidade / 20.0) as f32),
        ))
    }

    fn campos_preview(&mut self, lado: usize) -> &CamposPreview {
        if !self.preview_cache.contains_key(&lado) {
            let n = self.mundo.n;
            let amostra = |campo: &[f32]| -> Vec<f32> {
                let mut v = Vec::with_capacity(lado * lado);
                for j in 0..lado {
                    let jj = (j * n / lado).min(n - 1);
                    for i in 0..lado {
                        let ii = (i * n / lado).min(n - 1);
                        v.push(campo[jj * n + ii]);
                    }
                }
                v
            };
            let mut mask = Vec::with_capacity(lado * lado);
            let mut color = Vec::with_capacity(lado * lado);
            for j in 0..lado {
                let jj = (j * n / lado).min(n - 1);
                for i in 0..lado {
                    let ii = (i * n / lado).min(n - 1);
                    mask.push(self.mundo.mask[jj * n + ii]);
                    color.push(self.mundo.color[jj * n + ii]);
                }
            }
            let campos = CamposPreview {
                n: lado,
                height: amostra(&self.mundo.height),
                river: amostra(&self.mundo.river),
                temp: amostra(&self.mundo.temp),
                humid: amostra(&self.mundo.humid),
                mask,
                color,
                profundidade: amostra(&self.superficie.profundidade),
                fluxo_vx: amostra(&self.fluxo.vx),
                fluxo_vy: amostra(&self.fluxo.vy),
            };
            self.preview_cache.insert(lado, campos);
        }
        self.preview_cache.get(&lado).unwrap()
    }

    fn overlay_arvores(&mut self, lado: usize) -> Textura {
        let chave = (lado, self.semente);
        if let Some(t) = self.overlay_cache.get(&chave) {
            return t.clone();
        }
        let escala = lado as f64 / self.mundo.n as f64;
        let marcas: Vec<MarcaArvore> = self
            .marcas_arvores()
            .into_iter()
            .map(|m| MarcaArvore {
                i: ((m.i as f64 * escala) as usize).min(lado - 1),
                j: ((m.j as f64 * escala) as usize).min(lado - 1),
                especie: m.especie,
                escala: m.escala,
            })
            .collect();
        let base = Textura {
            pedido: Pedido::novo(Tipo::Classificacao, self.semente, lado as u32, lado as u32),
            rgba: vec![0u8; lado * lado * 4],
            tempo_geracao: std::time::Duration::ZERO,
        };
        let overlay = ishtar::desenhar_arvores(base, &marcas, false);
        self.overlay_cache.insert(chave, overlay.clone());
        overlay
    }


    /// Visibilidade do sol na grade pedida, com cache por lado e
    /// hora quantizada em 0,1 h: arrastar o slider nao recalcula a
    /// varredura a cada passo fino, e a sombra longa vem da regiao
    /// inteira dos campos amostrados, nao de um raio curto.
    pub fn sombra(&mut self, lado: usize) -> Result<Vec<f32>, String> {
        let chave_sol = match &self.astronomia {
            // t em 0,001 dia e fase em 0,01 rad: arrastar o controle
            // de tempo nao recalcula a varredura a cada passo fino
            Some(a) => {
                let mut q = *a;
                q.t_dias = (q.t_dias * 1000.0).round() / 1000.0;
                q.fase_rotacao_rad = (q.fase_rotacao_rad * 100.0).round() / 100.0;
                ishtar::fnv1a64(format!("astro{q:?}").as_bytes())
            }
            None => ishtar::fnv1a64(
                format!("hora{}", (self.hora * 10.0).round() as i32).as_bytes(),
            ),
        };
        let chave = (lado, chave_sol);
        if let Some(v) = self.sombra_cache.get(&chave) {
            return Ok(v.clone());
        }
        let (elev, azim, _) = self.sol_atual()?;
        let mundo_m = self.mundo.mundo_m as f64;
        let mar_m = self.mundo.mar_m as f64;
        let vis = if lado == self.mundo.n {
            ishtar::sombra_solar(&self.campos(), elev, azim)?
        } else {
            let cp = self.campos_preview(lado);
            let campos = CamposEnki {
                n: cp.n,
                mundo_m,
                mar_m,
                height: &cp.height,
                river: &cp.river,
                temp: &cp.temp,
                humid: &cp.humid,
                mask: &cp.mask,
            };
            ishtar::sombra_solar(&campos, elev, azim)?
        };
        let mut vis = vis;
        // Copas das arvores do scatter dela ocluem com transmitancia
        // de folhagem, buckets de chunk no Fortran e cache por hora
        // e lado aqui: voo nao recalcula sombra por quadro.
        // M adaptativo: no maximo cerca de 12 mil copas por chamada,
        // amostra deterministica pelo indice, para o voo nao pagar
        // a floresta inteira a cada hora.
        let total_arvores = self.total_arvores().max(1);
        let passo_copa = (total_arvores / 12_000).max(1);
        let copas: Vec<ishtar::Copa> = self
            .arvores()
            .step_by(passo_copa)
            .map(|q| {
                let altura = species_height(q.species) * q.scale;
                ishtar::Copa {
                    x: q.x,
                    y: self.mundo_enki.ground_at(q.x, q.z) + altura * 0.75,
                    z: q.z,
                    raio: (altura * 0.32).max(1.5),
                }
            })
            .collect();
        if lado == self.mundo.n {
            ishtar::sombra_copas(&self.campos(), &copas, elev, azim, &mut vis)?;
        } else {
            let cp = self.campos_preview(lado);
            let campos = CamposEnki {
                n: cp.n,
                mundo_m,
                mar_m,
                height: &cp.height,
                river: &cp.river,
                temp: &cp.temp,
                humid: &cp.humid,
                mask: &cp.mask,
            };
            ishtar::sombra_copas(&campos, &copas, elev, azim, &mut vis)?;
        }
        self.sombra_cache.insert(chave, vis.clone());
        Ok(vis)
    }

    fn textura_sombra(&mut self, lado: usize, base: Textura) -> Result<Textura, String> {
        let vis = self.sombra(lado)?;
        let mut tex = base;
        for k in 0..lado * lado {
            let v = vis.get(k).copied().unwrap_or(1.0).clamp(0.0, 1.0);
            // sombra azulada de ambiente, sol pleno mantem a cor
            let f = 0.25 + 0.75 * v;
            tex.rgba[k * 4] = (tex.rgba[k * 4] as f32 * f) as u8;
            tex.rgba[k * 4 + 1] = (tex.rgba[k * 4 + 1] as f32 * f) as u8;
            tex.rgba[k * 4 + 2] =
                (tex.rgba[k * 4 + 2] as f32 * (0.45 + 0.55 * v)).min(255.0) as u8;
        }
        Ok(tex)
    }

    fn textura_fluxo(semente: i64, lado: usize, vx: &[f32], vy: &[f32], prof: &[f32], tempo: f32, vento_dir: f32, vento_forca: f32) -> Textura {
        let mut rgba = vec![0u8; lado * lado * 4];
        for k in 0..lado * lado {
            let (mut r, mut g, mut b) = (24u8, 28u8, 34u8);
            if prof.get(k).copied().unwrap_or(0.0) > 0.05 {
                // Escoamento mais deriva de vento onde a vazao e
                // fraca: lago e mar tambem se movem, rio manda.
                let (wx, wy) = (vento_dir.to_radians().cos(), vento_dir.to_radians().sin());
                let deriva = (0.15 + vento_forca * 0.08) * (1.0 - (vx[k]*vx[k]+vy[k]*vy[k]).sqrt().min(2.0)/2.0);
                let (x, y) = (vx[k] + wx * deriva, vy[k] + wy * deriva);
                let vel = (x * x + y * y).sqrt();
                // Espuma irregular advectada por ruido, sem listra
                // de seno: amostra o ruido atras no tempo ao longo
                // da velocidade local.
                let (px, py) = ((k % lado) as f32, (k / lado) as f32);
                let ruido = |qx: f32, qy: f32| -> f32 {
                    let hash = |ix: i32, iy: i32| -> f32 {
                        let mut h = (ix as u64).wrapping_mul(0x9E3779B97F4A7C15) ^ (iy as u64).wrapping_mul(0xC2B2AE3D27D4EB4F);
                        h ^= h >> 29; h = h.wrapping_mul(0xBF58476D1CE4E5B9); h ^= h >> 32;
                        (h % 10000) as f32 / 10000.0
                    };
                    let (ix, iy) = (qx.floor() as i32, qy.floor() as i32);
                    let (fx, fy) = (qx - ix as f32, qy - iy as f32);
                    let (ux, uy) = (fx*fx*(3.0-2.0*fx), fy*fy*(3.0-2.0*fy));
                    let a = hash(ix, iy) + (hash(ix+1, iy)-hash(ix, iy))*ux;
                    let b = hash(ix, iy+1) + (hash(ix+1, iy+1)-hash(ix, iy+1))*ux;
                    a + (b-a)*uy
                };
                let qx = (px - x * tempo * 2.0) * 0.16;
                let qy = (py - y * tempo * 2.0) * 0.16;
                let listra = ((ruido(qx, qy)*0.65 + ruido(qx*2.3+7.0, qy*2.3+3.0)*0.35) - 0.45).max(0.0) * 1.8;
                // direcao em cor, magnitude em brilho: leste vermelho,
                // sul verde, velocidade satura em 3 m/s
                let t = (vel / 3.0).clamp(0.0, 1.0);
                r = (30.0 + 225.0 * t * (0.5 + 0.5 * x / vel.max(1e-6))) as u8;
                g = (60.0 + 195.0 * t * (0.5 + 0.5 * y / vel.max(1e-6))) as u8;
                b = (90.0 + 120.0 * (1.0 - t)) as u8;
                if vel < 0.02 {
                    r = 30; g = 70; b = 110;
                }
                let espuma = (listra * (0.35 + (vel / 1.5).clamp(0.0, 1.0)) * 120.0).min(180.0) as u8;
                r = r.saturating_add(espuma);
                g = g.saturating_add(espuma);
                b = b.saturating_add(espuma);
            }
            rgba[k * 4] = r; rgba[k * 4 + 1] = g; rgba[k * 4 + 2] = b;
            rgba[k * 4 + 3] = 255;
        }
        Textura {
            pedido: Pedido::novo(Tipo::Agua, semente, lado as u32, lado as u32),
            rgba,
            tempo_geracao: std::time::Duration::ZERO,
        }
    }

    /// Camada de preview em resolucao adaptativa: campos amostrados
    /// em `lado`, ceu em metade disso, marcas escaladas. E o caminho
    /// da interface ao vivo; `camada` continua grade cheia.
    pub fn camada_preview(&mut self, camada: Camada, lado: usize) -> Result<Textura, String> {
        self.camada_preview_tempo(camada, lado, self.tempo_animacao)
    }

    /// Camada de preview num tempo de animacao dado: agua e fluxo
    /// andam com a vazao, o resto nao muda. E o caminho da
    /// sequencia de quadros e do timer da interface.
    pub fn camada_preview_tempo(&mut self, camada: Camada, lado: usize, tempo: f32) -> Result<Textura, String> {
        let lado = lado.clamp(64, 2048);
        if camada == Camada::Ceu {
            return self.textura_ceu(192, 96);
        }
        let (elev, azim, intensidade) = self.sol_atual()?;
        // agua de preview pelo mecanismo, com cache por seed e hora
        let agua = if matches!(camada, Camada::Agua | Camada::Composto) {
            let mut pedido = Pedido::novo(Tipo::Agua, self.semente, lado as u32, lado as u32);
            // sol e tempo quantizados em meia hora: arrastar o
            // slider nao regenera a textura de agua a cada 0,1 h.
            // Com astronomia, o pedido leva a efemeride inteira e a
            // chave do cache da Ishtar cobre t e fase exatos.
            let hora_q = (self.hora * 2.0).round() / 2.0;
            let (elev_q, azim_q) = if self.astronomia.is_some() {
                (elev, azim)
            } else {
                sol_da_hora(hora_q)
            };
            pedido.sol_elev = elev_q;
            pedido.sol_azim = azim_q;
            pedido.astronomia = self.astronomia;
            // tempo de animacao, nao a hora: a textura de agua anda
            // a cada quadro do timer sem regenerar superficie.
            pedido.tempo = tempo;
            Some(self.mecanismo.atender(pedido)?.0)
        } else {
            None
        };
        let overlay = if matches!(camada, Camada::Arvores | Camada::Composto) {
            Some(self.overlay_arvores(lado))
        } else {
            None
        };
        let aplicar_overlay = |mut base: Textura, overlay: &Textura| -> Textura {
            for k in 0..lado * lado {
                if overlay.rgba[k * 4 + 3] > 0 {
                    base.rgba[k * 4..k * 4 + 4]
                        .copy_from_slice(&overlay.rgba[k * 4..k * 4 + 4]);
                }
            }
            base
        };
        let mundo_m = self.mundo.mundo_m as f64;
        let mar_m = self.mundo.mar_m as f64;
        let semente = self.semente;
        // Sombra com copas em cache por hora e lado, aplicada ao
        // composto e a iluminacao do preview sem custo por quadro.
        let vis_sombra = if matches!(camada, Camada::Composto | Camada::Iluminacao) {
            Some(self.sombra(lado)?)
        } else {
            None
        };
        let cp = self.campos_preview(lado);
        let campos = CamposEnki {
            n: cp.n,
            mundo_m,
            mar_m,
            height: &cp.height,
            river: &cp.river,
            temp: &cp.temp,
            humid: &cp.humid,
            mask: &cp.mask,
        };
        let misturar = |mut base: Textura, agua: &Textura| -> Textura {
            for k in 0..lado * lado {
                if cp.mask[k] == 1 && cp.profundidade[k] > 0.05 {
                    let prof = cp.profundidade[k].clamp(0.0, 60.0) / 60.0;
                    let peso = 0.55 + prof * 0.45;
                    for canal in 0..3 {
                        let a = agua.rgba[k * 4 + canal] as f32;
                        let b = base.rgba[k * 4 + canal] as f32;
                        base.rgba[k * 4 + canal] = (a * peso + b * (1.0 - peso)) as u8;
                    }
                }
            }
            base
        };
        match camada {
            Camada::Tipo => ishtar::gerar_campos(&campos, false, elev, azim),
            Camada::Iluminacao => {
                let mut base = ishtar::gerar_campos_sem_sombra(&campos, elev, azim)?;
                if let Some(vis) = &vis_sombra {
                    aplicar_vis_luz(&mut base, vis, intensidade);
                }
                Ok(base)
            }
            Camada::Agua => {
                let mut rgba = vec![0u8; lado * lado * 4];
                for k in 0..lado * lado {
                    let c = if cp.mask[k] == 1 { cp.color[k] } else { [18, 24, 34] };
                    rgba[k * 4..k * 4 + 3].copy_from_slice(&c);
                    rgba[k * 4 + 3] = 255;
                }
                let base = Textura {
                    pedido: Pedido::novo(Tipo::Classificacao, semente, lado as u32, lado as u32),
                    rgba,
                    tempo_geracao: std::time::Duration::ZERO,
                };
                Ok(misturar(base, agua.as_ref().unwrap()))
            }
            Camada::Arvores => {
                let mut base = ishtar::gerar_campos(&campos, false, elev, azim)?;
                for px in base.rgba.chunks_exact_mut(4) {
                    px[0] = (px[0] as f32 * 0.55) as u8;
                    px[1] = (px[1] as f32 * 0.55) as u8;
                    px[2] = (px[2] as f32 * 0.55) as u8;
                }
                Ok(aplicar_overlay(base, overlay.as_ref().unwrap()))
            }
            Camada::Composto => {
                let mut base = ishtar::gerar_campos_sem_sombra(&campos, elev, azim)?;
                if let Some(vis) = &vis_sombra {
                    aplicar_vis_luz(&mut base, vis, intensidade);
                }
                let base = misturar(base, agua.as_ref().unwrap());
                Ok(aplicar_overlay(base, overlay.as_ref().unwrap()))
            }
            Camada::Sombra => {
                let base = ishtar::gerar_campos(&campos, false, elev, azim)?;
                drop(campos);
                self.textura_sombra(lado, base)
            }
            Camada::Fluxo => Ok(Self::textura_fluxo(
                semente,
                lado,
                &cp.fluxo_vx.clone(),
                &cp.fluxo_vy.clone(),
                &cp.profundidade.clone(),
                tempo,
                self.vento_dir,
                self.vento_forca,
            )),
            Camada::Ceu => unreachable!(),
        }
    }

    /// So as arvores do scatter dela.
    pub fn arvores(&self) -> impl Iterator<Item = &Prop> {
        self.props
            .iter()
            .filter(|q| species_kind(q.species) == Kind::Tree)
    }

    pub fn total_arvores(&self) -> usize {
        self.arvores().count()
    }

    /// Arvores por especie, nome do catalogo dela, ordenado por nome.
    pub fn arvores_por_especie(&self) -> Vec<(&'static str, usize)> {
        let mut mapa: HashMap<&'static str, usize> = HashMap::new();
        for q in self.arvores() {
            *mapa.entry(species_name(q.species)).or_default() += 1;
        }
        let mut v: Vec<_> = mapa.into_iter().collect();
        v.sort();
        v
    }

    /// Concordancia da superficie da Ishtar contra o campo `water`
    /// do `.bin`, que aqui e so gabarito de teste. Presenca de agua
    /// dos dois lados com profundidade maior que 0,05 m, dentro da
    /// mascara.
    pub fn concordancia_agua_teste(&self) -> ConcordanciaAgua {
        let mut c = ConcordanciaAgua::default();
        for k in 0..self.mundo.n * self.mundo.n {
            if self.mundo.mask[k] == 0 {
                continue;
            }
            let ishtar = self.superficie.profundidade[k] > 0.05;
            let gabarito = self.mundo.water[k] > self.mundo.height[k] + 0.05;
            match (ishtar, gabarito) {
                (true, true) => c.verdadeiros_positivos += 1,
                (true, false) => c.falsos_positivos += 1,
                (false, true) => c.falsos_negativos += 1,
                (false, false) => c.verdadeiros_negativos += 1,
            }
        }
        c
    }

    /// Marcas para a apresentacao da Ishtar: so arvores, posicao em
    /// metros convertida para celula i/j da grade da textura base e
    /// nome via `species_name` dela. A Ishtar desenha, nao espalha.
    pub fn marcas_arvores(&self) -> Vec<MarcaArvore> {
        let celula = self.mundo.celula_m();
        let max = self.mundo.n - 1;
        self.arvores()
            .map(|q| MarcaArvore {
                i: ((q.x / celula).round().max(0.0) as usize).min(max),
                j: ((q.z / celula).round().max(0.0) as usize).min(max),
                especie: species_name(q.species),
                escala: q.scale,
            })
            .collect()
    }

    fn campos(&self) -> CamposEnki<'_> {
        CamposEnki {
            n: self.mundo.n,
            mundo_m: self.mundo.mundo_m as f64,
            mar_m: self.mundo.mar_m as f64,
            height: &self.mundo.height,
            river: &self.mundo.river,
            temp: &self.mundo.temp,
            humid: &self.mundo.humid,
            mask: &self.mundo.mask,
        }
    }

    /// Textura da camada pedida, calculada no servidor.
    pub fn camada(&mut self, camada: Camada) -> Result<Textura, String> {
        let (elev, azim, _) = self.sol_atual()?;
        let n = self.mundo.n as u32;
        match camada {
            Camada::Tipo => ishtar::gerar_campos(&self.campos(), false, elev, azim),
            Camada::Iluminacao => ishtar::gerar_campos(&self.campos(), true, elev, azim),
            Camada::Ceu => self.textura_ceu(512, 256),
            Camada::Agua => {
                let mut pedido = Pedido::novo(Tipo::Agua, self.semente, n, n);
                pedido.sol_elev = elev;
                pedido.sol_azim = azim;
                pedido.astronomia = self.astronomia;
                pedido.tempo = self.tempo_animacao;
                let agua = self.mecanismo.atender(pedido)?.0;
                Ok(self.misturar_agua(agua))
            }
            Camada::Arvores => {
                let base = ishtar::gerar_campos(&self.campos(), false, elev, azim)?;
                Ok(ishtar::desenhar_arvores(base, &self.marcas_arvores(), true))
            }
            Camada::Composto => {
                let base = self.textura_terreno_ishtar()?;
                Ok(ishtar::desenhar_arvores(base, &self.marcas_arvores(), false))
            }
            Camada::Sombra => {
                let base = ishtar::gerar_campos(&self.campos(), false, elev, azim)?;
                let lado = self.mundo.n;
                self.textura_sombra(lado, base)
            }
            Camada::Fluxo => Ok(Self::textura_fluxo(
                self.semente,
                self.mundo.n,
                &self.fluxo.vx.clone(),
                &self.fluxo.vy.clone(),
                &self.superficie.profundidade.clone(),
                self.tempo_animacao,
                self.vento_dir,
                self.vento_forca,
            )),
        }
    }

    /// Panorama de ceu da Ishtar no tamanho pedido, com o sol da hora.
    /// No 3D sai 1024x512 e entra no pipeline de ceu dela via ENKI_SKY.
    pub fn textura_ceu(&mut self, largura: u32, altura: u32) -> Result<Textura, String> {
        let (elev, azim, _) = self.sol_atual()?;
        let mut pedido = Pedido::novo(Tipo::Ceu, self.semente, largura, altura);
        pedido.sol_elev = elev;
        pedido.sol_azim = azim;
        pedido.genero_nuvem = self.genero_nuvem;
        pedido.tempo_atm = self.tempo_atm;
        // com astronomia, a efemeride posiciona sois e luas e a
        // chave completa do cache da Ishtar inclui a astronomia
        pedido.astronomia = self.astronomia;
        Ok(self.mecanismo.atender(pedido)?.0)
    }

    /// Cor do terreno pela Ishtar, sem marcador de arvore: iluminacao
    /// dela misturada com a textura de agua dela onde a superficie da
    /// Ishtar tem profundidade, peso por essa profundidade. E o que
    /// substitui `world.color` no render 3D dela, onde arvore e
    /// modelo, nao marcador e a superficie da agua e passe proprio.
    ///
    /// Mundos acima de 1024 celulas por lado sao calculados na grade
    /// amostrada de 1024 (campos do preview), nunca em `n x n`: a
    /// textura devolvida tem 1024 de lado e o render 3D a reamostra.
    pub fn textura_terreno_ishtar(&mut self) -> Result<Textura, String> {
        const LADO_TERRENO_MAX: usize = 1024;
        let (elev, azim, intensidade) = self.sol_atual()?;
        let n = self.mundo.n;
        if n <= LADO_TERRENO_MAX {
            let n32 = n as u32;
            let mut base = ishtar::gerar_campos_sem_sombra(&self.campos(), elev, azim)?;
            let vis = self.sombra(n)?;
            aplicar_vis_luz(&mut base, &vis, intensidade);
            let mut pedido = Pedido::novo(Tipo::Agua, self.semente, n32, n32);
            pedido.sol_elev = elev;
            pedido.sol_azim = azim;
            pedido.astronomia = self.astronomia;
            pedido.tempo = self.hora;
            let agua = self.mecanismo.atender(pedido)?.0;
            return Ok(self.misturar_sobre(base, &agua));
        }
        let lado = LADO_TERRENO_MAX;
        let semente = self.semente;
        let mundo_m = self.mundo.mundo_m as f64;
        let mar_m = self.mundo.mar_m as f64;
        let mut pedido = Pedido::novo(Tipo::Agua, semente, lado as u32, lado as u32);
        pedido.sol_elev = elev;
        pedido.sol_azim = azim;
        pedido.astronomia = self.astronomia;
        pedido.tempo = (self.hora * 2.0).round() / 2.0;
        let agua = self.mecanismo.atender(pedido)?.0;
        let cp = self.campos_preview(lado);
        let campos = CamposEnki {
            n: cp.n,
            mundo_m,
            mar_m,
            height: &cp.height,
            river: &cp.river,
            temp: &cp.temp,
            humid: &cp.humid,
            mask: &cp.mask,
        };
        let mut base = ishtar::gerar_campos_sem_sombra(&campos, elev, azim)?;
        drop(campos);
        let vis = self.sombra(lado)?;
        aplicar_vis_luz(&mut base, &vis, intensidade);
        let cp = self.campos_preview(lado);
        for k in 0..lado * lado {
            if cp.mask[k] == 1 && cp.profundidade[k] > 0.05 {
                let profundidade = cp.profundidade[k].clamp(0.0, 60.0) / 60.0;
                let peso = 0.55 + profundidade * 0.45;
                for canal in 0..3 {
                    let a = agua.rgba[k * 4 + canal] as f32;
                    let b = base.rgba[k * 4 + canal] as f32;
                    base.rgba[k * 4 + canal] = (a * peso + b * (1.0 - peso)) as u8;
                }
            }
        }
        Ok(base)
    }

    fn misturar_agua(&self, agua: Textura) -> Textura {
        let base = self.textura_cor_enki();
        self.misturar_sobre(base, &agua)
    }

    fn textura_cor_enki(&self) -> Textura {
        let nn = self.mundo.n * self.mundo.n;
        let mut rgba = vec![0u8; nn * 4];
        for k in 0..nn {
            let c = if self.mundo.mask[k] == 1 {
                self.mundo.color[k]
            } else {
                [18, 24, 34]
            };
            rgba[k * 4..k * 4 + 3].copy_from_slice(&c);
            rgba[k * 4 + 3] = 255;
        }
        Textura {
            pedido: Pedido::novo(Tipo::Classificacao, self.semente, self.mundo.n as u32, self.mundo.n as u32),
            rgba,
            tempo_geracao: std::time::Duration::ZERO,
        }
    }

    /// Agua da Ishtar so onde a superficie dela tem profundidade.
    /// O campo `water` do Enki nao participa, e gabarito de teste.
    fn misturar_sobre(&self, mut base: Textura, agua: &Textura) -> Textura {
        let nn = self.mundo.n * self.mundo.n;
        for k in 0..nn {
            if self.mundo.mask[k] == 1 && self.superficie.profundidade[k] > 0.05 {
                let profundidade = self.superficie.profundidade[k].clamp(0.0, 60.0) / 60.0;
                let peso = 0.55 + profundidade * 0.45;
                for canal in 0..3 {
                    let a = agua.rgba[k * 4 + canal] as f32;
                    let b = base.rgba[k * 4 + canal] as f32;
                    base.rgba[k * 4 + canal] = (a * peso + b * (1.0 - peso)) as u8;
                }
            }
        }
        base
    }

    /// Pacote da camada, pronto para transmitir ao cliente: o mesmo
    /// pacote comprimido da Ishtar, cabecalho v3 de 52 bytes mais payload.
    pub fn pacote(&mut self, camada: Camada) -> Result<Vec<u8>, String> {
        Ok(self.camada(camada)?.serializar_comprimido())
    }

    pub fn acertos_cache(&self) -> u64 {
        self.mecanismo.acertos
    }
}

/// Cliente do EET: recebe o pacote, confere assinatura, tamanho e
/// hash, descomprime e devolve o RGBA. Transporte exato, sem perda.
pub fn cliente_receber(pacote: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    if pacote.len() < 52 || &pacote[0..4] != b"ISHT" {
        return Err("pacote sem assinatura ISHT".to_string());
    }
    let largura = u32_em(pacote, 8);
    let altura = u32_em(pacote, 12);
    let tamanho = u32_em(pacote, 36) as usize;
    let hash = u64_em(pacote, 40);
    if pacote.len() != 52 + tamanho {
        return Err("tamanho do pacote nao confere".to_string());
    }
    let rgba = ishtar::descomprimir(&pacote[52..], largura as usize, altura as usize)?;
    if ishtar::fnv1a64(&rgba) != hash {
        return Err("hash do payload nao confere".to_string());
    }
    Ok((largura, altura, rgba))
}

// ---------------------------------------------------------------- rede local

/// Servidor TCP em loopback: uma linha com o nome da camada, resposta
/// com tamanho u32 little-endian mais o pacote da Ishtar. E o ensaio
/// do servidor com cliente junto, sem sair da maquina de teste.
pub fn servir_tcp(servidor: &mut Servidor, endereco: &str) -> Result<(), String> {
    let ouvinte = TcpListener::bind(endereco).map_err(|e| format!("bind em {endereco}: {e}"))?;
    println!("eet servidor em {endereco}, camadas: tipo iluminacao agua ceu arvores composto, sair encerra");
    for fluxo in ouvinte.incoming() {
        let mut fluxo = fluxo.map_err(|e| e.to_string())?;
        let mut buf = [0u8; 64];
        let lidos = fluxo.read(&mut buf).map_err(|e| e.to_string())?;
        let pedido = String::from_utf8_lossy(&buf[..lidos]).trim().to_string();
        if pedido == "sair" {
            fluxo.write_all(&0u32.to_le_bytes()).map_err(|e| e.to_string())?;
            return Ok(());
        }
        let resposta = match Camada::de_nome(&pedido) {
            Some(camada) => servidor.pacote(camada)?,
            None => Vec::new(),
        };
        fluxo
            .write_all(&(resposta.len() as u32).to_le_bytes())
            .and_then(|_| fluxo.write_all(&resposta))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Cliente TCP: pede uma camada e recebe o pacote.
pub fn cliente_tcp(endereco: &str, camada: &str) -> Result<Vec<u8>, String> {
    let mut fluxo = TcpStream::connect(endereco).map_err(|e| format!("connect em {endereco}: {e}"))?;
    fluxo.write_all(camada.as_bytes()).map_err(|e| e.to_string())?;
    let mut cab = [0u8; 4];
    fluxo.read_exact(&mut cab).map_err(|e| e.to_string())?;
    let tamanho = u32::from_le_bytes(cab) as usize;
    let mut pacote = vec![0u8; tamanho];
    fluxo.read_exact(&mut pacote).map_err(|e| e.to_string())?;
    Ok(pacote)
}

// ---------------------------------------------------------------- smoke

pub struct RelatorioSmoke {
    pub checagens: usize,
    pub linhas: Vec<String>,
}

/// Smoke rerodavel do EET inteiro: fixture no formato real, ida e
/// volta do `.bin`, scatter real do Enki sobre a fixture, quatro
/// shaders da Ishtar sobre o mundo, arvores contadas por especie,
/// pacote servidor para cliente exato em todas as camadas,
/// TCP em loopback e erro limpo em `.bin` invalido.
pub fn smoke(semente: i64) -> Result<RelatorioSmoke, String> {
    let mut checagens = 0usize;
    let mut linhas = Vec::new();
    let mut conferir = |condicao: bool, linha: String| -> Result<(), String> {
        checagens += 1;
        if condicao {
            linhas.push(format!("ok {linha}"));
            Ok(())
        } else {
            Err(format!("FALHOU {linha}"))
        }
    };

    let inicio = Instant::now();
    let mundo = fixture(semente, 384);
    conferir(mundo.n == 384, format!("fixture 384x384, celula {:.1} m", mundo.celula_m()))?;
    conferir(mundo.terra_seca_teste() > 10_000, format!("terra seca pelo gabarito {} celulas", mundo.terra_seca_teste()))?;
    conferir(mundo.agua_teste() > 1_000, format!("agua pelo gabarito {} celulas", mundo.agua_teste()))?;

    let caminho = std::env::temp_dir().join("eet-fixture.bin");
    gravar_bin(&mundo, &caminho)?;
    let lido = carregar_bin(&caminho)?;
    conferir(
        lido.height == mundo.height && lido.water == mundo.water && lido.mask == mundo.mask,
        "ida e volta do .bin no formato TMNKWRLD exata".to_string(),
    )?;

    let mut servidor = Servidor::novo(lido, semente, 10.5);
    conferir(
        !servidor.props.is_empty(),
        format!("props do scatter real do Enki {}", servidor.props.len()),
    )?;
    conferir(
        servidor.total_arvores() > 0,
        format!("arvores do scatter dela {}", servidor.total_arvores()),
    )?;
    let especies = servidor.arvores_por_especie();
    conferir(especies.len() >= 2, format!("arvores por especie {especies:?}"))?;
    // nenhuma arvore em agua, conferido nos campos do mundo: celula da
    // arvore dentro da forma, acima do mar e sem agua sobre o chao
    conferir(
        servidor.arvores().all(|q| {
            let celula = servidor.mundo.celula_m();
            let max = servidor.mundo.n - 1;
            let i = ((q.x / celula).round().max(0.0) as usize).min(max);
            let j = ((q.z / celula).round().max(0.0) as usize).min(max);
            let k = servidor.mundo.idx(i, j);
            servidor.mundo.mask[k] == 1
                && servidor.mundo.height[k] > servidor.mundo.mar_m
                && servidor.mundo.height[k] >= servidor.mundo.water[k]
        }),
        "nenhuma arvore em agua ou fora da forma".to_string(),
    )?;
    let conc = servidor.concordancia_agua_teste();
    conferir(
        conc.acuracia() > 0.90 && servidor.superficie.celulas_com_agua() > 1_000,
        format!(
            "agua so da Ishtar contra gabarito water: {} celulas, precisao {:.3}, revocacao {:.3}, acuracia {:.3}, IoU {:.3}",
            servidor.superficie.celulas_com_agua(),
            conc.precisao(),
            conc.revocacao(),
            conc.acuracia(),
            conc.iou()
        ),
    )?;
    let (elev_meio, _) = sol_da_hora(12.0);
    let (elev_noite, _) = sol_da_hora(0.0);
    conferir(
        elev_meio > 1.0 && elev_noite < 0.0,
        format!("sol esferico meio-dia {elev_meio:.2} rad noite {elev_noite:.2} rad"),
    )?;
    servidor.hora = 8.0;
    let vis = servidor.sombra(384)?;
    let fracao_sombra = vis.iter().filter(|&&v| v < 0.5).count() as f64 / vis.len() as f64;
    conferir(
        vis.iter().all(|v| (0.0..=1.0).contains(v)) && fracao_sombra > 0.001,
        format!("sombra do terreno 8h fracao em sombra {fracao_sombra:.3}"),
    )?;
    servidor.hora = 10.5;
    conferir(
        servidor.fluxo.maxima() > 0.05 && servidor.fluxo.maxima() <= 6.01,
        format!(
            "fluxo agua maxima {:.2} m/s media molhada {:.3} m/s",
            servidor.fluxo.maxima(),
            servidor.fluxo.media_molhada(&servidor.superficie.profundidade)
        ),
    )?;
    conferir(
        servidor.quedas.iter().all(|q| q.altura > 1.0 && q.vazao > 0.0
            && q.topo > q.fundo),
        format!(
            "quedas dagua {} bordas, vazao total {:.1} m3/s, maior {:.1} m3/s",
            servidor.quedas.len(),
            servidor.quedas.iter().map(|q| q.vazao as f64).sum::<f64>(),
            servidor.quedas.first().map(|q| q.vazao).unwrap_or(0.0)
        ),
    )?;
    // Movimento visivel: mesma camada em dois tempos de animacao
    // difere onde ha vazao, sem recalcular superficie nem fluxo.
    {
        let a = servidor.camada_preview_tempo(Camada::Fluxo, 384, 0.0)?;
        let b = servidor.camada_preview_tempo(Camada::Fluxo, 384, 1.0)?;
        let dif: f64 = a.rgba.iter().zip(&b.rgba)
            .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as f64)
            .sum::<f64>() / a.rgba.len() as f64;
        conferir(
            dif > 0.01,
            format!("fluxo visivelmente se movendo, diferenca media t0 para t1 {dif:.3} por canal"),
        )?;
        let a = servidor.camada_preview_tempo(Camada::Agua, 384, 0.0)?;
        let b = servidor.camada_preview_tempo(Camada::Agua, 384, 1.0)?;
        let dif: f64 = a.rgba.iter().zip(&b.rgba)
            .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as f64)
            .sum::<f64>() / a.rgba.len() as f64;
        conferir(
            dif > 0.001,
            format!("agua visivelmente se movendo, diferenca media t0 para t1 {dif:.3} por canal"),
        )?;
    }
    {
        let t = Instant::now();
        let (lamina, goticulas, bordas) =
            crate::render3d::geometria_quedas(&servidor.quedas, crate::render3d::TETO_GOTICULAS);
        // Particula de caida e nuvem no pe: maioria grande, com
        // origem na area mais baixa, vida longa. Gota em voo e
        // minoria com origem no topo.
        let nuvem = goticulas.iter().filter(|g| g[8] >= 0.2).count();
        let nuvem_no_pe = goticulas.iter()
            .filter(|g| g[8] >= 0.2 && g[1] - g[9] < 3.0 && g[7] > 1.5)
            .count();
        let em_voo = goticulas.iter().filter(|g| g[1] - g[9] > 3.0).count();
        let frac_nuvem = nuvem as f64 / goticulas.len().max(1) as f64;
        conferir(
            goticulas.len() <= crate::render3d::TETO_GOTICULAS
                && (servidor.quedas.is_empty() || (!lamina.is_empty() && bordas > 0))
                && (goticulas.is_empty()
                    || (frac_nuvem > 0.65 && nuvem_no_pe == nuvem
                        && (em_voo as f64) < 0.2 * goticulas.len() as f64)),
            format!(
                "queda com nuvem no pe: {} bordas, {} particulas, nuvem {:.1}% no pe, em voo {}, geometria {:.1} ms",
                bordas,
                goticulas.len(),
                frac_nuvem * 100.0,
                em_voo,
                t.elapsed().as_secs_f64() * 1000.0
            ),
        )?;
    }
    conferir(
        servidor.marcas_arvores().len() == servidor.total_arvores(),
        "marcas da Ishtar so das arvores, uma por arvore".to_string(),
    )?;

    for camada in Camada::todas() {
        let textura = servidor.camada(camada)?;
        let esperado = (textura.pedido.largura * textura.pedido.altura * 4) as usize;
        conferir(
            textura.rgba.len() == esperado && textura.rgba.chunks_exact(4).all(|p| p[3] == 255),
            format!(
                "camada {} {}x{} alfa opaco, geracao {:.1} ms",
                camada.nome(),
                textura.pedido.largura,
                textura.pedido.altura,
                textura.tempo_geracao.as_secs_f64() * 1000.0
            ),
        )?;
        let pacote = servidor.pacote(camada)?;
        let (largura, altura, rgba) = cliente_receber(&pacote)?;
        conferir(
            largura == textura.pedido.largura && altura == textura.pedido.altura && rgba == textura.rgba,
            format!(
                "pacote {} servidor para cliente exato, {} bytes",
                camada.nome(),
                pacote.len()
            ),
        )?;
    }

    // Ceu pelo tempo atmosferico: presets coexistem e cache acerta.
    {
        servidor.genero_nuvem = GeneroNuvem::Tempo;
        let mut hashes = std::collections::HashSet::new();
        for preset in ["convectivo", "frente", "cirrus"] {
            servidor.tempo_atm = TempoAtmosferico::preset(preset);
            let t = Instant::now();
            let ceu = servidor.textura_ceu(192, 96)?;
            hashes.insert(ishtar::fnv1a64(&ceu.rgba));
            println!(
                "ceu tempo {preset} 192x96 em {:.1} ms",
                t.elapsed().as_secs_f64() * 1000.0
            );
        }
        conferir(hashes.len() == 3, "ceu pelo tempo, tres presets distintos".to_string())?;
        let acertos_antes = servidor.acertos_cache();
        let ceu = servidor.textura_ceu(192, 96)?;
        conferir(
            servidor.acertos_cache() > acertos_antes && !ceu.rgba.is_empty(),
            "ceu pelo tempo repetido vem do cache da Ishtar".to_string(),
        )?;
        servidor.genero_nuvem = GeneroNuvem::Cumulus;
        servidor.tempo_atm = None;
    }

    // Astronomia da Ishtar: presets distintos, efemeride coerente,
    // cache do panorama, sol principal na sombra e caminho antigo
    // intacto depois de desligar.
    {
        let ceu_antigo = ishtar::fnv1a64(&servidor.textura_ceu(192, 96)?.rgba);
        let mut hashes = std::collections::HashSet::new();
        let mut exposicoes = Vec::new();
        for preset in Astronomia::presets() {
            servidor.astronomia = Astronomia::preset(preset);
            let t = Instant::now();
            let ceu = servidor.textura_ceu(192, 96)?;
            hashes.insert(ishtar::fnv1a64(&ceu.rgba));
            let estado = servidor.estado_astronomia()?.expect("estado").clone();
            exposicoes.push((preset, estado.exposicao_fundo));
            conferir(
                !estado.sois.is_empty()
                    && estado.sois.iter().all(|sol| {
                        let d = sol.direcao;
                        ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - 1.0).abs() < 1e-6
                            && sol.intensidade >= 0.0
                            && (0.0..=1.0).contains(&sol.eclipse)
                    })
                    && estado.luas.iter().all(|lua| {
                        (0.0..=1.0).contains(&lua.fase)
                            && (0.0..=1.0).contains(&lua.sombra_planeta)
                    }),
                format!(
                    "astronomia {preset}: {} sois {} luas, exposicao fundo {:.3}, ceu 192x96 em {:.1} ms",
                    estado.sois.len(),
                    estado.luas.len(),
                    estado.exposicao_fundo,
                    t.elapsed().as_secs_f64() * 1000.0
                ),
            )?;
        }
        conferir(
            hashes.len() == 5,
            "astronomia, cinco presets de ceu distintos".to_string(),
        )?;
        let noite = exposicoes.iter().find(|(n, _)| *n == "noite-limpa").unwrap().1;
        let dois = exposicoes.iter().find(|(n, _)| *n == "dois-sois").unwrap().1;
        conferir(
            noite > 0.5 && noite > dois,
            format!("exposicao do fundo noite {noite:.3} maior que dois-sois {dois:.3}"),
        )?;
        // repetir o mesmo preset acerta o cache da Ishtar e o
        // panorama inercial de estrelas, galaxia e nebulosa
        servidor.astronomia = Astronomia::preset("noite-limpa");
        let _ = servidor.textura_ceu(192, 96)?;
        let acertos_antes = servidor.acertos_cache();
        let t = Instant::now();
        let _ = servidor.textura_ceu(192, 96)?;
        let ms_cache = t.elapsed().as_secs_f64() * 1000.0;
        // tamanho novo fura o cache de textura e cai no panorama
        // inercial de estrelas, galaxia e nebulosa. Os cinco
        // presets despejaram a noite dos 4 slots do panorama, entao
        // o primeiro tamanho novo reintegra e o segundo acerta
        let _ = servidor.textura_ceu(256, 128)?;
        let (pan_antes, _) = ishtar::cache_panorama_astros();
        let t = Instant::now();
        let _ = servidor.textura_ceu(320, 160)?;
        let (pan_depois, pan_faltas) = ishtar::cache_panorama_astros();
        conferir(
            servidor.acertos_cache() > acertos_antes && pan_depois > pan_antes,
            format!(
                "ceu astronomico repetido do cache em {ms_cache:.2} ms, tamanho novo acerta o panorama em {:.1} ms, panorama astros acertos {} faltas {}",
                t.elapsed().as_secs_f64() * 1000.0,
                pan_depois,
                pan_faltas
            ),
        )?;
        // sol principal alimenta sombra: noite sem direta, dois
        // sois com visibilidade valida e composto diferente
        let vis_noite = servidor.sombra(192)?;
        servidor.astronomia = Astronomia::preset("dois-sois");
        let (elev_dois, _, intens_dois) = servidor.sol_atual()?;
        let vis_dois = servidor.sombra(192)?;
        let composto_dois = servidor.camada_preview(Camada::Composto, 192)?;
        servidor.astronomia = Astronomia::preset("noite-limpa");
        let composto_noite = servidor.camada_preview(Camada::Composto, 192)?;
        conferir(
            vis_noite.iter().all(|&v| v == 0.0)
                && vis_dois.iter().all(|v| (0.0..=1.0).contains(v))
                && elev_dois > 0.0
                && intens_dois.unwrap_or(0.0) > 0.0
                && composto_dois.rgba != composto_noite.rgba,
            format!(
                "sol principal dois-sois elev {:.2} rad intensidade {:.3}, sombra noite zerada, composto noite difere do dia",
                elev_dois,
                intens_dois.unwrap_or(0.0)
            ),
        )?;
        // tempo e fase mexem na efemeride sem trocar de preset
        let mut avancado = Astronomia::preset("lua-cheia").unwrap();
        servidor.astronomia = Some(avancado);
        let fase_antes = servidor.estado_astronomia()?.unwrap().luas[0].fase;
        avancado.t_dias += 7.0;
        avancado.fase_rotacao_rad += 1.0;
        servidor.astronomia = Some(avancado);
        let estado = servidor.estado_astronomia()?.unwrap().clone();
        conferir(
            (estado.luas[0].fase - fase_antes).abs() > 0.05,
            format!(
                "tempo mais 7 dias muda a fase da lua de {fase_antes:.3} para {:.3}",
                estado.luas[0].fase
            ),
        )?;
        servidor.astronomia = None;
        let ceu_depois = ishtar::fnv1a64(&servidor.textura_ceu(192, 96)?.rgba);
        conferir(
            ceu_depois == ceu_antigo,
            "astronomia desligada devolve o ceu antigo exato".to_string(),
        )?;
    }

    // TCP em loopback, servidor e cliente juntos de verdade
    let endereco = "127.0.0.1:0";
    let ouvinte = TcpListener::bind(endereco).map_err(|e| e.to_string())?;
    let endereco_real = ouvinte.local_addr().map_err(|e| e.to_string())?.to_string();
    drop(ouvinte);
    let mundo_tcp = fixture(semente, 192);
    let mut servidor_tcp = Servidor::novo(mundo_tcp, semente, 10.5);
    let endereco_thread = endereco_real.clone();
    let fio = std::thread::spawn(move || servir_tcp(&mut servidor_tcp, &endereco_thread));
    std::thread::sleep(std::time::Duration::from_millis(150));
    let pacote_tcp = cliente_tcp(&endereco_real, "composto")?;
    let (_, _, rgba_tcp) = cliente_receber(&pacote_tcp)?;
    conferir(!rgba_tcp.is_empty(), format!("TCP loopback composto {} bytes", pacote_tcp.len()))?;
    let _ = cliente_tcp(&endereco_real, "sair");
    let _ = fio.join();

    conferir(carregar_bin_bytes(b"lixo").is_err(), "erro limpo em .bin curto".to_string())?;
    let mut truncado = std::fs::read(&caminho).map_err(|e| e.to_string())?;
    truncado.truncate(truncado.len() / 2);
    conferir(carregar_bin_bytes(&truncado).is_err(), "erro limpo em .bin truncado".to_string())?;
    let mut assinatura = std::fs::read(&caminho).map_err(|e| e.to_string())?;
    assinatura[0] = b'X';
    conferir(carregar_bin_bytes(&assinatura).is_err(), "erro limpo em assinatura invalida".to_string())?;

    // streaming: abertura so pelo cabecalho, regiao igual ao corte
    // da fixture, cache LRU com teto e fila com limite
    {
        use crate::streaming::{CacheChunks, FilaChunks, MundoStream};
        let stream = MundoStream::abrir(&caminho)?;
        conferir(
            stream.cab.n == 384 && stream.cab.bytes_arquivo == 36 + 384 * 384 * 24,
            format!(
                "streaming abre so pelo cabecalho, grade {} arquivo {} bytes",
                stream.cab.n, stream.cab.bytes_arquivo
            ),
        )?;
        let regiao = stream.ler_regiao(100, 50, 64)?;
        conferir(
            regiao.height[0] == mundo.height[mundo.idx(100, 50)]
                && regiao.mask[63 * 64 + 63] == mundo.mask[mundo.idx(163, 113)],
            "streaming regiao igual ao corte do mundo carregado".to_string(),
        )?;
        // teto de 2 chunks de 64: o terceiro despeja o mais velho
        let teto = 64 * 64 * 24 * 2;
        let mut cache = CacheChunks::novo(teto);
        let _ = cache.obter(&stream, 0, 0, 64)?;
        let _ = cache.obter(&stream, 64, 0, 64)?;
        let _ = cache.obter(&stream, 0, 0, 64)?;
        let _ = cache.obter(&stream, 128, 0, 64)?;
        conferir(
            cache.bytes <= teto && cache.despejos == 1 && cache.acertos == 1,
            format!(
                "cache LRU com teto {} bytes, despejos {}, acertos {}",
                cache.bytes, cache.despejos, cache.acertos
            ),
        )?;
        let mut fila = FilaChunks::nova(2);
        let _ = fila.enfileirar((0, 0, 64))?;
        let repetido = fila.enfileirar((0, 0, 64))?;
        let _ = fila.enfileirar((64, 0, 64))?;
        conferir(
            !repetido && fila.enfileirar((128, 0, 64)).is_err() && fila.pendentes() == 2,
            "fila de chunks com limite e deduplicacao".to_string(),
        )?;
        let amostra = stream.ler_amostra(128)?;
        conferir(
            amostra.n == 128 && amostra.height[0] == mundo.height[0],
            "streaming amostra do mundo inteiro em grade menor".to_string(),
        )?;
    }

    // camera do Enki, a mesma do Jogar 3D: direcao unitaria, mouse
    // (yaw/pitch) muda a vista e WASD desloca o olho no plano
    {
        let mut cam = enki::render::Camera {
            eye: [1000.0, 500.0, 1000.0],
            yaw: 0.7,
            pitch: -0.12,
            fov: 62f32.to_radians(),
        };
        let d = cam.dir();
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        conferir((len - 1.0).abs() < 1e-5, format!("camera 3D direcao unitaria {len:.6}"))?;
        let antes = cam.view_proj(16.0 / 9.0, 50_000.0);
        cam.yaw += 0.5;
        cam.pitch = (cam.pitch + 0.2).clamp(-1.45, 1.45);
        let depois_mouse = cam.view_proj(16.0 / 9.0, 50_000.0);
        conferir(antes != depois_mouse, "camera 3D mouse yaw/pitch muda a vista".to_string())?;
        // W: avanca no plano pela direcao horizontal, como no app dela
        let d = cam.dir();
        let flat = (d[0] * d[0] + d[2] * d[2]).sqrt().max(1e-3);
        let fwd = [d[0] / flat, d[2] / flat];
        let right = [-fwd[1], fwd[0]];
        let olho_antes = cam.eye;
        cam.eye[0] += (fwd[0] + right[0]) * 10.0;
        cam.eye[2] += (fwd[1] + right[1]) * 10.0;
        cam.eye[1] += 10.0; // Espaco voando sobe
        conferir(
            cam.eye != olho_antes && cam.view_proj(16.0 / 9.0, 50_000.0) != depois_mouse,
            format!("camera 3D WASD e subida deslocam o olho para {:?}", cam.eye),
        )?;
    }

    linhas.push(format!(
        "smoke inteiro em {:.1} ms, cache da Ishtar com {} acertos",
        inicio.elapsed().as_secs_f64() * 1000.0,
        servidor.acertos_cache()
    ));
    Ok(RelatorioSmoke { checagens, linhas })
}
