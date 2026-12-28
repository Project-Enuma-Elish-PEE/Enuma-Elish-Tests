//! Enuma Elish Tests (EET).
//!
//! Servidor e cliente juntos, numa ferramenta so, para testar o mundo
//! do Enki com os shaders da Ishtar, a geracao de arvores e o pacote
//! de transmissao, antes de tudo isso entrar no Temenanki-Server.
//!
//! O que e do Enki: o formato do `.bin` de mundo, lido em
//! `Enki-Open-WorldGenerator/src/persist.rs`, e o contrato dos campos
//! do `World` em `src/terrain/mod.rs`. As especies e tolerancias de
//! arvore vem de `src/terrain/scatter.rs`.
//!
//! O que e proposta do EET: o espalhamento simplificado de arvores
//! sobre o `.bin` carregado, a composicao das camadas, o protocolo
//! local servidor para cliente e a fixture sintetica de teste. Nada
//! disso e API existente do Enki, da Ishtar ou do Temenanki.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::Instant;

use ishtar::{CamposEnki, Mecanismo, Pedido, Textura, Tipo};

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
    /// Celulas dentro da forma do mundo e acima da agua.
    pub fn terra_seca(&self) -> usize {
        (0..self.n * self.n)
            .filter(|&k| {
                self.mask[k] == 1 && self.height[k] > self.mar_m && self.height[k] >= self.water[k]
            })
            .count()
    }
    pub fn agua(&self) -> usize {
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

// ---------------------------------------------------------------- arvores

/// Especie de arvore com as tolerancias lidas em `scatter.rs` do Enki:
/// faixa de temperatura, faixa de umidade, faixa de altitude acima do
/// mar, inclinacao maxima, margem de agua, peso e altura real.
pub struct Especie {
    pub nome: &'static str,
    pub t: (f32, f32),
    pub h: (f32, f32),
    pub alt: (f32, f32),
    pub inclinacao: f32,
    pub margem: bool,
    pub peso: f32,
    pub altura_m: f32,
    pub copa: [u8; 3],
}

/// Arvores do catalogo do Enki, com cor de copa proposta pelo EET para
/// o marcador no mapa.
pub static ARVORES: &[Especie] = &[
    Especie { nome: "PineTree", t: (0.00, 0.30), h: (0.35, 0.90), alt: (800.0, 3200.0), inclinacao: 1.4, margem: false, peso: 1.2, altura_m: 22.0, copa: [34, 84, 48] },
    Especie { nome: "BirchTree", t: (0.28, 0.58), h: (0.35, 0.80), alt: (0.0, 1800.0), inclinacao: 1.2, margem: false, peso: 1.0, altura_m: 18.0, copa: [96, 150, 70] },
    Especie { nome: "BirchTree_Autumn", t: (0.30, 0.55), h: (0.25, 0.60), alt: (0.0, 1500.0), inclinacao: 1.2, margem: false, peso: 0.4, altura_m: 16.0, copa: [196, 128, 44] },
    Especie { nome: "CommonTree", t: (0.36, 0.66), h: (0.38, 0.80), alt: (0.0, 1700.0), inclinacao: 1.1, margem: false, peso: 1.1, altura_m: 15.0, copa: [52, 118, 52] },
    Especie { nome: "PalmTree", t: (0.70, 1.00), h: (0.55, 1.00), alt: (0.0, 700.0), inclinacao: 0.9, margem: false, peso: 1.2, altura_m: 12.0, copa: [66, 168, 92] },
    Especie { nome: "Willow", t: (0.30, 0.85), h: (0.50, 1.00), alt: (0.0, 1300.0), inclinacao: 0.7, margem: true, peso: 1.0, altura_m: 12.0, copa: [88, 146, 84] },
];

#[derive(Clone, Copy, Debug)]
pub struct Arvore {
    pub i: usize,
    pub j: usize,
    pub especie: usize,
    pub escala: f32,
}

fn faixa(v: f32, faixa: (f32, f32)) -> f32 {
    if v < faixa.0 || v > faixa.1 {
        0.0
    } else {
        let meio = (faixa.0 + faixa.1) / 2.0;
        let meia = ((faixa.1 - faixa.0) / 2.0).max(1e-6);
        1.0 - ((v - meio) / meia).abs() * 0.5
    }
}

/// Espalhamento de arvores proposto pelo EET, simplificado a partir do
/// desenho do `scatter.rs` do Enki: aptidao por tolerancia da especie,
/// mascara de moita por ruido de baixa frequencia, nada em agua, rio ou
/// fora da forma, distancia minima entre troncos. Nao e o scatter do
/// Enki: o dele tem Poisson disk, camadas de floresta, arbusto, pedra,
/// graminea e animal, e recalcula por area no servidor.
pub fn espalhar_arvores(mundo: &Mundo, semente: i64) -> Vec<Arvore> {
    let n = mundo.n;
    let celula = mundo.celula_m();
    let mut arvores = Vec::new();
    let mut ocupadas: HashMap<(i64, i64), ()> = HashMap::new();
    // passo em celulas para o mapa de teste nao virar sopa de marcador
    let passo = (n / 256).max(1);
    for j in (0..n).step_by(passo) {
        for i in (0..n).step_by(passo) {
            let k = mundo.idx(i, j);
            if mundo.mask[k] == 0 || mundo.height[k] <= mundo.mar_m || mundo.height[k] < mundo.water[k] || mundo.river[k] > 0.3 {
                continue;
            }
            let i1 = (i + 1).min(n - 1);
            let j1 = (j + 1).min(n - 1);
            let gx = (mundo.height[mundo.idx(i1, j)] - mundo.height[k]) / celula;
            let gz = (mundo.height[mundo.idx(i, j1)] - mundo.height[k]) / celula;
            let inclinacao = (gx * gx + gz * gz).sqrt();
            let perto_agua = [
                (i.saturating_sub(1), j),
                (i1, j),
                (i, j.saturating_sub(1)),
                (i, j1),
            ]
            .iter()
            .any(|&(a, b)| {
                let kk = mundo.idx(a, b);
                mundo.water[kk] > mundo.height[kk] || mundo.river[kk] > 0.3
            });
            let moita = fbm(
                semente + 55,
                i as f64 / n as f64 * 7.0,
                j as f64 / n as f64 * 7.0,
                3,
            );
            let mut melhor: Option<(usize, f32)> = None;
            for (e, esp) in ARVORES.iter().enumerate() {
                if esp.margem && !perto_agua {
                    continue;
                }
                if inclinacao > esp.inclinacao {
                    continue;
                }
                let aptidao = faixa(mundo.temp[k], esp.t)
                    * faixa(mundo.humid[k], esp.h)
                    * faixa(mundo.height[k] - mundo.mar_m, esp.alt)
                    * esp.peso;
                if aptidao > 0.0 && melhor.map_or(true, |(_, a)| aptidao > a) {
                    melhor = Some((e, aptidao));
                }
            }
            let Some((especie, aptidao)) = melhor else { continue };
            let chance = aptidao as f64 * (0.02 + moita * moita * 0.35);
            if hash01(semente + 77, i as i64, j as i64) > chance {
                continue;
            }
            let chave_grade = ((i / (passo * 2)) as i64, (j / (passo * 2)) as i64);
            if ocupadas.insert(chave_grade, ()).is_some() {
                continue;
            }
            let escala = 0.75 + hash01(semente + 91, i as i64, j as i64) as f32 * 0.6;
            arvores.push(Arvore { i, j, especie, escala });
        }
    }
    arvores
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
            _ => None,
        }
    }
    pub fn todas() -> [Camada; 6] {
        [
            Camada::Tipo,
            Camada::Iluminacao,
            Camada::Agua,
            Camada::Ceu,
            Camada::Arvores,
            Camada::Composto,
        ]
    }
}

