//! Minimapa e bussola do `jogar3d`, pedido de Mateus em
//! 2026-12-29: modulo na area inferior da janela mostrando o
//! terreno, os assentamentos do Marduk, o jogador e o norte,
//! mais bussola com direcao, distancia e etiqueta das
//! estruturas proximas. Clique num assentamento do minimapa
//! teleporta, sem cacar cidade em mundo de 12 km.
//!
//! Rasterizacao propria em CPU numa textura RGBA pequena,
//! atualizada no maximo a cada 100 ms ou quando o jogador anda
//! ou gira o bastante, e um quad wgpu na area inferior. Sem
//! fonte externa: glifos 5x7 proprios, maiusculas sem acento.
//! Norte e menos z, leste e mais x, igual a bussola: rumo
//! zero aponta para menos z e cresce para leste.

use enki::render::Renderer;
use enki::terrain::World;

use crate::marduk::Assentamento;

pub const LARGURA: u32 = 1400;
pub const ALTURA: u32 = 260;
const MAPA_X: i32 = 12;
const MAPA_Y: i32 = 12;
const MAPA_LADO: i32 = 236;
const BUSSOLA_X: i32 = 272;
const BUSSOLA_Y: i32 = 34;
const BUSSOLA_LARGURA: i32 = LARGURA as i32 - BUSSOLA_X - 16;
const BUSSOLA_ALTURA: i32 = 62;

type Cor = [u8; 4];
const FUNDO: Cor = [8, 14, 24, 218];
const BORDA: Cor = [255, 183, 213, 255];
const TEXTO: Cor = [245, 248, 255, 255];
const TEXTO_FRACO: Cor = [178, 196, 220, 255];
const ROSA: Cor = [255, 92, 168, 255];
const OURO: Cor = [255, 205, 72, 255];
const AZUL: Cor = [72, 190, 255, 255];
const VERDE: Cor = [92, 255, 150, 255];

/// Retangulo do overlay na janela, em pixels fisicos: area
/// inferior inteira, altura contida para nao comer a cena.
pub fn retangulo_overlay(janela: (u32, u32)) -> (f32, f32, f32, f32) {
    let (w, h) = (janela.0.max(1) as f32, janela.1.max(1) as f32);
    let altura = (h * 0.24).clamp(140.0, 280.0).min(h * 0.45);
    (0.0, h - altura, w, altura)
}

/// Rumo em graus, zero norte e noventa leste.
pub fn rumo_graus(dx: f64, dz: f64) -> f64 {
    dx.atan2(-dz).to_degrees().rem_euclid(360.0)
}

/// Diferenca de rumo em menos cento e oitenta a cento e
/// oitenta: negativo esquerda, positivo direita.
pub fn diferenca_rumo(alvo: f64, atual: f64) -> f64 {
    (alvo - atual + 540.0).rem_euclid(360.0) - 180.0
}

pub fn distancia_m(olho: [f32; 3], a: &Assentamento) -> f64 {
    let dx = a.centro_x - olho[0] as f64;
    let dz = a.centro_z - olho[2] as f64;
    (dx * dx + dz * dz).sqrt()
}

/// Assentamentos ordenados por distancia ao jogador.
pub fn proximos<'a>(olho: [f32; 3], lista: &'a [Assentamento]) -> Vec<(usize, &'a Assentamento, f64)> {
    let mut v: Vec<(usize, &Assentamento, f64)> = lista
        .iter()
        .enumerate()
        .map(|(i, a)| (i, a, distancia_m(olho, a)))
        .collect();
    v.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    v
}

/// Posicao de um ponto do mundo no minimapa da textura.
pub fn ponto_minimapa(x: f64, z: f64, mundo_m: f32) -> (f32, f32) {
    let lado = mundo_m.max(1.0) as f64;
    (
        MAPA_X as f32 + (x / lado).clamp(0.0, 1.0) as f32 * MAPA_LADO as f32,
        MAPA_Y as f32 + (z / lado).clamp(0.0, 1.0) as f32 * MAPA_LADO as f32,
    )
}

