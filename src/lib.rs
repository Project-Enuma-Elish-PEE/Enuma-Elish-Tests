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
    SolIluminacao, SuperficieAgua, TempoAtmosferico, Textura, Tipo,
};


/// Resolve a escolha de nucleos de Mateus, 2026-12-29: fracao do
/// processador para ver o minimo do minimo, `1/8`, `1/4`, `1/2`,
/// `3/4`, `todos`, percentual `25%` ou numero absoluto. Fracao
/// arredonda para cima com minimo 1: 1/8 de 4 nucleos e 1, 1/2
/// de 4 e 2, 1/8 de 16 e 2.
pub fn resolver_nucleos(escolha: &str, total: usize) -> Result<usize, String> {
    let total = total.max(1);
    let e = escolha.trim().to_lowercase();
    if e == "todos" || e == "tudo" || e == "max" {
        return Ok(total);
    }
    if let Some(p) = e.strip_suffix('%') {
        let pct: f64 = p.parse().map_err(|_| format!("nucleos invalido {escolha}"))?;
        if !(pct > 0.0 && pct <= 100.0) {
            return Err(format!("nucleos percentual fora de 1 a 100: {escolha}"));
        }
        return Ok(((total as f64 * pct / 100.0).ceil() as usize).clamp(1, total));
    }
    if let Some((a, b)) = e.split_once('/') {
        let a: f64 = a.parse().map_err(|_| format!("nucleos invalido {escolha}"))?;
        let b: f64 = b.parse().map_err(|_| format!("nucleos invalido {escolha}"))?;
        if a <= 0.0 || b <= 0.0 || a > b {
            return Err(format!("nucleos fracao invalida {escolha}, use ate 1/1"));
        }
        return Ok(((total as f64 * a / b).ceil() as usize).clamp(1, total));
    }
    let n: usize = e.parse().map_err(|_| {
        format!("nucleos invalido {escolha}, use 1/8, 1/4, 1/2, todos ou numero")
    })?;
    if n == 0 {
        return Err("nucleos precisa de pelo menos 1".to_string());
    }
    Ok(n.min(total))
}

/// Total de nucleos logicos visiveis ao processo.
pub fn nucleos_total() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// Aplica o limite onde da: OpenMP do Fortran da Ishtar, que
/// cobre geracao, ceu, sombra, fluxo e material, e variaveis de
/// ambiente dos pools comuns para processo filho. Afinidade de
/// CPU no Linux e aplicada pelo binario reexecutando sob
/// `taskset`, o que alcanca scatter do Enki e threads Rust.
/// GPU e processo externo ja aberto nao sao limitados.
pub fn aplicar_nucleos(escolha: &str) -> Result<(usize, usize), String> {
    let total = nucleos_total();
    let n = resolver_nucleos(escolha, total)?;
    for chave in [
        "OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS",
        "RAYON_NUM_THREADS", "NUMEXPR_NUM_THREADS",
    ] {
        std::env::set_var(chave, n.to_string());
    }
    let aplicado = ishtar::definir_nucleos(n);
    Ok((aplicado, total))
}