/// Hora do dia para elevacao e azimute do sol, proposta simples do
/// EET: sol nasce as 6h, culmina ao meio-dia, se poe as 18h.
pub fn sol_da_hora(hora: f32) -> (f32, f32) {
    let fracao = ((hora - 6.0) / 12.0).clamp(0.0, 1.0);
    let elev = (fracao * std::f32::consts::PI).sin() * 1.25 + 0.03;
    let azim = fracao * std::f32::consts::PI;
    (elev, azim)
}

/// Servidor embutido do EET: guarda o mundo, a semente, a hora do sol
/// e o mecanismo da Ishtar com cache. O cliente pede camada, o
/// servidor calcula e devolve o pacote pronto, igual ao desenho do
/// Temenanki-Server futuro, so que no mesmo processo ou em loopback.
pub struct Servidor {
    pub mundo: Mundo,
    pub semente: i64,
    pub hora: f32,
    mecanismo: Mecanismo,
    pub arvores: Vec<Arvore>,
}

impl Servidor {
    pub fn novo(mundo: Mundo, semente: i64, hora: f32) -> Servidor {
        let arvores = espalhar_arvores(&mundo, semente);
        Servidor {
            mundo,
            semente,
            hora,
            mecanismo: Mecanismo::novo(),
            arvores,
        }
    }