/// Clique na janela vira assentamento: converte para a
/// textura do overlay e escolhe o marcador mais perto dentro
/// de dezoito pixels da textura. Fora do minimapa, nada.
pub fn assentamento_do_clique(
    clique: (f64, f64),
    janela: (u32, u32),
    mundo_m: f32,
    lista: &[Assentamento],
) -> Option<usize> {
    let (rx, ry, rw, rh) = retangulo_overlay(janela);
    let (cx, cy) = (clique.0 as f32, clique.1 as f32);
    if cx < rx || cx > rx + rw || cy < ry || cy > ry + rh {
        return None;
    }
    let tx = (cx - rx) / rw * LARGURA as f32;
    let ty = (cy - ry) / rh * ALTURA as f32;
    if tx < MAPA_X as f32 - 6.0
        || tx > (MAPA_X + MAPA_LADO) as f32 + 6.0
        || ty < MAPA_Y as f32 - 6.0
        || ty > (MAPA_Y + MAPA_LADO) as f32 + 6.0
    {
        return None;
    }
    lista
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let (px, py) = ponto_minimapa(a.centro_x, a.centro_z, mundo_m);
            (i, (px - tx).hypot(py - ty))
        })
        .filter(|(_, d)| *d <= 20.0)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(i, _)| i)
}

struct Tela {
    rgba: Vec<u8>,
}

impl Tela {
    fn nova() -> Tela {
        Tela { rgba: vec![0; (LARGURA * ALTURA * 4) as usize] }
    }
    fn pixel(&mut self, x: i32, y: i32, cor: Cor) {
        if x < 0 || y < 0 || x >= LARGURA as i32 || y >= ALTURA as i32 {
            return;
        }
        let k = ((y as u32 * LARGURA + x as u32) * 4) as usize;
        let a = cor[3] as u32;
        for c in 0..3 {
            self.rgba[k + c] = ((cor[c] as u32 * a + self.rgba[k + c] as u32 * (255 - a)) / 255) as u8;
        }
        self.rgba[k + 3] = self.rgba[k + 3].max(cor[3]);
    }
    fn retangulo(&mut self, x: i32, y: i32, w: i32, h: i32, cor: Cor) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.pixel(xx, yy, cor);
            }
        }
    }
    fn borda(&mut self, x: i32, y: i32, w: i32, h: i32, cor: Cor) {
        self.retangulo(x, y, w, 2, cor);
        self.retangulo(x, y + h - 2, w, 2, cor);
        self.retangulo(x, y, 2, h, cor);
        self.retangulo(x + w - 2, y, 2, h, cor);
    }
    fn circulo(&mut self, cx: i32, cy: i32, r: i32, cor: Cor) {
        for y in cy - r..=cy + r {
            for x in cx - r..=cx + r {
                if (x - cx) * (x - cx) + (y - cy) * (y - cy) <= r * r {
                    self.pixel(x, y, cor);
                }
            }
        }
    }
    fn linha(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, cor: Cor) {
        let passos = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for i in 0..=passos {
            let x = x0 + (x1 - x0) * i / passos;
            let y = y0 + (y1 - y0) * i / passos;
            self.retangulo(x - 1, y - 1, 3, 3, cor);
        }
    }
    fn texto(&mut self, x: i32, y: i32, escala: i32, cor: Cor, texto: &str) {
        let mut cx = x;
        for ch in texto.chars() {
            for (linha, bits) in glifo(ch).iter().enumerate() {
                for coluna in 0..5 {
                    if bits & (1 << (4 - coluna)) != 0 {
                        self.retangulo(cx + coluna * escala, y + linha as i32 * escala, escala, escala, cor);
                    }
                }
            }
            cx += 6 * escala;
        }
    }
    fn largura_texto(texto: &str, escala: i32) -> i32 {
        texto.chars().count() as i32 * 6 * escala
    }
    fn texto_centrado(&mut self, cx: i32, y: i32, escala: i32, cor: Cor, texto: &str) {
        self.texto(cx - Self::largura_texto(texto, escala) / 2, y, escala, cor, texto);
    }
}

fn normalizar(ch: char) -> char {
    match ch {
        'á' | 'à' | 'â' | 'ã' | 'Á' | 'À' | 'Â' | 'Ã' => 'A',
        'é' | 'ê' | 'É' | 'Ê' => 'E',
        'í' | 'Í' => 'I',
        'ó' | 'ô' | 'õ' | 'Ó' | 'Ô' | 'Õ' => 'O',
        'ú' | 'Ú' => 'U',
        'ç' | 'Ç' => 'C',
        outro => outro.to_ascii_uppercase(),
    }
}

fn glifo(ch: char) -> [u8; 7] {
    match normalizar(ch) {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x0A, 0x04, 0x04, 0x04, 0x0A, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0, 0, 0, 0, 0, 0x0C, 0x0C],
        ',' => [0, 0, 0, 0, 0x0C, 0x04, 0x08],
        '-' => [0, 0, 0, 0x1F, 0, 0, 0],
        '/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        ':' => [0, 0x0C, 0x0C, 0, 0x0C, 0x0C, 0],
        '+' => [0, 0x04, 0x04, 0x1F, 0x04, 0x04, 0],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        _ => [0; 7],
    }
}