pub mod marduk;
pub mod minimapa;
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
#[derive(Clone)]
pub struct Mundo {
    pub n: usize,
    pub mundo_m: f32,
    /// Origem desta janela nas coordenadas do mundo inteiro, em
    /// metros. Zero no mundo completo. Na regiao extraida por
    /// streaming e a posicao do canto noroeste dela: sem isso a
    /// cidade do Marduk, gravada em coordenada global, nascia
    /// fora do terreno local e virava ilha flutuando, foto de
    /// Mateus em 2026-12-29.
    pub origem_x_m: f32,
    pub origem_z_m: f32,
    /// Lado e grade do mundo inteiro, para conferencia da
    /// cidade e minimapa mesmo com regiao local carregada.
    pub mundo_total_m: f32,
    pub grade_total: usize,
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
        origem_x_m: 0.0,
        origem_z_m: 0.0,
        mundo_total_m: mundo_m,
        grade_total: n,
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
        origem_x_m: 0.0,
        origem_z_m: 0.0,
        mundo_total_m: mundo_m,
        grade_total: n,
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
/// Fator pos de ambiente azulado sobre a base ja somada por sol
/// no Fortran: a direta de cada sol ja entrou com o Vk dele, aqui
/// so o ambiente cai um pouco onde nenhum sol alcanca, para a
/// sombra cruzada ler sem apagar a cor forte da apresentacao.
fn aplicar_vis_luz(tex: &mut Textura, vis: &[f32]) {
    for (k, &v) in vis.iter().enumerate() {
        if k * 4 + 2 >= tex.rgba.len() {
            break;
        }
        let v = v.clamp(0.0, 1.0);
        let f = 0.72 + 0.28 * v;
        tex.rgba[k * 4] = (tex.rgba[k * 4] as f32 * f) as u8;
        tex.rgba[k * 4 + 1] = (tex.rgba[k * 4 + 1] as f32 * f) as u8;
        tex.rgba[k * 4 + 2] =
            (tex.rgba[k * 4 + 2] as f32 * (0.85 + 0.15 * v)).min(255.0) as u8;
    }
}

/// Um sol atual para sombra, terreno, agua e feixe: direcao,
/// intensidade relativa ao sol de referencia da Ishtar e cor.
/// Sombra calculada por sol e contribuicoes somadas, receita dos
/// amigos trazida por Mateus em 2026-12-29.
#[derive(Clone, Copy, Debug)]
pub struct SolAtual {
    pub elevacao_rad: f32,
    pub azimute_rad: f32,
    pub intensidade_relativa: f32,
    pub cor: [f32; 3],
    /// Direcao no panorama da Ishtar: x leste, y cima, z sul.
    pub direcao: [f64; 3],
}

impl SolAtual {
    pub fn iluminacao(&self) -> SolIluminacao {
        SolIluminacao {
            elevacao_rad: self.elevacao_rad,
            azimute_rad: self.azimute_rad,
            intensidade_relativa: self.intensidade_relativa,
            cor: self.cor,
        }
    }
    /// Peso na soma: intensidade vezes fracao do disco acima do
    /// horizonte. Zero com elevacao ate -0,27 grau.
    pub fn peso(&self) -> f32 {
        self.intensidade_relativa
            * ishtar::fracao_disco_sol(self.elevacao_rad as f64) as f32
    }
}

/// Visibilidade combinada de um canal: media dos Vk ponderada
/// pelo peso de cada sol. Sem sol acima de -0,27 grau, zeros.
pub fn combinar_sombras(sois: &[SolAtual], sombras: &[Vec<f32>], celulas: usize) -> Vec<f32> {
    let peso_total: f32 = sois.iter().map(|s| s.peso()).sum();
    if peso_total <= 0.0 {
        return vec![0.0; celulas];
    }
    let mut saida = vec![0.0f32; celulas];
    for (sol, vis) in sois.iter().zip(sombras) {
        let peso = sol.peso() / peso_total;
        if peso <= 0.0 {
            continue;
        }
        for (k, &v) in vis.iter().take(celulas).enumerate() {
            saida[k] += peso * v;
        }
    }
    saida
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
    /// Relogio do simulador, pedido de Mateus em 2026-12-29:
    /// velocidade em segundos simulados por segundo real, pausa
    /// e passo manual. O tempo simulado alimenta hora do sol,
    /// astronomia, tempo atmosferico com vento acumulado e
    /// transicao de cobertura, animacao da agua e sombra por sol.
    pub relogio_velocidade: f64,
    pub relogio_pausado: bool,
    pub tempo_simulado_s: f64,
    /// Ultimo valor do slider de hora visto num pedido. A hora
    /// simulada anda sozinha pelo relogio; o slider so manda
    /// quando o valor muda, salto manual declarado. Sem isso
    /// cada pedido do preview resetava a hora para o slider e
    /// o relogio nunca andava, bug de Mateus em 2026-12-29.
    pub hora_slider: f32,
    /// Instante do pedido anterior do preview, para o relogio
    /// avancar pelo tempo real decorrido entre pedidos, em lote.
    relogio_ultimo: Option<Instant>,
    /// Velocidade e pausa vigentes durante o intervalo decorrido:
    /// mudar a velocidade ou despausar nao aplica a regra nova
    /// retroativamente ao tempo em que ela nao valia.
    relogio_velocidade_anterior: f64,
    relogio_pausado_anterior: bool,
    /// Ultimo passo manual e ultimo dt atmosferico vistos: passo
    /// vale uma vez por mudanca de valor, nao a cada pedido
    /// repetido do timer.
    passo_anterior_s: f64,
    dt_atm_anterior_s: f64,
    /// Ultimo tempo de animacao mandado pela interface: entra
    /// pelo delta, para nao apagar o tempo que o relogio somou.
    tempo_animacao_interface: Option<f32>,
    /// dt do tempo atmosferico acumulado e ainda nao aplicado no
    /// nucleo: aplica uma vez por geracao de ceu, nao por quadro.
    tempo_atm_pendente_s: f64,
    /// Cache de sombra por sol: chave (lado, elevacao e azimute
    /// quantizados em 0,25 grau, semente do scatter). Mapa so
    /// recalcula quando o sol move mais que cerca de 0,25 grau,
    /// receita dos amigos; custo linear no numero de sois.
    sombra_cache: HashMap<(usize, i64, i64, i64), Vec<f32>>,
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
            relogio_velocidade: 60.0,
            relogio_pausado: false,
            tempo_simulado_s: 0.0,
            hora_slider: hora,
            relogio_ultimo: None,
            relogio_velocidade_anterior: 60.0,
            relogio_pausado_anterior: false,
            passo_anterior_s: 0.0,
            dt_atm_anterior_s: 0.0,
            tempo_animacao_interface: None,
            tempo_atm_pendente_s: 0.0,
            sombra_cache: HashMap::new(),
            preview_cache: HashMap::new(),
            overlay_cache: HashMap::new(),
        }
    }

    /// Troca seed, hora do slider e genero sem recarregar o
    /// mundo. Seed nova refaz so o scatter dela, que e a parte
    /// cara medida. A hora recebida e a do slider: so vira salto
    /// manual quando muda, ver definir_hora_slider. Devolve o
    /// tempo do scatter, se houve.
    pub fn atualizar(&mut self, semente: i64, hora: f32, genero: GeneroNuvem) -> f64 {
        self.definir_hora_slider(hora);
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

    /// Sol principal, para quem ainda pede uma direcao so, como
    /// o pedido de textura: maior intensidade ja descontado o
    /// eclipse. Sombra, terreno, agua e feixe usam todos os sois
    /// de `sois_atuais`, somando contribuicoes.
    pub fn sol_atual(&mut self) -> Result<(f32, f32, Option<f32>), String> {
        let sois = self.sois_atuais()?;
        let principal = sois
            .iter()
            .max_by(|a, b| a.intensidade_relativa.total_cmp(&b.intensidade_relativa))
            .ok_or("sem sol")?;
        Ok((
            principal.elevacao_rad,
            principal.azimute_rad,
            if self.astronomia.is_some() {
                Some(principal.intensidade_relativa)
            } else {
                None
            },
        ))
    }

    /// Todos os sois atuais: sem astronomia, o sol esferico da
    /// hora, branco e intensidade 1, caminho antigo. Com
    /// astronomia, cada sol da efemeride com intensidade relativa
    /// ao sol de referencia da Ishtar, E_SOL igual a 20 no nucleo
    /// e L igual a 1 a 1 UA valendo 1 aqui, e cor de Planck dele.
    pub fn sois_atuais(&mut self) -> Result<Vec<SolAtual>, String> {
        if self.astronomia.is_none() {
            let (elev, azim) = sol_da_hora(self.hora);
            let (ce, se) = ((elev as f64).cos(), (elev as f64).sin());
            return Ok(vec![SolAtual {
                elevacao_rad: elev,
                azimute_rad: azim,
                intensidade_relativa: 1.0,
                cor: [1.0, 1.0, 1.0],
                direcao: [ce * (azim as f64).cos(), se, ce * (azim as f64).sin()],
            }]);
        }
        let estado = self.estado_astronomia()?.expect("astronomia ativa").clone();
        Ok(estado
            .sois
            .iter()
            .map(|sol| SolAtual {
                elevacao_rad: sol.elevacao_rad as f32,
                azimute_rad: sol.azimute_rad as f32,
                intensidade_relativa: (sol.intensidade / 20.0) as f32,
                cor: [sol.cor[0] as f32, sol.cor[1] as f32, sol.cor[2] as f32],
                direcao: sol.direcao,
            })
            .collect())
    }

    /// Avanca o relogio do simulador por tempo real decorrido,
    /// respeitando pausa e velocidade. Devolve os segundos
    /// simulados aplicados, zero pausado.
    pub fn avancar_relogio(&mut self, dt_real_s: f64) -> f64 {
        if self.relogio_pausado || dt_real_s <= 0.0 {
            return 0.0;
        }
        let dt = dt_real_s * self.relogio_velocidade.max(0.0);
        self.aplicar_tempo_simulado(dt);
        dt
    }

    /// Passo manual do simulador, mesmo pausado: avanca o tempo
    /// simulado dado, em segundos, para ver clima, ceu e nuvem
    /// mudando de forma controlada.
    pub fn passo_relogio(&mut self, dt_simulado_s: f64) {
        if dt_simulado_s > 0.0 {
            self.aplicar_tempo_simulado(dt_simulado_s);
        }
    }

    /// Slider de hora num pedido do preview: valor igual ao
    /// anterior nao mexe na hora simulada, que anda pelo
    /// relogio. Valor novo e salto manual: hora vai para o
    /// slider, a fase de rotacao e o t da astronomia acompanham
    /// o delta e o tempo atmosferico avanca o delta para a
    /// frente, sem rebobinar cobertura nem vento acumulado em
    /// salto para tras, declarado.
    pub fn definir_hora_slider(&mut self, hora_slider: f32) {
        if (hora_slider - self.hora_slider).abs() <= 1e-4 {
            return;
        }
        let delta_h = (hora_slider - self.hora_slider) as f64;
        self.hora_slider = hora_slider;
        self.hora = hora_slider.rem_euclid(24.0);
        if let Some(astro) = &mut self.astronomia {
            astro.t_dias += delta_h / 24.0;
            astro.fase_rotacao_rad = (astro.fase_rotacao_rad
                + std::f64::consts::TAU * delta_h / astro.dia_horas)
                .rem_euclid(std::f64::consts::TAU);
        }
        if delta_h > 0.0 {
            self.tempo_simulado_s += delta_h * 3600.0;
            self.tempo_atm_pendente_s += delta_h * 3600.0;
        }
    }

    /// Um pedido do preview com o relogio da interface:
    /// velocidade, pausa e passo. Avanca pelo tempo real
    /// decorrido desde o pedido anterior, em lote, com a
    /// velocidade e a pausa que valiam durante o intervalo.
    /// Primeiro pedido nao avanca, despausar nao salta o tempo
    /// pausado e passo so aplica quando o valor muda, uma vez
    /// por mudanca, nao a cada pedido do timer. Devolve os
    /// segundos simulados aplicados neste pedido.
    pub fn relogio_pedido(&mut self, velocidade: f64, pausado: bool, passo_s: f64) -> f64 {
        let agora = Instant::now();
        let dt_real = self
            .relogio_ultimo
            .map(|u| agora.duration_since(u).as_secs_f64())
            .unwrap_or(0.0);
        self.relogio_ultimo = Some(agora);
        let mut aplicado = 0.0;
        if !self.relogio_pausado_anterior && dt_real > 0.0 {
            aplicado = dt_real * self.relogio_velocidade_anterior.max(0.0);
            self.aplicar_tempo_simulado(aplicado);
        }
        self.relogio_velocidade = velocidade;
        self.relogio_pausado = pausado;
        self.relogio_velocidade_anterior = velocidade;
        self.relogio_pausado_anterior = pausado;
        if (passo_s - self.passo_anterior_s).abs() > 1e-9 {
            self.passo_anterior_s = passo_s;
            if passo_s > 0.0 {
                self.passo_relogio(passo_s);
                aplicado += passo_s;
            }
        }
        aplicado
    }

    /// Dt atmosferico manual da interface, uma vez por mudanca
    /// de valor: acumula para a proxima geracao de ceu aplicar
    /// em lote, sem repetir a cada pedido do timer.
    pub fn dt_atm_pedido(&mut self, dt_s: f64) {
        if (dt_s - self.dt_atm_anterior_s).abs() <= 1e-9 {
            return;
        }
        self.dt_atm_anterior_s = dt_s;
        if dt_s > 0.0 && self.tempo_atm.is_some() {
            self.tempo_atm_pendente_s += dt_s;
        }
    }

    /// Tempo de animacao da agua vindo da interface: entra pelo
    /// delta entre pedidos, somando ao que o relogio ja avancou
    /// em vez de sobrescrever.
    pub fn tempo_animacao_pedido(&mut self, tempo: f32) {
        match self.tempo_animacao_interface {
            None => self.tempo_animacao = tempo,
            Some(anterior) => {
                let delta = (tempo - anterior).max(0.0);
                self.tempo_animacao =
                    (self.tempo_animacao as f64 + delta as f64).rem_euclid(3600.0) as f32;
            }
        }
        self.tempo_animacao_interface = Some(tempo);
    }

    /// Aplica o tempo atmosferico pendente ao estado do nucleo
    /// uma unica vez, em lote, e deixa o pedido de ceu com dt
    /// zero e sem reiniciar: a chave do cache da Ishtar carrega
    /// o estado acumulado em balde de 60 s, entao acerto de
    /// cache nao congela a nuvem nem reaplica o dt. Reinicio
    /// declarado so quando o preset troca, quem chama marca.
    fn aplicar_tempo_atm_pendente(&mut self, elev: f32) {
        let Some(atm) = &mut self.tempo_atm else {
            self.tempo_atm_pendente_s = 0.0;
            return;
        };
        if !atm.reiniciar && self.tempo_atm_pendente_s <= 0.0 {
            return;
        }
        let pendente = self.tempo_atm_pendente_s;
        let mut aplicar = *atm;
        aplicar.dt_sim = pendente;
        ishtar::definir_tempo_atm(&aplicar, elev as f64);
        atm.estado_s = if atm.reiniciar { pendente } else { atm.estado_s + pendente };
        atm.dt_sim = 0.0;
        atm.reiniciar = false;
        self.tempo_atm_pendente_s = 0.0;
    }

    fn aplicar_tempo_simulado(&mut self, dt_s: f64) {
        self.tempo_simulado_s += dt_s;
        self.hora = (self.hora as f64 + dt_s / 3600.0).rem_euclid(24.0) as f32;
        if let Some(astro) = &mut self.astronomia {
            astro.t_dias += dt_s / 86_400.0;
            astro.fase_rotacao_rad = (astro.fase_rotacao_rad
                + std::f64::consts::TAU * dt_s / (astro.dia_horas * 3600.0))
                .rem_euclid(std::f64::consts::TAU);
        }
        // Tempo atmosferico: dt acumula e aplica na proxima
        // geracao de ceu, com vento acumulado por camada e
        // transicao de cobertura no nucleo Fortran.
        self.tempo_atm_pendente_s += dt_s;
        // Agua anima no tempo simulado, com volta para o f32 nao
        // perder precisao em sessao longa acelerada.
        self.tempo_animacao = (self.tempo_animacao as f64 + dt_s).rem_euclid(3600.0) as f32;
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


    /// Visibilidade Vk de um sol na grade pedida, fracao do disco
    /// visivel por celula com sombra de terreno e copas daquele
    /// sol, cache por direcao quantizada em 0,25 grau: mapa so
    /// recalcula quando o sol move mais que cerca de 0,25 grau,
    /// receita dos amigos. Sol com elevacao ate -0,27 grau nao
    /// entra na soma e devolve zeros sem varredura.
    pub fn sombra_sol(&mut self, lado: usize, elev: f32, azim: f32) -> Result<Vec<f32>, String> {
        if (elev as f64) <= -0.27f64.to_radians() {
            return Ok(vec![0.0; lado * lado]);
        }
        let passo = 0.25f64.to_radians();
        let chave = (
            lado,
            ((elev as f64) / passo).round() as i64,
            (((azim as f64).rem_euclid(std::f64::consts::TAU)) / passo).round() as i64,
            self.semente,
        );
        if let Some(v) = self.sombra_cache.get(&chave) {
            return Ok(v.clone());
        }
        let mundo_m = self.mundo.mundo_m as f64;
        let mar_m = self.mundo.mar_m as f64;
        let mut vis = if lado == self.mundo.n {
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
        // Copas das arvores do scatter dela ocluem com transmitancia
        // de folhagem na direcao deste sol, buckets de chunk no
        // Fortran. M adaptativo: no maximo cerca de 12 mil copas
        // por chamada, amostra deterministica pelo indice.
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
        // Teto simples do cache: tempo acelerado gira o sol e cada
        // balde de 0,25 grau guarda um mapa; despeja tudo ao passar
        // de 64 mapas, declarado, em vez de crescer sem limite.
        if self.sombra_cache.len() >= 64 {
            self.sombra_cache.clear();
        }
        self.sombra_cache.insert(chave, vis.clone());
        Ok(vis)
    }

    /// Vk de cada sol atual, na mesma ordem de `sois_atuais`.
    /// Custo linear no numero de sois acima de -0,27 grau, cada
    /// um com seu cache de 0,25 grau.
    pub fn sombras_sois(&mut self, lado: usize) -> Result<Vec<Vec<f32>>, String> {
        let sois = self.sois_atuais()?;
        let mut saida = Vec::with_capacity(sois.len());
        for sol in &sois {
            saida.push(self.sombra_sol(lado, sol.elevacao_rad, sol.azimute_rad)?);
        }
        Ok(saida)
    }

    /// Visibilidade combinada ponderada pela intensidade e pela
    /// fracao do disco de cada sol, para camada de sombra e fator
    /// de ambiente. A direta de verdade soma por sol no Fortran,
    /// isto aqui e so o resumo de um canal.
    pub fn sombra(&mut self, lado: usize) -> Result<Vec<f32>, String> {
        let sois = self.sois_atuais()?;
        let sombras = self.sombras_sois(lado)?;
        Ok(combinar_sombras(&sois, &sombras, lado * lado))
    }

    /// Terreno iluminado somando a direta de cada sol no Fortran,
    /// Ld = rho/pi soma_k Ek Tatm,k Tnuvem,k Vk max(0, N.sk), com
    /// Tatm e Tnuvem dobrados na intensidade relativa declarada e
    /// Vk de terreno e copas daquele sol. Ambiente azulado pos
    /// pela visibilidade combinada.
    pub fn terreno_iluminado(&mut self, lado: usize) -> Result<Textura, String> {
        let sois = self.sois_atuais()?;
        let sombras = self.sombras_sois(lado)?;
        let iluminacoes: Vec<SolIluminacao> = sois.iter().map(|s| s.iluminacao()).collect();
        let mundo_m = self.mundo.mundo_m as f64;
        let mar_m = self.mundo.mar_m as f64;
        let mut base = if lado == self.mundo.n {
            ishtar::gerar_campos_sois(&self.campos(), &iluminacoes, &sombras)?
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
            ishtar::gerar_campos_sois(&campos, &iluminacoes, &sombras)?
        };
        let combinada = combinar_sombras(&sois, &sombras, lado * lado);
        aplicar_vis_luz(&mut base, &combinada);
        Ok(base)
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
        let (elev, azim, _) = self.sol_atual()?;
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
        // Vk combinado entra tambem na agua: segundo sol atras do
        // morro nao ilumina a superficie, receita dos amigos.
        let vis_sombra = if matches!(camada, Camada::Composto | Camada::Iluminacao | Camada::Agua) {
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
        let misturar = |mut base: Textura, agua: &Textura, vis: Option<&[f32]>| -> Textura {
            for k in 0..lado * lado {
                if cp.mask[k] == 1 && cp.profundidade[k] > 0.05 {
                    let prof = cp.profundidade[k].clamp(0.0, 60.0) / 60.0;
                    let peso = 0.55 + prof * 0.45;
                    // Esol e brilho da agua escalam pelo Vk
                    // combinado da celula, ambiente de ceu fica.
                    let vk = vis.map(|v| v.get(k).copied().unwrap_or(1.0)).unwrap_or(1.0);
                    let fator_agua = 0.35 + 0.65 * vk.clamp(0.0, 1.0);
                    for canal in 0..3 {
                        let a = agua.rgba[k * 4 + canal] as f32 * fator_agua;
                        let b = base.rgba[k * 4 + canal] as f32;
                        base.rgba[k * 4 + canal] = (a * peso + b * (1.0 - peso)).min(255.0) as u8;
                    }
                }
            }
            base
        };
        match camada {
            Camada::Tipo => ishtar::gerar_campos(&campos, false, elev, azim),
            Camada::Iluminacao => {
                let _ = campos;
                self.terreno_iluminado(lado)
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
                Ok(misturar(base, agua.as_ref().unwrap(), vis_sombra.as_deref()))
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
                let _ = campos;
                let base = self.terreno_iluminado(lado)?;
                let cp = self.campos_preview(lado);
                let misturar2 = |mut base: Textura, agua: &Textura| -> Textura {
                    for k in 0..lado * lado {
                        if cp.mask[k] == 1 && cp.profundidade[k] > 0.05 {
                            let prof = cp.profundidade[k].clamp(0.0, 60.0) / 60.0;
                            let peso = 0.55 + prof * 0.45;
                            let vk = vis_sombra.as_ref()
                                .map(|v| v.get(k).copied().unwrap_or(1.0))
                                .unwrap_or(1.0);
                            let fator_agua = 0.35 + 0.65 * vk.clamp(0.0, 1.0);
                            for canal in 0..3 {
                                let a = agua.rgba[k * 4 + canal] as f32 * fator_agua;
                                let b = base.rgba[k * 4 + canal] as f32;
                                base.rgba[k * 4 + canal] =
                                    (a * peso + b * (1.0 - peso)).min(255.0) as u8;
                            }
                        }
                    }
                    base
                };
                let base = misturar2(base, agua.as_ref().unwrap());
                Ok(aplicar_overlay(base, overlay.as_ref().unwrap()))
            }
            Camada::Sombra => {
                let base = ishtar::gerar_campos(&campos, false, elev, azim)?;
                let _ = campos;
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
            Camada::Iluminacao => self.terreno_iluminado(self.mundo.n),
            Camada::Ceu => self.textura_ceu(512, 256),
            Camada::Agua => {
                let mut pedido = Pedido::novo(Tipo::Agua, self.semente, n, n);
                pedido.sol_elev = elev;
                pedido.sol_azim = azim;
                pedido.astronomia = self.astronomia;
                pedido.tempo = self.tempo_animacao;
                let agua = self.mecanismo.atender(pedido)?.0;
                let vis = self.sombra(self.mundo.n)?;
                Ok(self.misturar_agua(agua, Some(&vis)))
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
        // Tempo simulado acumulado aplica uma vez aqui: vento
        // acumulado por camada e transicao de cobertura andam o
        // dt inteiro, sem recalcular ceu a cada quadro.
        self.aplicar_tempo_atm_pendente(elev);
        pedido.tempo_atm = self.tempo_atm;
        // Vk do observador por sol no centro do mundo, declarado:
        // o feixe crepuscular de cada sol respeita o morro entre
        // o centro e ele. No 3D quem chama passa a celula da
        // camera em textura_ceu_observador.
        pedido.vis_feixe = self.vis_feixe_centro()?;
        // com astronomia, a efemeride posiciona sois e luas e a
        // chave completa do cache da Ishtar inclui a astronomia
        pedido.astronomia = self.astronomia;
        Ok(self.mecanismo.atender(pedido)?.0)
    }

    /// Vk de cada sol numa celula da grade de lado dado, para o
    /// feixe crepuscular do observador.
    pub fn vis_feixe_celula(&mut self, lado: usize, i: usize, j: usize) -> Result<[f64; 4], String> {
        let sombras = self.sombras_sois(lado)?;
        let mut vk = [1.0f64; 4];
        for (k, vis) in sombras.iter().enumerate().take(4) {
            let idx = j.min(lado - 1) * lado + i.min(lado - 1);
            vk[k] = vis.get(idx).copied().unwrap_or(1.0) as f64;
        }
        Ok(vk)
    }

    fn vis_feixe_centro(&mut self) -> Result<[f64; 4], String> {
        self.vis_feixe_celula(256, 128, 128)
    }

    /// Panorama de ceu com Vk do observador dado, celula da
    /// camera no 3D: mesmo caminho de textura_ceu, feixe de cada
    /// sol atras do morro apagado.
    pub fn textura_ceu_observador(
        &mut self,
        largura: u32,
        altura: u32,
        vis_feixe: [f64; 4],
    ) -> Result<Textura, String> {
        let (elev, azim, _) = self.sol_atual()?;
        let mut pedido = Pedido::novo(Tipo::Ceu, self.semente, largura, altura);
        pedido.sol_elev = elev;
        pedido.sol_azim = azim;
        pedido.genero_nuvem = self.genero_nuvem;
        self.aplicar_tempo_atm_pendente(elev);
        pedido.tempo_atm = self.tempo_atm;
        pedido.astronomia = self.astronomia;
        pedido.vis_feixe = vis_feixe;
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
        self.textura_terreno_ishtar_lado(1024)
    }

    /// Terreno e sombra num lado maximo dado: o relogio acelerado
    /// do 3D pede lado menor para a sombra acompanhar o sol sem
    /// travar o quadro, e o lado cheio volta com o relogio lento
    /// ou pausado, declarado.
    pub fn textura_terreno_ishtar_lado(&mut self, lado_max: usize) -> Result<Textura, String> {
        let (elev, azim, _) = self.sol_atual()?;
        let n = self.mundo.n;
        let lado = n.min(lado_max.max(64));
        let lado32 = lado as u32;
        // Terreno somando a direta de cada sol com o Vk dele.
        let mut base = self.terreno_iluminado(lado)?;
        let vis = self.sombra(lado)?;
        let mut pedido = Pedido::novo(Tipo::Agua, self.semente, lado32, lado32);
        pedido.sol_elev = elev;
        pedido.sol_azim = azim;
        pedido.astronomia = self.astronomia;
        pedido.tempo = if lado == n {
            self.hora
        } else {
            (self.hora * 2.0).round() / 2.0
        };
        let agua = self.mecanismo.atender(pedido)?.0;
        if lado == n {
            return Ok(self.misturar_sobre(base, &agua, Some(&vis)));
        }
        let cp = self.campos_preview(lado);
        for k in 0..lado * lado {
            if cp.mask[k] == 1 && cp.profundidade[k] > 0.05 {
                let profundidade = cp.profundidade[k].clamp(0.0, 60.0) / 60.0;
                let peso = 0.55 + profundidade * 0.45;
                let vk = vis.get(k).copied().unwrap_or(1.0).clamp(0.0, 1.0);
                let fator_agua = 0.35 + 0.65 * vk;
                for canal in 0..3 {
                    let a = agua.rgba[k * 4 + canal] as f32 * fator_agua;
                    let b = base.rgba[k * 4 + canal] as f32;
                    base.rgba[k * 4 + canal] = (a * peso + b * (1.0 - peso)).min(255.0) as u8;
                }
            }
        }
        Ok(base)
    }

    fn misturar_agua(&self, agua: Textura, vis: Option<&[f32]>) -> Textura {
        let base = self.textura_cor_enki();
        self.misturar_sobre(base, &agua, vis)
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
    fn misturar_sobre(&self, mut base: Textura, agua: &Textura, vis: Option<&[f32]>) -> Textura {
        let nn = self.mundo.n * self.mundo.n;
        for k in 0..nn {
            if self.mundo.mask[k] == 1 && self.superficie.profundidade[k] > 0.05 {
                let profundidade = self.superficie.profundidade[k].clamp(0.0, 60.0) / 60.0;
                let peso = 0.55 + profundidade * 0.45;
                let vk = vis
                    .map(|v| v.get(k).copied().unwrap_or(1.0))
                    .unwrap_or(1.0)
                    .clamp(0.0, 1.0);
                let fator_agua = 0.35 + 0.65 * vk;
                for canal in 0..3 {
                    let a = agua.rgba[k * 4 + canal] as f32 * fator_agua;
                    let b = base.rgba[k * 4 + canal] as f32;
                    base.rgba[k * 4 + canal] = (a * peso + b * (1.0 - peso)).min(255.0) as u8;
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


    // Sombra por sol, relogio do simulador e editor de ceu.
    {
        servidor.astronomia = Astronomia::preset("dois-sois");
        let sois = servidor.sois_atuais()?;
        let sombras = servidor.sombras_sois(192)?;
        let combinada = servidor.sombra(192)?;
        let difere = sombras.len() == 2
            && sombras[0].iter().zip(&sombras[1])
                .any(|(a, b)| (a - b).abs() > 0.05);
        conferir(
            sois.len() == 2 && difere
                && combinada.iter().all(|v| (0.0..=1.0).contains(v)),
            format!(
                "sombra por sol dois-sois: Vk dos dois diferem, combinada valida, pesos {:.3} e {:.3}",
                sois[0].peso(), sois[1].peso()
            ),
        )?;
        // Cache por 0,25 grau: mover 0,1 grau reusa o mapa exato,
        // mover 1 grau recalcula.
        let a = servidor.sombra_sol(192, 0.50, 0.70)?;
        let b = servidor.sombra_sol(192, 0.50 + 0.1f32.to_radians(), 0.70)?;
        conferir(
            a == b,
            "cache de sombra reusa mapa dentro de 0,25 grau".to_string(),
        )?;
        // Custo linear medido: 1, 2 e 4 sois em direcoes novas.
        let mut tempos = Vec::new();
        for n_sois in [1usize, 2, 4] {
            // Minimo de tres repeticoes em direcoes novas: tempo de
            // parede unico nesta VM compartilhada estourava a margem
            // por contencao, sem mudar o limiar da checagem.
            let mut melhor = f64::MAX;
            for rep in 0..3 {
                let t = Instant::now();
                for k in 0..n_sois {
                    let _ = servidor.sombra_sol(
                        256,
                        0.40 + 0.05 * k as f32 + 0.01 * n_sois as f32
                            + 0.11 * rep as f32,
                        0.30 + 0.70 * k as f32 + 0.03 * rep as f32,
                    )?;
                }
                melhor = melhor.min(t.elapsed().as_secs_f64() * 1000.0);
            }
            tempos.push(melhor);
        }
        println!(
            "custo sombra por sol 256: 1 sol {:.1} ms, 2 sois {:.1} ms, 4 sois {:.1} ms",
            tempos[0], tempos[1], tempos[2]
        );
        conferir(
            tempos[2] < tempos[0] * 8.0 + 50.0,
            format!(
                "custo de sombra linear no numero de sois: {:.1} {:.1} {:.1} ms",
                tempos[0], tempos[1], tempos[2]
            ),
        )?;
        // Editor de ceu: quantidades e limites.
        let mut editor = Astronomia::preset("galaxia").unwrap()
            .com_quantidades(4, 3);
        editor.ganho_galaxia = 5.0;
        editor.cor_forte = 2.0;
        editor.validar_editor();
        servidor.astronomia = Some(editor);
        let estado = servidor.estado_astronomia()?.expect("estado").clone();
        conferir(
            estado.sois.len() == 4 && estado.luas.len() == 3
                && editor.ganho_galaxia <= 1.0 && editor.cor_forte <= 1.0,
            "editor de ceu 4 sois 3 luas com limites validados".to_string(),
        )?;
        // Relogio: pausa nao anda, passo anda, velocidade multiplica.
        servidor.astronomia = Astronomia::preset("dois-sois");
        servidor.genero_nuvem = GeneroNuvem::Tempo;
        servidor.tempo_atm = TempoAtmosferico::preset("convectivo");
        servidor.hora = 10.0;
        servidor.relogio_pausado = true;
        servidor.relogio_velocidade = 3600.0;
        let parado = servidor.avancar_relogio(10.0);
        servidor.relogio_pausado = false;
        let andou = servidor.avancar_relogio(1.0);
        let hora_depois = servidor.hora;
        servidor.passo_relogio(1800.0);
        let ceu = servidor.textura_ceu(192, 96)?;
        conferir(
            parado == 0.0 && andou == 3600.0
                && (hora_depois - 11.0).abs() < 0.01
                && (servidor.hora - 11.5).abs() < 0.01
                && !ceu.rgba.is_empty(),
            format!(
                "relogio do simulador pausa passo e velocidade: hora {:.2} simulado {:.0} s",
                servidor.hora, servidor.tempo_simulado_s
            ),
        )?;
        servidor.genero_nuvem = GeneroNuvem::Cumulus;
        servidor.tempo_atm = None;
        servidor.astronomia = None;
        servidor.hora = 10.5;
    }

    // Relogio no preview, bug de Mateus em 2026-12-29: slider
    // fixo nao reseta a hora, pedido avanca pelo tempo real,
    // pausa nao salta, passo repetido nao repete e slider novo
    // e salto manual. Sequencia igual a do preview-server.
    {
        servidor.astronomia = Astronomia::preset("dois-sois");
        servidor.genero_nuvem = GeneroNuvem::Tempo;
        servidor.tempo_atm = TempoAtmosferico::preset("convectivo");
        servidor.hora = 12.0;
        servidor.hora_slider = 12.0;
        let ceu0 = servidor.textura_ceu(192, 96)?;
        let estado0 = servidor.tempo_atm.unwrap().estado_s;
        let primeiro = servidor.relogio_pedido(86400.0, false, 0.0);
        std::thread::sleep(std::time::Duration::from_millis(60));
        let aplicado = servidor.relogio_pedido(86400.0, false, 0.0);
        let hora_andando = servidor.hora;
        servidor.atualizar(semente, 12.0, GeneroNuvem::Tempo);
        let ceu1 = servidor.textura_ceu(192, 96)?;
        let estado1 = servidor.tempo_atm.unwrap().estado_s;
        conferir(
            primeiro == 0.0 && aplicado > 3600.0
                && (hora_andando - 12.0).abs() > 0.5
                && (servidor.hora - hora_andando).abs() < 0.01
                && ceu1.rgba != ceu0.rgba
                && estado1 - estado0 > 3600.0,
            format!(
                "relogio preview 86400 slider fixo: aplicado {aplicado:.0} s hora {hora_andando:.2} estado atm {estado0:.0} para {estado1:.0} s ceu mudou"
            ),
        )?;
        // Pausa: intervalo pausado nao entra ao despausar e passo
        // com o mesmo valor nao repete a cada pedido.
        servidor.relogio_pedido(86400.0, true, 600.0);
        let hora_passo = servidor.hora;
        std::thread::sleep(std::time::Duration::from_millis(30));
        let repetido = servidor.relogio_pedido(86400.0, true, 600.0);
        let despausou = servidor.relogio_pedido(86400.0, false, 600.0);
        conferir(
            repetido == 0.0 && despausou == 0.0
                && (servidor.hora - hora_passo).abs() < 0.01,
            format!(
                "relogio preview pausa e passo unico: repetido {repetido:.0} s despausar {despausou:.0} s hora {hora_passo:.2}"
            ),
        )?;
        // Slider novo e salto manual e o dt atmosferico manual
        // vale uma vez por mudanca de valor.
        servidor.atualizar(semente, 18.0, GeneroNuvem::Tempo);
        let _ = servidor.textura_ceu(192, 96)?;
        let estado2 = servidor.tempo_atm.unwrap().estado_s;
        servidor.dt_atm_pedido(3600.0);
        servidor.dt_atm_pedido(3600.0);
        let _ = servidor.textura_ceu(192, 96)?;
        let estado3 = servidor.tempo_atm.unwrap().estado_s;
        conferir(
            (servidor.hora - 18.0).abs() < 0.01
                && (estado3 - estado2 - 3600.0).abs() < 0.01,
            format!(
                "relogio preview salto manual e dt atm unico: hora {:.2} estado {estado2:.0} para {estado3:.0} s",
                servidor.hora
            ),
        )?;
        servidor.genero_nuvem = GeneroNuvem::Cumulus;
        servidor.tempo_atm = None;
        servidor.astronomia = None;
        servidor.hora = 10.5;
        servidor.hora_slider = 10.5;
        servidor.relogio_pausado = false;
        servidor.relogio_velocidade = 60.0;
    }

    // Relogio no 3D, bugs de Mateus em 2026-12-29: preview 2D
    // mudava e o 3D nao, depois ceu mudando do nada em qualidade
    // baixa. Panorama sempre HD 1024x512, mistura suave entre
    // geracoes e veu animado no shader. Simulacao headless do
    // caminho do jogar3d a 86400: trocas em HD, hashes e horas
    // distintos, terreno com sombra junto e diferenca por passo
    // da transicao bem menor que a troca seca.
    {
        let mundo3d = fixture(semente, 128);
        let mut servidor3d = Servidor::novo(mundo3d, semente, 12.0);
        servidor3d.genero_nuvem = GeneroNuvem::Tempo;
        servidor3d.tempo_atm = TempoAtmosferico::preset("convectivo");
        servidor3d.relogio_velocidade = 86400.0;
        let atualizacoes = crate::render3d::simular_relogio_3d(servidor3d, 86400.0, 16.0);
        let mut hashes: Vec<u64> = atualizacoes
            .iter()
            .map(|a| ishtar::fnv1a64(&a.ceu.rgba))
            .collect();
        hashes.sort_unstable();
        hashes.dedup();
        let horas_distintas = {
            let mut horas: Vec<i64> = atualizacoes
                .iter()
                .map(|a| (a.hora * 10.0).round() as i64)
                .collect();
            horas.sort_unstable();
            horas.dedup();
            horas.len()
        };
        let com_terreno = atualizacoes.iter().filter(|a| a.terreno.is_some()).count();
        // Transicao suave: quadros interpolados em passos de
        // 0,25 s reais ao longo de TRANSICAO_CEU_S entre os dois
        // primeiros panoramas HD. Diferenca maxima por passo
        // tem que ficar bem abaixo da troca seca inteira.
        let (dif_seca, dif_passo) = if atualizacoes.len() >= 2 {
            let a = &atualizacoes[0].ceu.rgba;
            let b = &atualizacoes[1].ceu.rgba;
            let seca = crate::render3d::diferenca_media_rgba(a, b);
            let passos = (crate::render3d::TRANSICAO_CEU_S / 0.25) as usize;
            let mut anterior = a.clone();
            let mut maior = 0.0f64;
            for k in 1..=passos {
                let quadro = crate::render3d::misturar_rgba(
                    a,
                    b,
                    k as f32 / passos as f32,
                );
                maior = maior.max(crate::render3d::diferenca_media_rgba(
                    &anterior, &quadro,
                ));
                anterior = quadro;
            }
            (seca, maior)
        } else {
            (0.0, f64::INFINITY)
        };
        conferir(
            atualizacoes.len() >= 2
                && hashes.len() >= 2
                && horas_distintas >= 2
                && atualizacoes
                    .iter()
                    .all(|a| a.largura_ceu == crate::render3d::LARGURA_CEU_HD)
                && com_terreno >= 1
                && atualizacoes.iter().all(|a| !a.sois.is_empty())
                && dif_passo < dif_seca * 0.35,
            format!(
                "relogio 3d 86400 ceu HD dinamico: {} trocas, {} hashes, {} horas, panorama {}x{}, terreno {}x, geracao {:.0} a {:.0} ms, troca seca {:.2} por canal, passo transicao {:.2}",
                atualizacoes.len(),
                hashes.len(),
                horas_distintas,
                atualizacoes.first().map(|a| a.largura_ceu).unwrap_or(0),
                atualizacoes.first().map(|a| a.largura_ceu / 2).unwrap_or(0),
                com_terreno,
                atualizacoes.iter().map(|a| a.geracao_ms).fold(f64::MAX, f64::min),
                atualizacoes.iter().map(|a| a.geracao_ms).fold(0.0, f64::max),
                dif_seca,
                dif_passo,
            ),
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


    // Nucleos por fracao e textura de material no terreno.
    conferir(
        resolver_nucleos("1/8", 4) == Ok(1)
            && resolver_nucleos("1/4", 4) == Ok(1)
            && resolver_nucleos("1/2", 4) == Ok(2)
            && resolver_nucleos("todos", 4) == Ok(4)
            && resolver_nucleos("1/8", 16) == Ok(2)
            && resolver_nucleos("3", 16) == Ok(3)
            && resolver_nucleos("25%", 16) == Ok(4)
            && resolver_nucleos("0", 4).is_err()
            && resolver_nucleos("2/1", 4).is_err(),
        "nucleos por fracao resolve 1/8, 1/4, 1/2, todos, numero e percentual".to_string(),
    )?;
    {
        let tipo = servidor.camada(Camada::Tipo)?;
        let cores: std::collections::HashSet<&[u8]> =
            tipo.rgba.chunks_exact(4).collect();
        conferir(
            cores.len() > 2000,
            format!("terreno com textura de material, {} cores na camada tipo", cores.len()),
        )?;
        let mat = ishtar::gerar_material(ishtar::Material::Copa, 7, 128, 128, 8.0)?;
        conferir(
            mat.cor.rgba.len() == 128 * 128 * 4 && mat.normal.rgba.len() == 128 * 128 * 4,
            "material copa da Ishtar com cor e normal para arvore".to_string(),
        )?;
    }
    // Textura no modelo dela, escopo estrito: Mateus corrigiu
    // em 2026-12-29 que o modelo 3D da Haruna ja vem com folha
    // e pediu so textura, nada de geometria nova. O modelo sai
    // da mesma chamada do set_props dela e a geometria confere
    // identica, madeira, folhinha assada e tufo.
    {
        use crate::render3d::{
            agrupar_arvores_enki, chave_modelo_arvore, modelo_arvore_enki,
            densidade_nevoa_vista, parametros_especie, props_sem_arvores, tamanho_buffer, COR_NEVOA,
            INSTANCIA_ARVORE_BYTES, MATRIZ_TUFO_BYTES, UNIFORM_AGUA_BYTES,
            UNIFORM_ARVORE_BYTES, UNIFORM_CEU_BYTES, UNIFORM_CIDADE_BYTES,
            UNIFORM_QUEDA_BYTES,
        };
        let folha = ishtar::gerar_material(ishtar::Material::Folha, 7, 128, 128, 2.0)?;
        let alfas: Vec<u8> = folha.cor.rgba.iter().skip(3).step_by(4).copied().collect();
        let alfa_min = *alfas.iter().min().unwrap_or(&255);
        let alfa_max = *alfas.iter().max().unwrap_or(&0);
        let recortados = alfas.iter().filter(|&&a| a < 107).count();
        conferir(
            alfa_min < 40 && alfa_max > 220 && recortados > alfas.len() / 20,
            format!(
                "alfa da folha recorta, minimo {alfa_min}, maximo {alfa_max}, {} de {} pixels abaixo do limiar",
                recortados,
                alfas.len()
            ),
        )?;
        // Nevoa unica da cena, foto de Mateus em 2026-12-29
        // com arvore branca lavada: passe do EET a 0,01863 por
        // metro saturava a 100 m enquanto terreno dela, com
        // 1,6 dividido pela vista, quase nao tinha nevoa.
        // Agora densidade e cor sao as do terreno em arvore,
        // cidade, agua e queda, por uniform.
        let densidade = densidade_nevoa_vista(9_000.0, 12_000.0);
        let nevoa = |d: f32| 1.0 - (-(d * densidade).powf(1.7)).exp();
        let nevoa_velha = |d: f32| 1.0 - (-(d * 0.01863f32).powf(1.7)).exp();
        conferir(
            (densidade - 1.6 / 9_000.0).abs() < 1e-9
                && COR_NEVOA == [0.58, 0.65, 0.74]
                && nevoa(50.0) < 0.001
                && nevoa(500.0) < 0.03
                && nevoa(9_000.0) > 0.85
                && nevoa_velha(100.0) > 0.90
                && include_str!("arvore_ishtar.wgsl").contains("dcam * cam.extra.x")
                && include_str!("cidade_marduk.wgsl").contains("dcam * cam.extra.x")
                && include_str!("agua_ishtar.wgsl").contains("dcam * cam.params.x")
                && include_str!("queda_ishtar.wgsl").contains("dcam * cam.params.x")
                && !include_str!("arvore_ishtar.wgsl").contains("0.01863")
                && include_str!("queda_ishtar.wgsl").contains("janela"),
            format!(
                "nevoa unica do terreno: densidade {:.6} com vista 9000 m, {:.2} por cento a 50 m, {:.1} a 500 m, {:.1} a 9000 m, velha 0,01863 dava {:.1} a 100 m",
                densidade,
                nevoa(50.0) * 100.0,
                nevoa(500.0) * 100.0,
                nevoa(9_000.0) * 100.0,
                nevoa_velha(100.0) * 100.0
            ),
        )?;
        let comum = (0..enki::terrain::scatter::SPECIES.len() as u16)
            .find(|&id| enki::terrain::scatter::species_name(id) == "CommonTree")
            .unwrap_or(3);
        let (crescida, tufo) = modelo_arvore_enki(comum, 1);
        let (crescida2, tufo2) = modelo_arvore_enki(comum, 1);
        conferir(
            crescida.wood > 0
                && crescida.wood < crescida.mesh.idx.len()
                && !crescida.tufts.is_empty()
                && !tufo.idx.is_empty()
                && crescida.mesh.pos == crescida2.mesh.pos
                && crescida.mesh.idx == crescida2.mesh.idx
                && crescida.wood == crescida2.wood
                && tufo.pos == tufo2.pos
                && tufo.idx == tufo2.idx,
            format!(
                "modelo da Haruna intacto: madeira {} triangulos, folhinha {} triangulos, {} tufos de {} triangulos, altura {:.1} m, deterministico",
                crescida.wood / 3,
                (crescida.mesh.idx.len() - crescida.wood) / 3,
                crescida.tufts.len(),
                tufo.idx.len() / 3,
                crescida.mesh.height()
            ),
        )?;
        let outono = parametros_especie("BirchTree_Autumn").0;
        let pinheiro = parametros_especie("PineTree").0;
        let betula_tronco = parametros_especie("BirchTree").1;
        conferir(
            outono[0] > 0.9 && outono[1] < 0.6 && pinheiro[1] > pinheiro[0] * 4.0
                && betula_tronco[0] > 0.85,
            "tinta por especie outono laranja, pinheiro verde escuro, betula tronco claro".to_string(),
        )?;
        let props: Vec<enki::render::PropInst> = servidor
            .props
            .iter()
            .map(|q| enki::render::PropInst {
                species: q.species,
                pos: [q.x, q.y, q.z],
                height: enki::terrain::scatter::species_height(q.species) * q.scale,
                rot: q.rot,
            })
            .collect();
        let mut alturas: std::collections::HashMap<u32, f32> = std::collections::HashMap::new();
        for q in &props {
            if enki::terrain::scatter::species_kind(q.species)
                == enki::terrain::scatter::Kind::Tree
            {
                let chave = chave_modelo_arvore(q);
                alturas.entry(chave).or_insert_with(|| {
                    modelo_arvore_enki(q.species, chave >> 16).0.mesh.height()
                });
            }
        }
        let t0 = std::time::Instant::now();
        let grupos = agrupar_arvores_enki(&props, &alturas);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let grupos2 = agrupar_arvores_enki(&props, &alturas);
        let total: usize = grupos.values().map(|g| g.len()).sum();
        let sem = props_sem_arvores(&props);
        conferir(
            total == servidor.total_arvores()
                && grupos == grupos2
                && sem.len() + total == props.len(),
            format!(
                "instancias do modelo dela {} arvores em {} modelos, geracao {:.1} ms, deterministico, sem teto novo",
                total,
                grupos.len(),
                ms
            ),
        )?;
        let sementes: std::collections::HashSet<u32> = grupos
            .values()
            .flat_map(|g| g.iter())
            .take(2000)
            .map(|t| (t[5] * 1e6) as u32)
            .collect();
        conferir(
            sementes.len() > 1500,
            format!("variacao por instancia {} sementes distintas em 2000 arvores", sementes.len()),
        )?;
        // Validacao wgpu de 2026-12-29: especie sem tufo gerava
        // mats_tufo de 4 bytes e o shader espera um mat4x4 de
        // 64 no group 1 binding 1, derrubando o 3D mesmo no
        // modo malha. Conferir todas as especies e variantes e
        // o tamanho minimo de cada buffer vazio e uniform.
        let mut modelos_sem_tufo = 0usize;
        let mut modelos_arvore = 0usize;
        for especie in 0..enki::terrain::scatter::SPECIES.len() as u16 {
            if enki::terrain::scatter::species_kind(especie)
                != enki::terrain::scatter::Kind::Tree
            {
                continue;
            }
            for variante in 0..4 {
                modelos_arvore += 1;
                if modelo_arvore_enki(especie, variante).0.tufts.is_empty() {
                    modelos_sem_tufo += 1;
                }
            }
        }
        conferir(
            tamanho_buffer(0, MATRIZ_TUFO_BYTES) == 64
                && tamanho_buffer(0, INSTANCIA_ARVORE_BYTES) == 64
                && tamanho_buffer(128, MATRIZ_TUFO_BYTES) == 128
                && UNIFORM_ARVORE_BYTES == 60 * 4
                && UNIFORM_CIDADE_BYTES == 60 * 4
                && UNIFORM_CEU_BYTES == 20 * 4
                && UNIFORM_AGUA_BYTES == 64 * 4
                && UNIFORM_QUEDA_BYTES == 36 * 4
                && include_str!("arvore_ishtar.wgsl")
                    .contains("@group(1) @binding(1) var<storage, read> mats_tufo: array<mat4x4<f32>>"),
            format!(
                "bind wgpu sem buffer curto: {modelos_sem_tufo} de {modelos_arvore} modelos de arvore sem tufo, mats e instancia vazias com 64 bytes, uniforms 240, 240, 80, 256 e 144"
            ),
        )?;
    }

    // Custo do passe de arvore, relato de Mateus em
    // 2026-12-29 de FPS caindo: sem movimento de folha, LOD
    // por distancia e contadores antes e depois numa janela
    // tipica de voo ao redor da primeira arvore.
    {
        use crate::render3d::{
            chave_modelo_arvore, custo_janela_arvores, modelo_arvore_enki,
            nivel_arvore, props_janela_pub,
        };
        let props: Vec<enki::render::PropInst> = servidor
            .props
            .iter()
            .map(|q| enki::render::PropInst {
                species: q.species,
                pos: [q.x, q.y, q.z],
                height: enki::terrain::scatter::species_height(q.species) * q.scale,
                rot: q.rot,
            })
            .collect();
        let centro = props
            .iter()
            .find(|q| {
                enki::terrain::scatter::species_kind(q.species)
                    == enki::terrain::scatter::Kind::Tree
            })
            .map(|q| q.pos)
            .unwrap_or([0.0; 3]);
        let janela = props_janela_pub(&props, centro, 600.0, 2500.0, 4);
        let mut estatisticas: std::collections::HashMap<u32, (u64, u64)> =
            std::collections::HashMap::new();
        for q in &janela {
            if enki::terrain::scatter::species_kind(q.species)
                == enki::terrain::scatter::Kind::Tree
            {
                let chave = chave_modelo_arvore(q);
                estatisticas.entry(chave).or_insert_with(|| {
                    let (crescida, tufo) = modelo_arvore_enki(q.species, chave >> 16);
                    (
                        (crescida.mesh.idx.len() / 3) as u64,
                        (crescida.tufts.len() * tufo.idx.len() / 3) as u64,
                    )
                });
            }
        }
        let (antes_n, antes_tri, depois_n, depois_tri, tufos_tri) =
            custo_janela_arvores(&janela, centro, &estatisticas);
        let shader = include_str!("arvore_ishtar.wgsl");
        conferir(
            nivel_arvore(100.0, 0.9, 0.0) == 0
                && nivel_arvore(500.0, 0.9, 0.0) == 1
                && nivel_arvore(3000.0, 0.9, 0.0) == 2
                && depois_tri < antes_tri / 2
                && !shader.contains("balanco")
                && shader.contains("dcam < 240.0"),
            format!(
                "LOD de arvore sem movimento de folha: janela de voo {antes_n} arvores e {antes_tri} triangulos sem LOD, {depois_n} arvores e {depois_tri} triangulos com LOD, tufos {tufos_tri} triangulos, corte {:.0} por cento",
                100.0 * (1.0 - depois_tri as f64 / antes_tri.max(1) as f64)
            ),
        )?;
    }

    // Cidade do Marduk: leitor OBJ e MTL validado sobre fixture
    // sintetica declarada, materiais mapeados para textura da
    // Ishtar por nome, transposicao para o centro do mundo,
    // manifesto conferido contra a malha e LOD por distancia.
    // A cidade de verdade entra por --cidade ou --marduk no 3D;
    // o smoke nao depende da pasta do gerador.
    {
        let pasta = std::env::temp_dir().join("eet-marduk-fixture");
        let pacote = crate::marduk::fixture_cidade(&pasta)?;
        let c = &pacote.lod0;
        conferir(
            c.triangulos.len() == 4
                && c.vertices.len() >= 7
                && c.materiais.len() == 3
                && c.degenerados == 0,
            format!(
                "leitor cidade Marduk: {} vertices, {} triangulos, {} materiais, poligono em leque e indice negativo",
                c.vertices.len(),
                c.triangulos.len(),
                c.materiais.len()
            ),
        )?;
        let por_nome = |nome: &str| c.materiais.iter().find(|m| m.nome == nome);
        conferir(
            por_nome("parede").map(|m| m.ishtar) == Some(ishtar::Material::Pedra)
                && por_nome("ouro").map(|m| m.brilho) == Some(0.90)
                && por_nome("misterio").map(|m| m.conhecido) == Some(false)
                && crate::marduk::material_ishtar("madeira").0 == ishtar::Material::Tronco
                && crate::marduk::material_ishtar("azul_lapis").0 == ishtar::Material::Pedra
                && crate::marduk::material_ishtar("areia").0 == ishtar::Material::Areia
                && crate::marduk::material_ishtar("grama").0 == ishtar::Material::Grama
                && crate::marduk::material_ishtar("rua").0 == ishtar::Material::Terra
                && include_str!("cidade_marduk.wgsl").contains("vec3<f32>(0.88)")
                && include_str!("cidade_marduk.wgsl").contains("difusa * 0.78"),
            "material MTL mapeado por nome para textura da Ishtar, desconhecido contado e em pedra".to_string(),
        )?;
        let deslocamento = c.transposicao([5000.0, 5000.0], 120.0);
        let (vertices_gpu, indices_gpu, grupos) = c.preparo_gpu(deslocamento);
        let centro = c.centro_local();
        conferir(
            (centro[0] + deslocamento[0] - 5000.0).abs() < 0.01
                && (centro[2] + deslocamento[2] - 5000.0).abs() < 0.01
                && (deslocamento[1] - 119.5).abs() < 0.01
                && vertices_gpu.len() == c.triangulos.len() * 3 * 12
                && indices_gpu.len() == c.triangulos.len() * 3
                && grupos.iter().map(|g| g.1).sum::<usize>() == c.triangulos.len(),
            format!(
                "transposicao da cidade para o centro do mundo, deslocamento {deslocamento:?}, preparo {} vertices de GPU em {} grupos de material",
                vertices_gpu.len() / 12,
                grupos.len()
            ),
        )?;
        conferir(
            pacote.manifesto.as_ref().map(|m| m.triangulos) == Some(Some(4))
                && pacote.conferencia.iter().all(|l| !l.contains("DIVERGE"))
                && pacote.lod1.as_ref().map(|l| l.triangulos.len()) == Some(1)
                && pacote.lod_para_distancia(100.0) == 0
                && pacote.lod_para_distancia(2000.0) == 1
                && include_str!("cidade_marduk.wgsl").contains("dcam * cam.extra.x"),
            format!(
                "manifesto da cidade confere com a malha, LOD1 longe e nevoa do terreno no passe: {:?}",
                pacote.conferencia
            ),
        )?;
        // Erro limpo em OBJ quebrado: indice fora da faixa.
        let quebrado = pasta.join("quebrado.obj");
        std::fs::write(&quebrado, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 99\n")
            .map_err(|e| e.to_string())?;
        conferir(
            crate::marduk::ler_obj(&quebrado).is_err(),
            "erro limpo em OBJ da cidade com indice fora da faixa".to_string(),
        )?;
        conferir(
            !pacote.coordenadas_mundo_enki(),
            "cidade generica sem coordenadas no manifesto nao e mundo_enki, vai para o spawn".to_string(),
        )?;
    }

    // Cidade gerada com --bin para um mundo especifico: fixture
    // sintetica declarada em coordenadas mundo_enki, centro
    // (4321, 7654) e cota 87,5 m. Deteccao pelo manifesto,
    // deslocamento zero no assentamento do render, conferencia
    // de centro e identidade contra o mundo carregado, aviso
    // forte quando o mundo e outro e caminho local intacto.
    {
        let pasta = std::env::temp_dir().join("eet-marduk-fixture-mundo");
        let pacote = crate::marduk::fixture_cidade_mundo(&pasta)?;
        let m = pacote.manifesto.as_ref().expect("manifesto da fixture");
        conferir(
            pacote.coordenadas_mundo_enki()
                && pacote.centro_mundo_xz() == [4321.0, 7654.0]
                && (pacote.cota_base_m() - 87.5).abs() < 0.001
                && m.mundo_arquivo.as_deref() == Some("mundo-fixture.bin")
                && m.mundo_chave == Some(12345678901234567890)
                && m.mundo_grade == Some(8100)
                && m.mundo_m == Some(12000.0)
                && m.mar_m == Some(0.0)
                && pacote.conferencia.iter().all(|l| !l.contains("DIVERGE")),
            format!(
                "deteccao cidade mundo_enki: centro {:?}, cota {:.1} m, arquivo {:?}, chave {:?} exata, grade {:?}, mundo {:?} m, mar {:?} m",
                pacote.centro_mundo_xz(),
                pacote.cota_base_m(),
                m.mundo_arquivo,
                m.mundo_chave,
                m.mundo_grade,
                m.mundo_m,
                m.mar_m
            ),
        )?;
        // Regiao extraida fora do centro: origem deslocada
        // converte a cidade global para a janela local, sem
        // ilha flutuando fora do terreno carregado.
        let (desloc_regiao, linhas_regiao) = crate::render3d::assentamento_cidade(
            &pacote,
            12345678901234567890,
            8100,
            12000.0,
            0.0,
            [6000.0, 6000.0],
            35.0,
            [4000.0, 7000.0],
        );
        let local = crate::render3d::assentamento_local(
            &crate::marduk::Assentamento {
                nome: "Capital".to_string(),
                tipo: "capital".to_string(),
                terreno: Some("planicie".to_string()),
                centro_x: 4321.0,
                centro_z: 7654.0,
                cota_base_m: 87.5,
                raio_m: 160.0,
                objetos: None,
                casas: None,
                depth: None,
                pai: None,
            },
            [4000.0, 7000.0],
        );
        conferir(
            desloc_regiao == [-4000.0, 0.0, -7000.0]
                && (local.centro_x - 321.0).abs() < 0.01
                && (local.centro_z - 654.0).abs() < 0.01
                && crate::render3d::grupo_na_janela([321.0, 87.5, 654.0], 160.0, 2275.0)
                && !crate::render3d::grupo_na_janela([10242.0, 80.0, 6100.0], 160.0, 2275.0)
                && linhas_regiao.iter().any(|l| l.contains("origem (4000, 7000)")),
            format!(
                "cidade global convertida para janela local com origem deslocada, grupo fora da janela cortado sem flutuar: {linhas_regiao:?}"
            ),
        )?;
        // Fundo do mundo inteiro: far unico com o teto do
        // Renderer dela, amostra so do mundo inteiro e vertice
        // global convertido pela origem da regiao. Sem isso o
        // placeholder cobria o terreno detalhado numa foto e
        // faltava terreno na outra.
        conferir(
            (crate::render3d::far_efetivo(14400.0, 12000.0, 2275.0) - 18500.0).abs() < 0.01
                && (crate::render3d::far_efetivo(9000.0, 12000.0, 2275.0) - 11750.0).abs() < 0.01
                && crate::render3d::fundo_amostra_valida(12000.0, 12000.0, 2275.0)
                && !crate::render3d::fundo_amostra_valida(12000.0, 2275.0, 2275.0)
                && crate::render3d::fundo_vertice_local(10087.0, 8950.0) == 1137.0
                && crate::render3d::fundo_vertice_local(0.0, 8950.0) == -8950.0,
            "fundo mundo inteiro: far unico 18500 com vista 14400 e 11750 com vista 9000, amostra local rejeitada, vertice global 10087 vira local 1137 com origem 8950".to_string(),
        )?;
        // Encaixe exato do fundo: pontos conhecidos da
        // amostra global convertidos pela origem da regiao,
        // triangulo so com os quatro cantos dentro da
        // mascara e nenhum vertice alem da amostra: sem
        // plano de mar largo cobrindo o vazio fora do mundo
        // com agua e chao debaixo, foto de Mateus em
        // 2026-12-30.
        {
            let amostra_fundo = crate::mundo_enki(&crate::fixture(7, 65));
            let (verts_fundo, idx_fundo) =
                crate::render3d::fundo_malha(&amostra_fundo, [8950.0, 3505.0]);
            let nv = verts_fundo.len() / 10;
            let triangulos_fora = idx_fundo.chunks_exact(3).filter(|t| {
                t.iter().any(|&ix| amostra_fundo.mask[ix as usize] == 0)
            }).count();
            conferir(
                nv == 65 * 65
                    && (verts_fundo[0] + 8950.0).abs() < 0.01
                    && (verts_fundo[2] + 3505.0).abs() < 0.01
                    && (verts_fundo[64 * 10] - (12000.0 - 8950.0)).abs() < 0.01
                    && (verts_fundo[(64 * 65 * 10) + 2] - (12000.0 - 3505.0)).abs() < 0.01
                    && verts_fundo.chunks_exact(10).enumerate().all(|(k, v)| {
                        let esperado = if amostra_fundo.mask[k] == 0
                            || amostra_fundo.height[k] < amostra_fundo.sea
                        { 1.0 } else { 0.0 };
                        v[9] == esperado
                            && v[0] >= -8950.01 && v[0] <= 3050.01
                            && v[2] >= -3505.01 && v[2] <= 8495.01
                    })
                    && triangulos_fora == 0
                    && idx_fundo.len() % 3 == 0
                    && idx_fundo.iter().all(|&ix| (ix as usize) < nv),
                format!(
                    "fundo encaixado sem vazio coberto: canto global vira local ({:.0}, {:.0}), borda leste {:.0}, borda sul {:.0}, {} vertices so da amostra, {} triangulos, {} com canto fora da mascara, nenhum plano de mar largo",
                    verts_fundo[0], verts_fundo[2], verts_fundo[64 * 10],
                    verts_fundo[(64 * 65 * 10) + 2], nv, idx_fundo.len() / 3, triangulos_fora
                ),
            )?;
        }
        // Fora da mascara nao nasce agua detalhada: quad com
        // canto fora do mundo e rejeitado, quad inteiro dentro
        // passa. Horizonte fora e mar liso do fundo, sem
        // textura esticada em listras, foto de Mateus em
        // 2026-12-29.
        conferir(
            crate::render3d::agua_quad_dentro_mascara(
                &[1, 1, 1, 1, 1, 1, 1, 1, 1],
                3,
                [(0, 0), (1, 0), (0, 1), (1, 1)],
            ) && !crate::render3d::agua_quad_dentro_mascara(
                &[1, 1, 0, 1, 1, 0, 0, 0, 0],
                3,
                [(1, 0), (2, 0), (1, 1), (2, 1)],
            ) && !crate::render3d::agua_quad_dentro_mascara(&[1, 1], 3, [(0, 0), (1, 0), (0, 1), (1, 1)]),
            "agua detalhada so dentro da mascara real: quad dentro passa, quad com canto fora do mundo e mascara curta rejeitados, horizonte fora e vazio sem agua nem chao".to_string(),
        )?;
        // Cor do fundo igual a do detalhe: mesma textura
        // Ishtar, nao cor crua do Enki. Era a divisao diagonal
        // escura na borda da regiao, foto de Mateus em
        // 2026-12-29: detalhe verde forte, fundo oliva escuro.
        {
            let amostra = crate::fixture(7, 129);
            let cores_fundo = crate::render3d::fundo_cores_ishtar(&amostra, 7, 10.5)?;
            let mut servidor_detalhe = Servidor::novo(amostra.clone(), 7, 10.5);
            let tex_detalhe = servidor_detalhe.textura_terreno_ishtar_lado(129)?;
            let media = |cores: &[[u8; 3]]| -> [f64; 3] {
                let mut s = [0f64; 3];
                for c in cores {
                    for k in 0..3 {
                        s[k] += c[k] as f64;
                    }
                }
                [s[0] / cores.len() as f64, s[1] / cores.len() as f64, s[2] / cores.len() as f64]
            };
            let mf = media(&cores_fundo);
            let mc = media(&amostra.color);
            let igual_detalhe = cores_fundo.iter().enumerate().all(|(k, c)| {
                *c == [tex_detalhe.rgba[k * 4], tex_detalhe.rgba[k * 4 + 1], tex_detalhe.rgba[k * 4 + 2]]
            });
            conferir(
                igual_detalhe
                    && mf[1] > mc[1] + 3.0
                    && crate::render3d::fundo_sol() == enki::render::SUN,
                format!(
                    "fundo com cor e sol do detalhe: textura Ishtar identica celula a celula, verde medio fundo {:.0} contra cru Enki {:.0}, sol do fundo igual ao SUN fixo do Renderer dela {:?}",
                    mf[1], mc[1], crate::render3d::fundo_sol()
                ),
            )?;
        }
        // Amostrador canonico, sag medido, detalhe por hash
        // e banco de prova: ideias do Space3d e do Ravine
        // reimplementadas no nosso stack, sem codigo deles.
        {
            let w = crate::mundo_enki(&crate::fixture(7, 65));
            let (h, dentro, normal) = crate::render3d::amostra_canonica(&w, 6000.0, 6000.0);
            let (mediana, p99) = crate::render3d::banco_prova_quadros(&[10.0, 12.0, 11.0, 40.0]);
            conferir(
                h.is_finite() && dentro
                    && (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2] - 1.0).abs() < 1e-4
                    && crate::render3d::sag_medido(10.0, [10.0; 4]) == 0.02
                    && crate::render3d::sag_medido(10.0, [0.0; 4]) == 0.60
                    && crate::render3d::detalhe_hash(7, 42, 1) == crate::render3d::detalhe_hash(7, 42, 1)
                    && crate::render3d::detalhe_hash(7, 42, 1) != crate::render3d::detalhe_hash(7, 42, 2)
                    && mediana == 12.0 && p99 == 40.0,
                format!("amostrador canonico altura {h:.1} normal unitaria, sag plano 0,02 e quebrado 0,60, detalhe hash deterministico, banco prova mediana {mediana:.0} ms p99 {p99:.0} ms"),
            )?;
        }
        // Streaming continuo na caminhada: a regiao detalhada
        // recentra antes da borda, o fundo amostrado fica so
        // longe e o chao de caminhada nunca entra nele. Foto
        // de Mateus em 2026-12-29: parte escura fora da regiao
        // fixa nao podia ficar em modo caminhada.
        {
            let celula = 12000.0f32 / 8099.0;
            let lado = 1536usize;
            let lado_m = celula * (lado as f32 - 1.0);
            let mut origem = [8950.0f32, 3505.0];
            let centro_sem_troca = crate::render3d::centro_regiao_seguinte(
                [10087.0, 4640.0],
                origem,
                lado,
                celula,
                8100,
            );
            let centro_troca = crate::render3d::centro_regiao_seguinte(
                [10650.0, 4640.0],
                origem,
                lado,
                celula,
                8100,
            );
            let centro_borda_mundo = crate::render3d::centro_regiao_seguinte(
                [11900.0, 4640.0],
                [(7332 - 768) as f32 * celula, (3136 - 768) as f32 * celula],
                lado,
                celula,
                8100,
            );
            let (minimo, maximo) =
                crate::render3d::limites_caminhada(origem, lado_m, 12000.0);
            let (minimo_borda, maximo_borda) = crate::render3d::limites_caminhada(
                [0.0, 12000.0 - lado_m],
                lado_m,
                12000.0,
            );
            // Caminhada simulada para leste cruzando varias
            // regioes: a troca dispara na margem e o olho local
            // nunca passa da margem de chao detalhado.
            let mut olho_x = 10087.0f32;
            let mut trocas = 0usize;
            let mut maior_local = 0.0f32;
            while olho_x < 11960.0 {
                olho_x += 10.0;
                if let Some(centro) = crate::render3d::centro_regiao_seguinte(
                    [olho_x, 4640.0],
                    origem,
                    lado,
                    celula,
                    8100,
                ) {
                    origem = [
                        (centro.0 - lado as i64 / 2) as f32 * celula,
                        (centro.1 - lado as i64 / 2) as f32 * celula,
                    ];
                    trocas += 1;
                }
                maior_local = maior_local.max(olho_x - origem[0]);
            }
            conferir(
                centro_sem_troca.is_none()
                    && centro_troca == Some((7168, 3136))
                    && centro_borda_mundo.is_none()
                    && minimo == [24.0, 24.0]
                    && (maximo[0] - (lado_m - 24.0)).abs() < 0.01
                    && minimo_borda[0] == 2.0
                    && (maximo_borda[1] - (lado_m - 2.0)).abs() < 0.01
                    && trocas >= 2
                    && maior_local <= lado_m - crate::render3d::MARGEM_CHAO_DETALHADO_M,
                format!(
                    "streaming continuo na caminhada: centro sem troca no meio {centro_sem_troca:?}, troca na margem {centro_troca:?}, borda do mundo sem troca {centro_borda_mundo:?}, limites {minimo:?} a {maximo:?}, caminhada ate a borda leste com {trocas} recentragens e maior olho local {maior_local:.0} m de {lado_m:.0} m, fundo so longe"
                ),
            )?;
        }
        // A chave chega do Marduk como texto hex de 16 digitos e
        // manifesto antigo pode trazer numero decimal: os dois
        // formatos leem o mesmo u64 acima do i64, sem float.
        conferir(
            crate::marduk::u64_manifesto(
                "{\"mundo_chave\":\"ab54a98ceb1f0ad2\"}",
                "mundo_chave",
            ) == Some(12345678901234567890)
                && crate::marduk::u64_manifesto(
                    "{\"mundo_chave\":12345678901234567890}",
                    "mundo_chave",
                ) == Some(12345678901234567890)
                && crate::marduk::u64_manifesto(
                    "{\"mundo_chave\":\"zz\"}",
                    "mundo_chave",
                )
                .is_none(),
            "mundo_chave em texto hex e em numero decimal le o mesmo u64 acima do i64"
                .to_string(),
        )?;
        let (deslocamento, linhas) = crate::render3d::assentamento_cidade(
            &pacote,
            12345678901234567890,
            8100,
            12000.0,
            0.0,
            [6000.0, 6000.0],
            35.0,
            [0.0, 0.0],
        );
        let (vertices_gpu, _, _) = pacote.lod0.preparo_gpu(deslocamento);
        let min_x = vertices_gpu
            .chunks_exact(12)
            .map(|v| v[0])
            .fold(f32::INFINITY, f32::min);
        let min_y = vertices_gpu
            .chunks_exact(12)
            .map(|v| v[1])
            .fold(f32::INFINITY, f32::min);
        conferir(
            deslocamento == [0.0; 3]
                && (min_x - 4311.0).abs() < 0.01
                && (min_y - 87.5).abs() < 0.01
                && linhas.iter().any(|l| l.contains("deslocamento (0, 0, 0)")
                    && l.contains("centro (4321, 7654)")
                    && l.contains("cota base 87.5 m"))
                && linhas.iter().any(|l| l.contains("assentada no terreno real")
                    && l.contains("compativeis com o mundo atual"))
                && !linhas.iter().any(|l| l.contains("AVISO")),
            format!(
                "cidade mundo_enki assentada na janela de origem zero, malha fica em x de {min_x:.0} e cota {min_y:.1} m: {linhas:?}"
            ),
        )?;
        let (deslocamento_outro, linhas_outro) = crate::render3d::assentamento_cidade(
            &pacote,
            42,
            384,
            4000.0,
            3.0,
            [2000.0, 2000.0],
            10.0,
            [0.0, 0.0],
        );
        conferir(
            deslocamento_outro == [0.0; 3]
                && linhas_outro.iter().any(|l| l.contains("AVISO FORTE")
                    && l.contains("gerada para outro mundo")
                    && l.contains("chave do manifesto")
                    && l.contains("grade do manifesto")
                    && l.contains("fora do mundo carregado"))
                && !linhas_outro
                    .iter()
                    .any(|l| l.contains("assentada no terreno real")),
            format!(
                "cidade mundo_enki de outro mundo avisa forte e nao finge assentamento: {linhas_outro:?}"
            ),
        )?;
        let pasta_local = std::env::temp_dir().join("eet-marduk-fixture");
        let local = crate::marduk::fixture_cidade(&pasta_local)?;
        let (deslocamento_local, linhas_local) = crate::render3d::assentamento_cidade(
            &local,
            42,
            384,
            12000.0,
            0.0,
            [5000.0, 5000.0],
            120.0,
            [0.0, 0.0],
        );
        conferir(
            (deslocamento_local[0] - 5000.0).abs() < 0.01
                && (deslocamento_local[1] - 119.5).abs() < 0.01
                && (deslocamento_local[2] - 5000.0).abs() < 0.01
                && linhas_local
                    .iter()
                    .any(|l| l.contains("generica em coordenadas locais")
                        && l.contains("spawn")),
            format!(
                "cidade generica local intacta no spawn, chao menos meio metro, deslocamento {deslocamento_local:?}"
            ),
        )?;
    }

    // Varios assentamentos do contrato novo: fixture
    // sintetica declarada com tres grupos na mesma ordem
    // nos dois LODs e manifesto com a lista, capital
    // primeiro, carregada pelo cidade.bin ao lado, o
    // caminho que Mateus selecionou e nao achou a cidade.
    // Resolucao de todos os caminhos aceitos, erro claro
    // sem OBJ, culling e LOD por grupo em funcao pura e
    // alvo de teleporte em funcao pura.
    {
        let pasta = std::env::temp_dir().join("eet-marduk-fixture-assentamentos");
        let pacote = crate::marduk::fixture_cidade_assentamentos(&pasta)?;
        let m = pacote.manifesto.as_ref().expect("manifesto da fixture");
        let assentamentos = pacote.assentamentos_no_mundo([0.0; 3]);
        conferir(
            pacote.coordenadas_mundo_enki()
                && pacote.lod0.triangulos.len() == 11
                && pacote.lod0.grupos
                    == vec![
                        "assentamento_0_capital".to_string(),
                        "assentamento_1_vila".to_string(),
                        "assentamento_2_aldeia".to_string(),
                        "caminho_0_1_depth1".to_string(),
                    ]
                && pacote.lod1.as_ref().map(|l| l.grupos.clone())
                    == Some(pacote.lod0.grupos.clone())
                && pacote
                    .lod0
                    .grupos_info()
                    .iter()
                    .map(|g| g.triangulos)
                    .collect::<Vec<_>>()
                    == vec![3, 3, 3, 2]
                && m.assentamentos.len() == 3
                && m.assentamentos[0].tipo == "capital"
                && m.objetos == Some(30)
                && m.casas == Some(12)
                && pacote.centro_mundo_xz() == [1000.0, 1000.0]
                && assentamentos.len() == 3
                && assentamentos[0].nome == "Capital Fixture"
                && assentamentos[0].centro_x == 1000.0
                && assentamentos[2].tipo == "aldeia"
                && pacote
                    .conferencia
                    .iter()
                    .any(|l| l.contains("cidade.bin") && l.contains("resolvido para"))
                && pacote.conferencia.iter().all(|l| !l.contains("DIVERGE")),
            format!(
                "assentamentos via cidade.bin: grupos {:?} nos dois LODs, manifesto {} assentamentos capital primeiro, conferencia {:?}",
                pacote.lod0.grupos,
                m.assentamentos.len(),
                pacote.conferencia
            ),
        )?;
        conferir(
            m.ligacoes_caminhos == Some(2)
                && m.pontes_estruturais == Some(1)
                && m.todos_ligados == Some(true)
                && m.depth_maximo == Some(2)
                && assentamentos[0].depth == Some(0)
                && assentamentos[1].depth == Some(1)
                && assentamentos[1].pai == Some(0)
                && assentamentos[2].depth == Some(2)
                && pacote.zonas_limpeza.len() == 2
                && pacote
                    .conferencia
                    .iter()
                    .any(|l| l.contains("rede de caminhos Marduk")
                        && l.contains("confere")),
            format!(
                "rede Marduk no manifesto: ligacoes {:?}, pontes {:?}, depth {:?}, zonas {}",
                m.ligacoes_caminhos,
                m.pontes_estruturais,
                assentamentos.iter().map(|a| a.depth).collect::<Vec<_>>(),
                pacote.zonas_limpeza.len()
            ),
        )?;
        // Limpeza apaga so arvore em rua, estrutura e caminho:
        // arvore dentro do circulo e do segmento sai, arvore
        // fora fica e prop que nao e arvore dentro fica.
        {
            let arvore = servidor
                .props
                .iter()
                .find(|q| {
                    enki::terrain::scatter::species_kind(q.species)
                        == enki::terrain::scatter::Kind::Tree
                })
                .expect("arvore do scatter");
            let outro = servidor
                .props
                .iter()
                .find(|q| {
                    enki::terrain::scatter::species_kind(q.species)
                        != enki::terrain::scatter::Kind::Tree
                })
                .expect("prop nao arvore do scatter");
            let prop = |base: &enki::terrain::scatter::Prop, x: f32, z: f32| {
                enki::render::PropInst {
                    species: base.species,
                    pos: [x, 50.0, z],
                    height: 8.0,
                    rot: 0.0,
                }
            };
            let props_teste = vec![
                prop(arvore, 1000.0, 1000.0),
                prop(arvore, 2500.0, 1250.0),
                prop(arvore, 2500.0, 1800.0),
                prop(outro, 1000.0, 1000.0),
            ];
            let (mantidos, removidas) = crate::marduk::filtrar_arvores_limpeza(
                &props_teste,
                &pacote.zonas_limpeza,
                [0.0; 3],
            );
            conferir(
                removidas == 2 && mantidos.len() == 2,
                format!(
                    "limpeza de arvores: {removidas} arvores removidas em estrutura e caminho, {} props mantidos incluindo nao arvore dentro da zona",
                    mantidos.len()
                ),
            )?;
        }
        let via_manifesto =
            crate::marduk::carregar_pacote(&pasta.join("manifesto.json"))?;
        let via_lod1 =
            crate::marduk::carregar_pacote(&pasta.join("cidade-lod1.obj"))?;
        let via_pasta = crate::marduk::carregar_pacote(&pasta)?;
        let via_obj = crate::marduk::carregar_pacote(&pasta.join("cidade.obj"))?;
        let pasta_vazia = std::env::temp_dir().join("eet-marduk-fixture-vazia");
        std::fs::create_dir_all(&pasta_vazia).map_err(|e| e.to_string())?;
        std::fs::write(pasta_vazia.join("cidade.bin"), b"sem obj ao lado\n")
            .map_err(|e| e.to_string())?;
        let erro_bin = crate::marduk::carregar_pacote(&pasta_vazia.join("cidade.bin"))
            .err()
            .unwrap_or_default();
        conferir(
            via_manifesto.lod0.triangulos.len() == 11
                && via_lod1.lod0.triangulos.len() == 11
                && via_lod1.lod1.as_ref().map(|l| l.triangulos.len()) == Some(5)
                && via_pasta.lod0.triangulos.len() == 11
                && via_obj.lod0.triangulos.len() == 11
                && erro_bin.contains("nao encontrada")
                && erro_bin.contains("cidade.obj"),
            format!(
                "carregar_pacote aceita pasta, cidade.obj, cidade.bin, manifesto.json e cidade-lod1.obj, erro claro sem OBJ ao lado: {erro_bin}"
            ),
        )?;
        let (_, indices_gpu, faixas) = pacote.lod0.preparo_gpu_por_grupo([0.0; 3]);
        let (_, _, faixas_lod1) = pacote
            .lod1
            .as_ref()
            .expect("lod1 da fixture")
            .preparo_gpu_por_grupo([0.0; 3]);
        conferir(
            faixas.len() == 4
                && faixas.iter().map(|f| f.triangulos).sum::<usize>() == 11
                && faixas.iter().map(|f| f.quantidade).sum::<usize>() == indices_gpu.len()
                && (faixas[0].centro[0] - 1000.0).abs() < 0.01
                && (faixas[0].centro[2] - 1000.0).abs() < 0.01
                && faixas[0].raio_m > 80.0
                && crate::render3d::faixa_para_grupo(&faixas_lod1, "assentamento_1_vila", 1, 4)
                    .map(|f| f.nome.as_str())
                    == Some("assentamento_1_vila")
                && crate::render3d::faixa_para_grupo(&faixas_lod1, "nome_trocado", 2, 4)
                    .map(|f| f.nome.as_str())
                    == Some("assentamento_2_aldeia")
                && crate::render3d::faixa_para_grupo(&faixas_lod1, "nome_trocado", 2, 7)
                    .is_none(),
            format!(
                "preparo GPU por grupo: faixas {:?}, centro e raio da caixa para culling, faixa do LOD1 casada por nome e por ordem",
                faixas
                    .iter()
                    .map(|f| (f.nome.as_str(), f.triangulos, f.inicio, f.quantidade))
                    .collect::<Vec<_>>()
            ),
        )?;
        {
            // Chunk sob demanda: teto pequeno de proposito
            // forca fatiar o grupo, nenhum chunk passa do
            // teto, triangulo nao some nem duplica e indice
            // aponta para vertice do proprio chunk. E a
            // correcao do buffer unico de 417 MB na UHD 620.
            let teto = 256usize;
            let chunks = pacote.lod0.preparo_gpu_grupo(
                [0.0; 3],
                "assentamento_0_capital",
                0,
                teto,
            );
            let tris: usize = chunks.iter().map(|c| c.triangulos).sum();
            conferir(
                !chunks.is_empty()
                    && tris == faixas[0].triangulos
                    && chunks.iter().all(|c| c.bytes() <= teto)
                    && chunks.iter().all(|c| {
                        c.indices.len() == c.triangulos * 3
                            && c.indices
                                .iter()
                                .all(|&i| (i as usize) < c.vertices.len() / 12)
                    })
                    && crate::render3d::CHUNK_CIDADE_MAX_BYTES <= 16 * 1024 * 1024
                    && crate::render3d::ORCAMENTO_CIDADE_GPU_BYTES <= 96 * 1024 * 1024,
                format!(
                    "cidade em chunks sob demanda: {} chunks da capital com teto de {teto} bytes, {tris} triangulos sem perda, chunk de producao ate {} MiB e orcamento residente {} MiB",
                    chunks.len(),
                    crate::render3d::CHUNK_CIDADE_MAX_BYTES / (1024 * 1024),
                    crate::render3d::ORCAMENTO_CIDADE_GPU_BYTES / (1024 * 1024),
                ),
            )?;
        }
        conferir(
            crate::marduk::decisao_grupo(200.0, 120.0, 20000.0, true, true) == Some(0)
                && crate::marduk::decisao_grupo(50.0, 120.0, 20000.0, true, true) == Some(0)
                && crate::marduk::decisao_grupo(1000.0, 120.0, 20000.0, true, true) == Some(1)
                && crate::marduk::decisao_grupo(3000.0, 120.0, 20000.0, true, true).is_none()
                && crate::marduk::decisao_grupo(1500.0, 120.0, 1000.0, true, true).is_none()
                && crate::marduk::decisao_grupo(10000.0, 120.0, 20000.0, true, false)
                    == Some(1)
                && crate::marduk::decisao_grupo(10000.0, 120.0, 20000.0, false, false)
                    == Some(0)
                && crate::marduk::decisao_grupo_histerese(750.0, 0.0, 20000.0, true, true, Some(0)) == Some(0)
                && crate::marduk::decisao_grupo_histerese(660.0, 0.0, 20000.0, true, true, Some(1)) == Some(1)
                && crate::marduk::decisao_grupo_histerese(800.0, 0.0, 20000.0, true, true, Some(0)) == Some(1),
            "culling e LOD por grupo em funcao pura: perto LOD0, longe LOD1, alem de 2500 m da borda ou do far corta, sem grupos nunca corta".to_string(),
        )?;
        // Frustum dos passes proprios, funcao pura: caixa na
        // frente fica, atras, lado, cima e alem do far saem,
        // caixa com a camera dentro fica e conta quebrada
        // nunca apaga geometria. Tiles de arvore em anel de
        // oito direcoes a 1000 m: so os tres da frente entram,
        // antes a janela inteira era submetida.
        {
            let cam_frustum = enki::render::Camera {
                eye: [0.0, 10.0, 0.0],
                yaw: 0.0,
                pitch: 0.0,
                fov: 62f32.to_radians(),
            };
            let planos = crate::render3d::planos_frustum(
                &cam_frustum.view_proj(16.0 / 9.0, 5000.0),
            );
            let visivel = |min: [f32; 3], max: [f32; 3]| {
                crate::render3d::caixa_visivel_frustum(&planos, min, max, 1.0)
            };
            let mut instancias: Vec<[f32; 16]> = Vec::new();
            for (cx, cz) in [
                (1000.0, 0.0),
                (707.0, -707.0),
                (0.0, -1000.0),
                (-707.0, -707.0),
                (-1000.0, 0.0),
                (-707.0, 707.0),
                (0.0, 1000.0),
                (707.0, 707.0),
            ] {
                for k in 0..10 {
                    let mut i = [0.0f32; 16];
                    i[0] = cx + k as f32;
                    i[2] = cz + k as f32;
                    i[4] = 1.0;
                    instancias.push(i);
                }
            }
            let tiles = crate::render3d::particionar_arvores_tiles(
                instancias,
                [0.0, 10.0, 0.0],
                5.0,
                0.0,
                15.0,
            );
            let tiles_visiveis = tiles
                .iter()
                .filter(|t| visivel(t.min, t.max))
                .count();
            let instancias_visiveis: usize = tiles
                .iter()
                .filter(|t| visivel(t.min, t.max))
                .map(|t| t.instancias.len())
                .sum();
            let inicio_frustum = Instant::now();
            let mut soma = 0usize;
            for _ in 0..20_000 {
                soma += tiles.iter().filter(|t| visivel(t.min, t.max)).count();
            }
            let ms_frustum = inicio_frustum.elapsed().as_secs_f64() * 1000.0;
            conferir(
                visivel([-10.0, 0.0, -110.0], [10.0, 20.0, -90.0])
                    && !visivel([-10.0, 0.0, 90.0], [10.0, 20.0, 110.0])
                    && !visivel([500.0, 0.0, -110.0], [520.0, 20.0, -90.0])
                    && !visivel([-10.0, 500.0, -110.0], [10.0, 520.0, -90.0])
                    && !visivel([-10.0, 0.0, -6000.0], [10.0, 20.0, -5900.0])
                    && visivel([-10.0, 0.0, -10.0], [10.0, 20.0, 10.0])
                    && crate::render3d::caixa_visivel_frustum(
                        &[[f32::NAN; 4]; 6],
                        [0.0; 3],
                        [1.0; 3],
                        0.0,
                    )
                    && tiles.len() == 8
                    && tiles_visiveis == 3
                    && instancias_visiveis == 30
                    && soma == 60_000
                    && crate::render3d::instancias_por_alinhamento(256) == 4
                    && crate::render3d::instancias_por_alinhamento(512) == 8
                    && crate::render3d::instancias_por_alinhamento(0) == 1
                    && faixas[0].min == [940.0, 50.0, 940.0]
                    && faixas[0].max == [1060.0, 78.0, 1060.0],
                format!(
                    "frustum dos passes proprios: frente fica, atras lado cima e alem do far saem, anel de tiles {tiles_visiveis} de {} tiles e {instancias_visiveis} de 80 instancias submetidas, 20000 quadros de teste em {ms_frustum:.1} ms, caixa do grupo da cidade exata",
                    tiles.len()
                ),
            )?;
        }
        let capital = &assentamentos[0];
        let (olho, alvo) =
            crate::render3d::alvo_teleporte_assentamento(capital, 40.0, 45.0);
        conferir(
            (crate::render3d::distancia_teleporte_m(capital) - 264.0).abs() < 0.01
                && olho[0] < 1000.0
                && olho[2] < 1000.0
                && (olho[1] - 218.0).abs() < 0.01
                && alvo == [1000.0, 62.0, 1000.0]
                && crate::marduk::proximo_assentamento(None, 3) == Some(0)
                && crate::marduk::proximo_assentamento(Some(0), 3) == Some(1)
                && crate::marduk::proximo_assentamento(Some(2), 3) == Some(0)
                && crate::marduk::proximo_assentamento(Some(0), 0).is_none()
                && crate::marduk::assentamento_da_tecla(1, 3) == Some(0)
                && crate::marduk::assentamento_da_tecla(3, 3) == Some(2)
                && crate::marduk::assentamento_da_tecla(4, 3).is_none()
                && crate::marduk::assentamento_da_tecla(0, 3).is_none(),
            format!(
                "teleporte em funcao pura: olho {olho:?} olhando alvo {alvo:?} em altura segura sobre a cota, T cicla e 1..9 vao direto"
            ),
        )?;
        // Sem lista no manifesto, a caixa dos grupos resolve
        // os assentamentos; sem grupo nomeado, um so com a
        // caixa da cidade inteira no spawn.
        let mut sem_lista = pacote.clone();
        if let Some(manifesto) = sem_lista.manifesto.as_mut() {
            manifesto.assentamentos.clear();
        }
        let dos_grupos = sem_lista.assentamentos_no_mundo([0.0; 3]);
        let pasta_local = std::env::temp_dir().join("eet-marduk-fixture");
        let local = crate::marduk::fixture_cidade(&pasta_local)?;
        let desloc_local = local.lod0.transposicao([5000.0, 5000.0], 120.0);
        let unica = local.assentamentos_no_mundo(desloc_local);
        conferir(
            dos_grupos.len() == 3
                && dos_grupos[0].tipo == "capital"
                && (dos_grupos[0].centro_x - 1000.0).abs() < 0.01
                && dos_grupos[2].tipo == "aldeia"
                && unica.len() == 1
                && (unica[0].centro_x - 5000.0).abs() < 0.01
                && (unica[0].centro_z - 5000.0).abs() < 0.01,
            format!(
                "fallback de assentamentos: caixa dos grupos sem lista no manifesto {:?}, cidade unica sem grupos vira um assentamento no spawn",
                dos_grupos
                    .iter()
                    .map(|a| (a.nome.as_str(), a.tipo.as_str()))
                    .collect::<Vec<_>>()
            ),
        )?;
        // Minimapa superior esquerdo e bussola compacta
        // inferior em alta densidade: rumo cardinal, ordem
        // por distancia, clique no marcador e rasters nao
        // vazios, com screenshots headless gravadas para
        // olhar.
        let olho = [assentamentos[0].centro_x as f32, 80.0, assentamentos[0].centro_z as f32 + 500.0];
        let ordenados = crate::minimapa::proximos(olho, &assentamentos);
        let mapa_rgba = crate::minimapa::gerar_mapa_rgba(
            &servidor.mundo_enki,
            &assentamentos,
            olho,
            0.0,
            Some(0),
        );
        let bussola_rgba = crate::minimapa::gerar_bussola_rgba(
            &assentamentos,
            olho,
            0.0,
            Some(0),
        );
        let cores = mapa_rgba.chunks_exact(4).map(|c| [c[0], c[1], c[2]]).collect::<std::collections::HashSet<_>>().len()
            + bussola_rgba.chunks_exact(4).map(|c| [c[0], c[1], c[2]]).collect::<std::collections::HashSet<_>>().len();
        let (rx, ry, rw, rh) = crate::minimapa::retangulo_minimapa((1600, 900));
        let (bx, by, bw, bh) = crate::minimapa::retangulo_bussola((1600, 900));
        let (tx, ty) = crate::minimapa::ponto_minimapa(
            assentamentos[0].centro_x,
            assentamentos[0].centro_z,
            servidor.mundo_enki.world,
        );
        let clique = (
            (rx + tx / crate::minimapa::MAPA_TEXTURA_LARGURA as f32 * rw) as f64,
            (ry + ty / crate::minimapa::MAPA_TEXTURA_ALTURA as f32 * rh) as f64,
        );
        for (nome, rgba, largura, altura) in [
            ("amostras/minimapa.png", &mapa_rgba, crate::minimapa::MAPA_TEXTURA_LARGURA, crate::minimapa::MAPA_TEXTURA_ALTURA),
            ("amostras/bussola.png", &bussola_rgba, crate::minimapa::BUSSOLA_TEXTURA_LARGURA, crate::minimapa::BUSSOLA_TEXTURA_ALTURA),
        ] {
            let textura = ishtar::Textura {
                pedido: ishtar::Pedido::novo(
                    ishtar::Tipo::Classificacao,
                    0,
                    largura,
                    altura,
                ),
                rgba: rgba.clone(),
                tempo_geracao: std::time::Duration::ZERO,
            };
            let caminho = Path::new(nome);
            if let Some(pai) = caminho.parent() {
                let _ = std::fs::create_dir_all(pai);
            }
            ishtar::escrever_png(&textura, caminho).map_err(|e| e.to_string())?;
        }
        conferir(
            (crate::minimapa::rumo_graus(0.0, -1.0)).abs() < 0.01
                && (crate::minimapa::rumo_graus(1.0, 0.0) - 90.0).abs() < 0.01
                && (crate::minimapa::diferenca_rumo(10.0, 350.0) - 20.0).abs() < 0.01
                && ordenados.first().map(|v| v.0) == Some(0)
                && mapa_rgba.len() == (crate::minimapa::MAPA_TEXTURA_LARGURA * crate::minimapa::MAPA_TEXTURA_ALTURA * 4) as usize
                && bussola_rgba.len() == (crate::minimapa::BUSSOLA_TEXTURA_LARGURA * crate::minimapa::BUSSOLA_TEXTURA_ALTURA * 4) as usize
                && cores > 40
                && rx < 20.0 && ry < 20.0 && (rw - 240.0).abs() < 0.01
                && (bw - 560.0).abs() < 0.01 && (bh - 72.0).abs() < 0.01
                && bx > 400.0 && by > 800.0
                && crate::minimapa::assentamento_do_clique(
                    clique,
                    (1600, 900),
                    servidor.mundo_enki.world,
                    &assentamentos,
                ) == Some(0)
                && crate::minimapa::assentamento_do_clique(
                    (800.0, 100.0),
                    (1600, 900),
                    servidor.mundo_enki.world,
                    &assentamentos,
                ).is_none()
                && include_str!("minimapa.wgsl").contains("textureSample"),
            format!(
                "minimapa superior esquerdo {rw:.0}x{rh:.0} textura {}x{} e bussola compacta {bw:.0}x{bh:.0} textura {}x{} em alta densidade, rumo certo, clique teleporta, {cores} cores em amostras/minimapa.png e amostras/bussola.png",
                crate::minimapa::MAPA_TEXTURA_LARGURA,
                crate::minimapa::MAPA_TEXTURA_ALTURA,
                crate::minimapa::BUSSOLA_TEXTURA_LARGURA,
                crate::minimapa::BUSSOLA_TEXTURA_ALTURA
            ),
        )?;
    }

    // Colisao e navegacao na cidade do Marduk: fixture
    // sintetica declarada com casa, porta aberta e fechada,
    // muralha com portao e ponte sobre canal de terreno.
    // Parede, muralha e estrutura seguram a capsula, vao de
    // porta e portao passam, tabuleiro e chao caminhavel,
    // guarda-corpo segura a lateral e o indice espacial
    // testa a celula, nao a malha inteira.
    {
        let pasta = std::env::temp_dir().join("eet-marduk-fixture-colisao");
        let pacote = crate::marduk::fixture_cidade_colisao(&pasta)?;
        let colisao = crate::marduk::ColisaoCidade::de_cidade(&pacote.lod0);
        let plano = |_: f32, _: f32| 0.0f32;
        let canal = |x: f32, _: f32| if (24.0..36.0).contains(&x) { -3.0 } else { 0.0 };
        let andar = |pes: [f32; 3], delta: [f32; 2]| {
            colisao.mover(pes, delta, 1.85, [0.0; 3], &plano)
        };
        let parede = andar([-3.0, 0.0, -3.0], [0.0, 6.0]);
        let porta_aberta = andar([0.0, 0.0, -3.0], [0.0, 6.0]);
        let porta_fechada = andar([13.0, 0.0, 9.0], [0.0, 6.0]);
        let muralha = andar([-10.0, 0.0, -20.0], [0.0, 10.0]);
        let portao = andar([0.0, 0.0, -20.0], [0.0, 10.0]);
        conferir(
            parede.bateu && parede.xz[1] < -0.3
                && !porta_aberta.bateu && porta_aberta.xz[1] > 2.9
                && (porta_aberta.chao - 0.1).abs() < 0.01
                && porta_fechada.bateu && porta_fechada.xz[1] < 11.7
                && muralha.bateu && muralha.xz[1] < -15.3
                && !portao.bateu && portao.xz[1] > -10.1,
            format!(
                "colisao cidade: parede segura em z {:.2}, porta aberta com vao escuro passa ate z {:.2} no piso {:.2}, porta fechada segura em z {:.2}, muralha segura em z {:.2} e portao passa ate z {:.2}",
                parede.xz[1], porta_aberta.xz[1], porta_aberta.chao,
                porta_fechada.xz[1], muralha.xz[1], portao.xz[1]
            ),
        )?;
        // Ponte sobre o canal: rampa sobe, tabuleiro e o
        // chao sobre o leito de -3 m, guarda-corpo segura a
        // lateral e a rampa desce do outro lado. Sob a ponte
        // o chao volta a ser o leito.
        let ponte = colisao.mover([15.0, 0.0, 0.0], [30.0, 0.0], 1.85, [0.0; 3], &canal);
        let guarda = colisao.mover([30.0, 2.0, 0.0], [0.0, 5.0], 1.85, [0.0; 3], &canal);
        let chao_tabuleiro = colisao.chao_em(30.0, 0.0, 2.0, [0.0; 3], &canal);
        let chao_sob_ponte = colisao.chao_em(30.0, 0.0, -3.0, [0.0; 3], &canal);
        let soleira = colisao.chao_em(0.0, 0.0, 0.0, [0.0; 3], &plano);
        conferir(
            !ponte.bateu && ponte.xz[0] > 44.5
                && guarda.bateu && guarda.xz[1] < 1.5
                && (chao_tabuleiro - 2.0).abs() < 0.01
                && (chao_sob_ponte + 3.0).abs() < 0.01
                && (soleira - 0.18).abs() < 0.01,
            format!(
                "ponte caminhavel: travessia ate x {:.2} sobre canal de leito -3, tabuleiro chao {chao_tabuleiro:.2}, sob a ponte chao {chao_sob_ponte:.2}, guarda-corpo segura em z {:.2}, soleira da porta {soleira:.2}",
                ponte.xz[0], guarda.xz[1]
            ),
        )?;
        // Streaming: o indice vive nas coordenadas da malha,
        // a regiao nova so muda o deslocamento. Mesmo vao de
        // porta com a janela deslocada de 1000 por 2000 m.
        let desloc = [1000.0, 0.0, 2000.0];
        let porta_regiao = colisao.mover(
            [1000.0, 0.0, 1997.0],
            [0.0, 6.0],
            1.85,
            desloc,
            &plano,
        );
        let candidatos = colisao.candidatos_em(0.0, -3.0, [0.0; 3]);
        conferir(
            !porta_regiao.bateu && porta_regiao.xz[1] > 2002.9
                && colisao.pisos > 0 && colisao.bloqueios > 0
                && colisao.ignorados >= 6
                && candidatos * 2 < colisao.total_malha,
            format!(
                "colisao no streaming e indice espacial: porta passa com deslocamento de regiao ate z {:.2}, {} triangulos, {} pisos, {} bloqueios, {} sem colisao, consulta testa {candidatos} candidatos",
                porta_regiao.xz[1], colisao.total_malha, colisao.pisos,
                colisao.bloqueios, colisao.ignorados
            ),
        )?;
        // Auditoria de margem: parede de assentamento sobre
        // agua conta, parede de caminho e agua desenhada nao.
        let auditoria = crate::marduk::auditar_construcao_sobre_agua(
            &pacote.lod0,
            [0.0; 3],
            &|x, _z| Some((if x > 50.0 { 2.0 } else { 0.0 }, 0.0)),
        );
        conferir(
            auditoria.triangulos_sobre_agua == 2
                && auditoria.por_grupo
                    == vec![("assentamento_0_capital".to_string(), 2)],
            format!(
                "auditoria de margem: {} triangulos de parede sobre agua por grupo {:?}, caminho e agua fora da conta",
                auditoria.triangulos_sobre_agua, auditoria.por_grupo
            ),
        )?;
    }

    linhas.push(format!(
        "smoke inteiro em {:.1} ms, cache da Ishtar com {} acertos",
        inicio.elapsed().as_secs_f64() * 1000.0,
        servidor.acertos_cache()
    ));
    Ok(RelatorioSmoke { checagens, linhas })
}