    fn campos(&self) -> CamposEnki<'_> {
        CamposEnki {
            n: self.mundo.n,
            mundo_m: self.mundo.mundo_m as f64,
            mar_m: self.mundo.mar_m as f64,
            height: &self.mundo.height,
            water: &self.mundo.water,
            river: &self.mundo.river,
            temp: &self.mundo.temp,
            humid: &self.mundo.humid,
            mask: &self.mundo.mask,
        }
    }

    /// Textura da camada pedida, calculada no servidor.
    pub fn camada(&mut self, camada: Camada) -> Result<Textura, String> {
        let (elev, azim) = sol_da_hora(self.hora);
        let n = self.mundo.n as u32;
        match camada {
            Camada::Tipo => ishtar::gerar_campos(&self.campos(), false, elev, azim),
            Camada::Iluminacao => ishtar::gerar_campos(&self.campos(), true, elev, azim),
            Camada::Ceu => {
                let mut pedido = Pedido::novo(Tipo::Ceu, self.semente, 512, 256);
                pedido.sol_elev = elev;
                pedido.sol_azim = azim;
                Ok(self.mecanismo.atender(pedido)?.0)
            }
            Camada::Agua => {
                let mut pedido = Pedido::novo(Tipo::Agua, self.semente, n, n);
                pedido.sol_elev = elev;
                pedido.sol_azim = azim;
                pedido.tempo = self.hora;
                let agua = self.mecanismo.atender(pedido)?.0;
                Ok(self.misturar_agua(agua))
            }
            Camada::Arvores => {
                let base = ishtar::gerar_campos(&self.campos(), false, elev, azim)?;
                Ok(self.desenhar_arvores(base, true))
            }
            Camada::Composto => {
                let base = ishtar::gerar_campos(&self.campos(), true, elev, azim)?;
                let mut pedido = Pedido::novo(Tipo::Agua, self.semente, n, n);
                pedido.sol_elev = elev;
                pedido.sol_azim = azim;
                pedido.tempo = self.hora;
                let agua = self.mecanismo.atender(pedido)?.0;
                let com_agua = self.misturar_sobre(base, &agua);
                Ok(self.desenhar_arvores(com_agua, false))
            }
        }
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

    /// Agua da Ishtar so onde o campo `water` do Enki passa da altura.
    fn misturar_sobre(&self, mut base: Textura, agua: &Textura) -> Textura {
        let nn = self.mundo.n * self.mundo.n;
        for k in 0..nn {
            if self.mundo.mask[k] == 1 && self.mundo.water[k] > self.mundo.height[k] {
                let profundidade = (self.mundo.water[k] - self.mundo.height[k]).clamp(0.0, 60.0) / 60.0;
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

    fn desenhar_arvores(&self, mut base: Textura, atenuar_fundo: bool) -> Textura {
        let n = self.mundo.n;
        if atenuar_fundo {
            for px in base.rgba.chunks_exact_mut(4) {
                px[0] = (px[0] as f32 * 0.55) as u8;
                px[1] = (px[1] as f32 * 0.55) as u8;
                px[2] = (px[2] as f32 * 0.55) as u8;
            }
        }
        let raio_base = ((n as f32 / 256.0) * 1.7).max(1.2);
        for arvore in &self.arvores {
            let copa = ARVORES[arvore.especie].copa;
            let raio = (raio_base * arvore.escala).ceil() as i64;
            for dj in -raio..=raio {
                for di in -raio..=raio {
                    if di * di + dj * dj > raio * raio {
                        continue;
                    }
                    let i = arvore.i as i64 + di;
                    let j = arvore.j as i64 + dj;
                    if i < 0 || j < 0 || i >= n as i64 || j >= n as i64 {
                        continue;
                    }
                    let k = (j as usize * n + i as usize) * 4;
                    let borda = di * di + dj * dj > (raio - 1) * (raio - 1);
                    let fator = if borda { 0.65 } else { 1.0 };
                    base.rgba[k] = (copa[0] as f32 * fator) as u8;
                    base.rgba[k + 1] = (copa[1] as f32 * fator) as u8;
                    base.rgba[k + 2] = (copa[2] as f32 * fator) as u8;
                    base.rgba[k + 3] = 255;
                }
            }
        }
        base
    }

    /// Pacote da camada, pronto para transmitir ao cliente: o mesmo
    /// pacote comprimido da Ishtar, cabecalho de 48 bytes mais payload.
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
    if pacote.len() < 48 || &pacote[0..4] != b"ISHT" {
        return Err("pacote sem assinatura ISHT".to_string());
    }
    let largura = u32_em(pacote, 8);
    let altura = u32_em(pacote, 12);
    let tamanho = u32_em(pacote, 36) as usize;
    let hash = u64_em(pacote, 40);
    if pacote.len() != 48 + tamanho {
        return Err("tamanho do pacote nao confere".to_string());
    }
    let rgba = ishtar::descomprimir(&pacote[48..], largura as usize, altura as usize)?;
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
/// volta do `.bin`, quatro shaders da Ishtar sobre o mundo, arvores
/// contadas, pacote servidor para cliente exato em todas as camadas,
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
    conferir(mundo.terra_seca() > 10_000, format!("terra seca {} celulas", mundo.terra_seca()))?;
    conferir(mundo.agua() > 1_000, format!("agua {} celulas", mundo.agua()))?;

    let caminho = std::env::temp_dir().join("eet-fixture.bin");
    gravar_bin(&mundo, &caminho)?;
    let lido = carregar_bin(&caminho)?;
    conferir(
        lido.height == mundo.height && lido.water == mundo.water && lido.mask == mundo.mask,
        "ida e volta do .bin no formato TMNKWRLD exata".to_string(),
    )?;

    let mut servidor = Servidor::novo(lido, semente, 10.5);
    conferir(!servidor.arvores.is_empty(), format!("arvores espalhadas {}", servidor.arvores.len()))?;
    let mut por_especie: HashMap<&str, usize> = HashMap::new();
    for a in &servidor.arvores {
        *por_especie.entry(ARVORES[a.especie].nome).or_default() += 1;
    }
    let mut especies: Vec<_> = por_especie.iter().collect();
    especies.sort();
    conferir(especies.len() >= 2, format!("especies presentes {especies:?}"))?;
    conferir(
        servidor.arvores.iter().all(|a| {
            let k = servidor.mundo.idx(a.i, a.j);
            servidor.mundo.mask[k] == 1 && servidor.mundo.height[k] > servidor.mundo.mar_m && servidor.mundo.height[k] >= servidor.mundo.water[k]
        }),
        "nenhuma arvore em agua ou fora da forma".to_string(),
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