fn cor_tipo(tipo: &str) -> Cor {
    match tipo {
        "capital" => ROSA,
        "cidade" => OURO,
        "vila" => VERDE,
        "aldeia" => AZUL,
        _ => TEXTO,
    }
}

fn distancia_texto(m: f64) -> String {
    if m >= 1000.0 {
        format!("{:.1} KM", m / 1000.0)
    } else {
        format!("{:.0} M", m)
    }
}

fn nome_curto(nome: &str, maximo: usize) -> String {
    let limpo: String = nome.chars().map(normalizar).collect();
    if limpo.chars().count() <= maximo {
        limpo
    } else {
        limpo.chars().take(maximo.saturating_sub(1)).collect::<String>() + ">"
    }
}

/// Rasteriza o overlay inteiro: minimapa com terreno,
/// assentamentos etiquetados, jogador e norte; bussola com
/// cardeais, marcadores na direcao certa e etiquetas das
/// estruturas mais proximas com distancia.
pub fn gerar_rgba(
    mundo: &World,
    assentamentos: &[Assentamento],
    olho: [f32; 3],
    rumo_atual_graus: f64,
    atual: Option<usize>,
) -> Vec<u8> {
    let mut t = Tela::nova();
    t.retangulo(0, 0, LARGURA as i32, ALTURA as i32, FUNDO);
    t.borda(0, 0, LARGURA as i32, ALTURA as i32, BORDA);

    // Minimapa: cor do mundo amostrada, agua azul forte,
    // relevo sombreado pela altura normalizada simples.
    let n = mundo.n.max(1);
    let alturas: Vec<f32> = mundo.height.iter().copied().filter(|v| v.is_finite()).collect();
    let (hmin, hmax) = alturas.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &v| (a.min(v), b.max(v)));
    for y in 0..MAPA_LADO {
        let j = ((y as f32 / MAPA_LADO as f32) * (n - 1) as f32).round() as usize;
        for x in 0..MAPA_LADO {
            let i = ((x as f32 / MAPA_LADO as f32) * (n - 1) as f32).round() as usize;
            let k = j.min(n - 1) * n + i.min(n - 1);
            let cor = if mundo.mask.get(k).copied().unwrap_or(1) == 0 {
                [10, 16, 28, 255]
            } else if mundo.height[k] <= mundo.sea + 0.5 || mundo.river[k] > 0.55 {
                [24, 118, 220, 255]
            } else {
                let base = mundo.color.get(k).copied().unwrap_or([70, 170, 80]);
                let relevo = if hmax > hmin {
                    0.72 + 0.55 * ((mundo.height[k] - hmin) / (hmax - hmin)).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                [
                    (base[0] as f32 * relevo).clamp(0.0, 255.0) as u8,
                    (base[1] as f32 * relevo).clamp(0.0, 255.0) as u8,
                    (base[2] as f32 * relevo).clamp(0.0, 255.0) as u8,
                    255,
                ]
            };
            t.pixel(MAPA_X + x, MAPA_Y + y, cor);
        }
    }
    t.borda(MAPA_X, MAPA_Y, MAPA_LADO, MAPA_LADO, BORDA);
    t.texto(MAPA_X + MAPA_LADO / 2 - 6, MAPA_Y + 5, 2, TEXTO, "N");
    t.linha(MAPA_X + MAPA_LADO / 2, MAPA_Y + 24, MAPA_X + MAPA_LADO / 2, MAPA_Y + 38, TEXTO);

    // Assentamentos com etiqueta curta ao lado do marcador.
    for (i, a) in assentamentos.iter().enumerate() {
        let (px, py) = ponto_minimapa(a.centro_x, a.centro_z, mundo.world);
        let (px, py) = (px as i32, py as i32);
        let cor = cor_tipo(&a.tipo);
        let raio = if a.tipo == "capital" { 7 } else { 5 };
        t.circulo(px, py, raio + 2, [0, 0, 0, 255]);
        t.circulo(px, py, raio, cor);
        if atual == Some(i) {
            t.borda(px - raio - 5, py - raio - 5, (raio + 5) * 2, (raio + 5) * 2, TEXTO);
        }
        let etiqueta = format!("{} {}", i + 1, nome_curto(&a.nome, 9));
        let largura = Tela::largura_texto(&etiqueta, 1);
        let ex = if px + 10 + largura > MAPA_X + MAPA_LADO { px - 10 - largura } else { px + 10 }
            .clamp(MAPA_X + 3, MAPA_X + MAPA_LADO - largura - 3);
        let desloc_y = if i % 2 == 0 { -16 } else { 10 };
        let ey = (py + desloc_y).clamp(MAPA_Y + 3, MAPA_Y + MAPA_LADO - 12);
        t.retangulo(ex - 2, ey - 2, largura + 4, 11, [0, 0, 0, 190]);
        t.texto(ex, ey, 1, cor, &etiqueta);
    }

    // Jogador: seta branca na direcao do rumo.
    let (jx, jy) = ponto_minimapa(olho[0] as f64, olho[2] as f64, mundo.world);
    let rad = rumo_atual_graus.to_radians();
    let (dx, dy) = (rad.sin() as f32, -rad.cos() as f32);
    let ponta = ((jx + dx * 15.0) as i32, (jy + dy * 15.0) as i32);
    let esquerda = ((jx - dy * 8.0 - dx * 7.0) as i32, (jy + dx * 8.0 - dy * 7.0) as i32);
    let direita = ((jx + dy * 8.0 - dx * 7.0) as i32, (jy - dx * 8.0 - dy * 7.0) as i32);
    t.linha(ponta.0, ponta.1, esquerda.0, esquerda.1, TEXTO);
    t.linha(ponta.0, ponta.1, direita.0, direita.1, TEXTO);
    t.linha(esquerda.0, esquerda.1, direita.0, direita.1, TEXTO);
    t.circulo(jx as i32, jy as i32, 3, ROSA);

    // Bussola: faixa de cento e oitenta graus centrada no
    // rumo atual, cardeais e marcadores de estrutura.
    t.texto(BUSSOLA_X, 10, 2, TEXTO, "BUSSOLA");
    let rumo_txt = format!("RUMO {:03.0}", rumo_atual_graus.rem_euclid(360.0));
    t.texto(BUSSOLA_X + BUSSOLA_LARGURA - Tela::largura_texto(&rumo_txt, 2), 10, 2, OURO, &rumo_txt);
    t.retangulo(BUSSOLA_X, BUSSOLA_Y, BUSSOLA_LARGURA, BUSSOLA_ALTURA, [13, 24, 42, 235]);
    t.borda(BUSSOLA_X, BUSSOLA_Y, BUSSOLA_LARGURA, BUSSOLA_ALTURA, BORDA);
    let centro_x = BUSSOLA_X + BUSSOLA_LARGURA / 2;
    t.linha(centro_x, BUSSOLA_Y + 4, centro_x, BUSSOLA_Y + BUSSOLA_ALTURA - 4, ROSA);
    for grau in (0..360).step_by(15) {
        let dif = diferenca_rumo(grau as f64, rumo_atual_graus);
        if dif.abs() > 90.0 {
            continue;
        }
        let x = centro_x + (dif / 90.0 * (BUSSOLA_LARGURA / 2 - 8) as f64) as i32;
        let maior = grau % 45 == 0;
        t.linha(x, BUSSOLA_Y + if maior { 8 } else { 18 }, x, BUSSOLA_Y + if maior { 30 } else { 27 }, TEXTO_FRACO);
        let rotulo = match grau {
            0 => Some("N"),
            45 => Some("NE"),
            90 => Some("L"),
            135 => Some("SE"),
            180 => Some("S"),
            225 => Some("SO"),
            270 => Some("O"),
            315 => Some("NO"),
            _ => None,
        };
        if let Some(r) = rotulo {
            let cor = if grau == 0 { ROSA } else { TEXTO };
            let rx = x.clamp(BUSSOLA_X + 14, BUSSOLA_X + BUSSOLA_LARGURA - 14);
            t.texto_centrado(rx, BUSSOLA_Y + 36, 2, cor, r);
        }
    }
    let ordenados = proximos(olho, assentamentos);
    for (ordem, (i, a, dist)) in ordenados.iter().enumerate() {
        let rumo = rumo_graus(a.centro_x - olho[0] as f64, a.centro_z - olho[2] as f64);
        let dif = diferenca_rumo(rumo, rumo_atual_graus);
        let cor = cor_tipo(&a.tipo);
        if dif.abs() <= 90.0 {
            let x = centro_x + (dif / 90.0 * (BUSSOLA_LARGURA / 2 - 8) as f64) as i32;
            let y = BUSSOLA_Y + 14 + (ordem % 2) as i32 * 8;
            t.circulo(x, y, 6, [0, 0, 0, 255]);
            t.circulo(x, y, 4, cor);
            t.texto_centrado(x, y - 18, 1, cor, &format!("{}", i + 1));
        } else if ordem < 3 {
            // Fora da faixa: seta na borda apontando o lado.
            let x = if dif < 0.0 { BUSSOLA_X + 12 } else { BUSSOLA_X + BUSSOLA_LARGURA - 12 };
            t.texto_centrado(x, BUSSOLA_Y + 12, 2, cor, if dif < 0.0 { "<" } else { ">" });
            let _ = dist;
        }
    }

    // Etiquetas das mais proximas, duas colunas.
    let lista_y = BUSSOLA_Y + BUSSOLA_ALTURA + 14;
    if ordenados.is_empty() {
        t.texto(BUSSOLA_X, lista_y, 2, TEXTO_FRACO, "SEM CIDADE: GERE NO MARDUK OU NO BOTAO DO EET");
    } else {
        for (ordem, (i, a, dist)) in ordenados.iter().take(6).enumerate() {
            let coluna = ordem / 3;
            let linha = ordem % 3;
            let x = BUSSOLA_X + coluna as i32 * (BUSSOLA_LARGURA / 2);
            let y = lista_y + linha as i32 * 42;
            let rumo = rumo_graus(a.centro_x - olho[0] as f64, a.centro_z - olho[2] as f64);
            let dif = diferenca_rumo(rumo, rumo_atual_graus);
            let seta = if dif.abs() < 8.0 {
                "^"
            } else if dif < 0.0 {
                "<"
            } else {
                ">"
            };
            let cor = cor_tipo(&a.tipo);
            t.circulo(x + 8, y + 8, 6, cor);
            let titulo = format!("{} {} {}", i + 1, nome_curto(&a.nome, 22), seta);
            t.texto(x + 22, y, 2, if atual == Some(*i) { TEXTO } else { cor }, &titulo);
            let detalhe = format!(
                "{} {} RUMO {:03.0}",
                nome_curto(&a.tipo, 10),
                distancia_texto(*dist),
                rumo
            );
            t.texto(x + 22, y + 18, 1, TEXTO_FRACO, &detalhe);
        }
    }
    t.texto(
        BUSSOLA_X,
        ALTURA as i32 - 18,
        1,
        TEXTO_FRACO,
        "CLIQUE NUM ASSENTAMENTO DO MINIMAPA PARA TELEPORTAR, T CICLA, 1..9 DIRETO",
    );
    t.rgba
}

/// Passe GPU do overlay: textura dinamica e quad inferior.
pub struct MinimapaGpu {
    pipe: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniform: wgpu::Buffer,
    textura: wgpu::Texture,
    ultima_rgba: Vec<u8>,
}

impl MinimapaGpu {
    pub fn novo(r: &Renderer, format: wgpu::TextureFormat) -> MinimapaGpu {
        let uniform = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("minimapa-uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let textura = r.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("minimapa-textura"),
            size: wgpu::Extent3d { width: LARGURA, height: ALTURA, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let vista = textura.create_view(&Default::default());
        let sampler = r.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("minimapa-amost"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bgl = r.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("minimapa-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: std::num::NonZeroU64::new(16),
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
            ],
        });
        let bind = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("minimapa-bind"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&vista) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let layout = r.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("minimapa-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let sh = r.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("minimapa"),
            source: wgpu::ShaderSource::Wgsl(include_str!("minimapa.wgsl").into()),
        });
        let pipe = r.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("minimapa-pipe"),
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
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        MinimapaGpu { pipe, bind, uniform, textura, ultima_rgba: Vec::new() }
    }

    pub fn desenhar(
        &mut self,
        r: &Renderer,
        view: &wgpu::TextureView,
        janela: (u32, u32),
        rgba: &[u8],
    ) {
        if rgba.len() == (LARGURA * ALTURA * 4) as usize && rgba != self.ultima_rgba.as_slice() {
            r.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.textura,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(LARGURA * 4),
                    rows_per_image: Some(ALTURA),
                },
                wgpu::Extent3d { width: LARGURA, height: ALTURA, depth_or_array_layers: 1 },
            );
            self.ultima_rgba = rgba.to_vec();
        }
        let (x, y, w, h) = retangulo_overlay(janela);
        let (jw, jh) = (janela.0.max(1) as f32, janela.1.max(1) as f32);
        let ndc = [
            x / jw * 2.0 - 1.0,
            1.0 - (y + h) / jh * 2.0,
            (x + w) / jw * 2.0 - 1.0,
            1.0 - y / jh * 2.0,
        ];
        let bytes: Vec<u8> = ndc.iter().flat_map(|f| f.to_le_bytes()).collect();
        r.queue.write_buffer(&self.uniform, 0, &bytes);
        let mut enc = r.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("minimapa-bussola"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipe);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..6, 0..1);
        }
        r.queue.submit([enc.finish()]);
    }
}
