//! HUD do `jogar3d` em dois overlays separados, pedido de
//! Mateus em 2026-12-29 depois da foto com as cidades
//! flutuando e a bussola gigante na parte inferior.
//!
//! Minimapa quadrado no canto superior esquerdo, com terreno,
//! assentamentos etiquetados, jogador e norte. Bussola
//! compacta na parte inferior central, com cardeais,
//! marcadores numerados e etiquetas das estruturas proximas.
//! Clique num assentamento do minimapa teleporta, sem cacar
//! cidade em mundo de 12 km.
//!
//! Cada overlay tem textura propria rasterizada na CPU com
//! densidade tripla em relacao ao tamanho de exibicao, para o
//! texto ficar nitido quando o quad desce para a janela.
//! Glifos 5x7 proprios em escala alta, maiusculas sem acento,
//! etiqueta sempre com fundo e dentro da textura. Norte e
//! menos z, leste e mais x: rumo zero aponta para menos z e
//! cresce para leste. Coordenadas de assentamento e do olho
//! sao globais, na mesma escala do mundo total amostrado.

use enki::render::Renderer;
use enki::terrain::World;

use crate::marduk::Assentamento;

/// Densidade da textura interna em relacao a exibicao.
pub const ESCALA_TEXTURA: u32 = 3;
/// Lado de exibicao do minimapa, em pixels da janela.
pub const MAPA_EXIBICAO_LADO: f32 = 240.0;
/// Largura da textura interna do minimapa.
pub const MAPA_TEXTURA_LARGURA: u32 = 720;
/// Altura da textura interna do minimapa.
pub const MAPA_TEXTURA_ALTURA: u32 = 720;
/// Largura de exibicao da bussola, em pixels da janela.
pub const BUSSOLA_EXIBICAO_LARGURA: f32 = 560.0;
/// Altura de exibicao da bussola, em pixels da janela.
pub const BUSSOLA_EXIBICAO_ALTURA: f32 = 72.0;
/// Largura da textura interna da bussola.
pub const BUSSOLA_TEXTURA_LARGURA: u32 = 1680;
/// Altura da textura interna da bussola.
pub const BUSSOLA_TEXTURA_ALTURA: u32 = 216;

type Cor = [u8; 4];
const FUNDO: Cor = [8, 14, 24, 238];
const FUNDO_TAPE: Cor = [13, 24, 42, 255];
const FUNDO_ETIQUETA: Cor = [4, 8, 16, 222];
const BORDA: Cor = [255, 183, 213, 255];
const TEXTO: Cor = [245, 248, 255, 255];
const TEXTO_FRACO: Cor = [178, 196, 220, 255];
const ROSA: Cor = [255, 92, 168, 255];
const OURO: Cor = [255, 205, 72, 255];
const AZUL: Cor = [72, 190, 255, 255];
const VERDE: Cor = [92, 255, 150, 255];
const PRETO: Cor = [0, 0, 0, 255];

/// Retangulo do minimapa na janela, em pixels fisicos:
/// canto superior esquerdo, quadrado, encolhendo so quando a
/// janela nao comporta o tamanho de exibicao.
pub fn retangulo_minimapa(janela: (u32, u32)) -> (f32, f32, f32, f32) {
    let (w, h) = (janela.0.max(1) as f32, janela.1.max(1) as f32);
    let margem = 12.0_f32.min(w * 0.03).min(h * 0.03);
    let lado = MAPA_EXIBICAO_LADO
        .min(w - margem * 2.0)
        .min(h - margem * 2.0)
        .min(h * 0.55)
        .max(1.0);
    (margem, margem, lado, lado)
}

/// Retangulo da bussola na janela, em pixels fisicos:
/// faixa compacta inferior central, proporcao da textura
/// preservada para o texto nao deformar.
pub fn retangulo_bussola(janela: (u32, u32)) -> (f32, f32, f32, f32) {
    let (w, h) = (janela.0.max(1) as f32, janela.1.max(1) as f32);
    let margem = 12.0_f32.min(w * 0.03).min(h * 0.03);
    let mut largura = BUSSOLA_EXIBICAO_LARGURA.min(w - margem * 2.0).max(1.0);
    let mut altura = largura * BUSSOLA_EXIBICAO_ALTURA / BUSSOLA_EXIBICAO_LARGURA;
    if altura > h * 0.35 {
        altura = (h * 0.35).max(1.0);
        largura = altura * BUSSOLA_EXIBICAO_LARGURA / BUSSOLA_EXIBICAO_ALTURA;
    }
    ((w - largura) / 2.0, (h - margem - altura).max(0.0), largura, altura)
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

pub fn distancia_m(olho_global: [f32; 3], a: &Assentamento) -> f64 {
    let dx = a.centro_x - olho_global[0] as f64;
    let dz = a.centro_z - olho_global[2] as f64;
    (dx * dx + dz * dz).sqrt()
}

/// Assentamentos ordenados por distancia ao jogador.
pub fn proximos(
    olho_global: [f32; 3],
    assentamentos_globais: &[Assentamento],
) -> Vec<(usize, &Assentamento, f64)> {
    let mut v: Vec<(usize, &Assentamento, f64)> = assentamentos_globais
        .iter()
        .enumerate()
        .map(|(i, a)| (i, a, distancia_m(olho_global, a)))
        .collect();
    v.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    v
}

/// Posicao de um ponto global do mundo na textura do
/// minimapa, com o mundo total de lado `mundo_total_m`.
pub fn ponto_minimapa(x: f64, z: f64, mundo_total_m: f32) -> (f32, f32) {
    let lado = mundo_total_m.max(1.0) as f64;
    (
        (x / lado).clamp(0.0, 1.0) as f32 * (MAPA_TEXTURA_LARGURA - 1) as f32,
        (z / lado).clamp(0.0, 1.0) as f32 * (MAPA_TEXTURA_ALTURA - 1) as f32,
    )
}

/// Clique na janela vira assentamento: converte o clique
/// pelo retangulo do minimapa para a textura dele e escolhe
/// o marcador mais perto, dentro de dezoito pixels de
/// exibicao. Fora do minimapa, nada.
pub fn assentamento_do_clique(
    clique: (f64, f64),
    janela: (u32, u32),
    mundo_total_m: f32,
    assentamentos_globais: &[Assentamento],
) -> Option<usize> {
    let (rx, ry, rw, rh) = retangulo_minimapa(janela);
    let (cx, cy) = (clique.0 as f32, clique.1 as f32);
    let folga = 6.0;
    if cx < rx - folga || cx > rx + rw + folga || cy < ry - folga || cy > ry + rh + folga {
        return None;
    }
    let tx = ((cx - rx) / rw * MAPA_TEXTURA_LARGURA as f32)
        .clamp(0.0, (MAPA_TEXTURA_LARGURA - 1) as f32);
    let ty = ((cy - ry) / rh * MAPA_TEXTURA_ALTURA as f32)
        .clamp(0.0, (MAPA_TEXTURA_ALTURA - 1) as f32);
    let tolerancia = 18.0 * ESCALA_TEXTURA as f32;
    assentamentos_globais
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let (px, py) = ponto_minimapa(a.centro_x, a.centro_z, mundo_total_m);
            (i, (px - tx).hypot(py - ty))
        })
        .filter(|(_, d)| *d <= tolerancia)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(i, _)| i)
}

/// Tela RGBA de um overlay, com primitivas em pixels da
/// textura interna.
struct Tela {
    largura: i32,
    altura: i32,
    rgba: Vec<u8>,
}

impl Tela {
    fn nova(largura: u32, altura: u32) -> Tela {
        Tela {
            largura: largura as i32,
            altura: altura as i32,
            rgba: vec![0; (largura * altura * 4) as usize],
        }
    }

    fn pixel(&mut self, x: i32, y: i32, cor: Cor) {
        if x < 0 || y < 0 || x >= self.largura || y >= self.altura {
            return;
        }
        let k = ((y * self.largura + x) * 4) as usize;
        if cor[3] == 255 {
            self.rgba[k..k + 4].copy_from_slice(&cor);
            return;
        }
        let a = cor[3] as u32;
        for c in 0..3 {
            self.rgba[k + c] =
                ((cor[c] as u32 * a + self.rgba[k + c] as u32 * (255 - a)) / 255) as u8;
        }
        self.rgba[k + 3] = self.rgba[k + 3].max(cor[3]);
    }

    fn retangulo(&mut self, x: i32, y: i32, w: i32, h: i32, cor: Cor) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.largura);
        let y1 = (y + h).min(self.altura);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        if cor[3] == 255 {
            for yy in y0..y1 {
                let inicio = ((yy * self.largura + x0) * 4) as usize;
                let fim = ((yy * self.largura + x1) * 4) as usize;
                for px in self.rgba[inicio..fim].chunks_exact_mut(4) {
                    px.copy_from_slice(&cor);
                }
            }
            return;
        }
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.pixel(xx, yy, cor);
            }
        }
    }

    fn borda(&mut self, x: i32, y: i32, w: i32, h: i32, espessura: i32, cor: Cor) {
        self.retangulo(x, y, w, espessura, cor);
        self.retangulo(x, y + h - espessura, w, espessura, cor);
        self.retangulo(x, y, espessura, h, cor);
        self.retangulo(x + w - espessura, y, espessura, h, cor);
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

    fn anel(&mut self, cx: i32, cy: i32, r: i32, espessura: i32, cor: Cor) {
        let externo = r + espessura / 2;
        let interno = (r - espessura / 2).max(0);
        for y in cy - externo..=cy + externo {
            for x in cx - externo..=cx + externo {
                let d2 = (x - cx) * (x - cx) + (y - cy) * (y - cy);
                if d2 <= externo * externo && d2 >= interno * interno {
                    self.pixel(x, y, cor);
                }
            }
        }
    }

    fn linha(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, espessura: i32, cor: Cor) {
        let passos = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        let metade = espessura / 2;
        for i in 0..=passos {
            let x = x0 + (x1 - x0) * i / passos;
            let y = y0 + (y1 - y0) * i / passos;
            self.retangulo(x - metade, y - metade, espessura, espessura, cor);
        }
    }

    fn largura_texto(texto: &str, escala: i32) -> i32 {
        let n = texto.chars().count() as i32;
        if n == 0 {
            0
        } else {
            n * 6 * escala - escala
        }
    }

    fn altura_texto(escala: i32) -> i32 {
        7 * escala
    }

    fn texto(&mut self, x: i32, y: i32, escala: i32, cor: Cor, texto: &str) {
        let mut cx = x;
        for ch in texto.chars() {
            for (linha, bits) in glifo(ch).iter().enumerate() {
                for coluna in 0..5 {
                    if bits & (1 << (4 - coluna)) != 0 {
                        self.retangulo(
                            cx + coluna * escala,
                            y + linha as i32 * escala,
                            escala,
                            escala,
                            cor,
                        );
                    }
                }
            }
            cx += 6 * escala;
        }
    }

    fn texto_sombra(&mut self, x: i32, y: i32, escala: i32, cor: Cor, texto: &str) {
        let desloc = (escala / 2).max(2);
        self.texto(x + desloc, y + desloc, escala, [0, 0, 0, 190], texto);
        self.texto(x, y, escala, cor, texto);
    }

    fn texto_centrado(&mut self, cx: i32, y: i32, escala: i32, cor: Cor, texto: &str) {
        self.texto_sombra(cx - Self::largura_texto(texto, escala) / 2, y, escala, cor, texto);
    }

    /// Etiqueta com fundo escuro e borda na cor do marcador,
    /// presa dentro da textura para nunca cortar. Devolve o
    /// retangulo desenhado.
    fn etiqueta(
        &mut self,
        x: i32,
        y: i32,
        escala: i32,
        cor: Cor,
        texto: &str,
    ) -> (i32, i32, i32, i32) {
        let pad_x = escala * 2 + 2;
        let pad_y = escala + 2;
        let w = Self::largura_texto(texto, escala) + pad_x * 2;
        let h = Self::altura_texto(escala) + pad_y * 2;
        let ex = x.clamp(4, (self.largura - w - 4).max(4));
        let ey = y.clamp(4, (self.altura - h - 4).max(4));
        self.retangulo(ex, ey, w, h, FUNDO_ETIQUETA);
        self.borda(ex, ey, w, h, 3, cor);
        self.texto(ex + pad_x, ey + pad_y, escala, cor, texto);
        (ex, ey, w, h)
    }

    fn tamanho_etiqueta(texto: &str, escala: i32) -> (i32, i32) {
        (
            Self::largura_texto(texto, escala) + (escala * 2 + 2) * 2,
            Self::altura_texto(escala) + (escala + 2) * 2,
        )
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
        '^' => [0x04, 0x0A, 0x11, 0, 0, 0, 0],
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

fn raio_tipo(tipo: &str) -> i32 {
    match tipo {
        "capital" => 17,
        "cidade" => 14,
        "vila" => 12,
        "aldeia" => 11,
        _ => 12,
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
    } else if maximo == 0 {
        String::new()
    } else {
        limpo.chars().take(maximo.saturating_sub(1)).collect::<String>() + ">"
    }
}

/// Etiqueta numerada com nome cabendo em `maximo` caracteres.
fn etiqueta_assentamento(indice: usize, nome: &str, maximo: usize) -> String {
    let numero = format!("{}", indice + 1);
    let sobra = maximo.saturating_sub(numero.len() + 1);
    format!("{} {}", numero, nome_curto(nome, sobra))
}

fn area_sobreposta(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> i64 {
    let w = (a.0 + a.2).min(b.0 + b.2) - a.0.max(b.0);
    let h = (a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1);
    if w > 0 && h > 0 {
        w as i64 * h as i64
    } else {
        0
    }
}

/// Rasteriza o minimapa: terreno do mundo total amostrado,
/// assentamentos globais etiquetados sem cortar, jogador na
/// direcao do rumo e selo do norte. Devolve RGBA de
/// `MAPA_TEXTURA_LARGURA` por `MAPA_TEXTURA_ALTURA`.
pub fn gerar_mapa_rgba(
    mundo_total_sample: &World,
    assentamentos_globais: &[Assentamento],
    olho_global: [f32; 3],
    rumo_atual_graus: f64,
    atual: Option<usize>,
) -> Vec<u8> {
    let lado = MAPA_TEXTURA_LARGURA as i32;
    let mut t = Tela::nova(MAPA_TEXTURA_LARGURA, MAPA_TEXTURA_ALTURA);
    t.retangulo(0, 0, lado, lado, FUNDO);

    // Relevo normalizado por amostra esparsa das alturas,
    // para nao varrer a grade inteira a cada raster.
    let n = mundo_total_sample.n.max(1);
    let (mut hmin, mut hmax) = (f32::INFINITY, f32::NEG_INFINITY);
    for sj in 0..=180usize {
        let j = sj * (n - 1) / 180;
        for si in 0..=180usize {
            let i = si * (n - 1) / 180;
            if let Some(&v) = mundo_total_sample.height.get(j * n + i) {
                if v.is_finite() {
                    hmin = hmin.min(v);
                    hmax = hmax.max(v);
                }
            }
        }
    }

    // Terreno: cor do mundo amostrada, agua azul forte,
    // relevo sombreado pela altura normalizada simples.
    for y in 0..lado {
        let j = (y as usize * (n - 1)) / (lado as usize - 1);
        for x in 0..lado {
            let i = (x as usize * (n - 1)) / (lado as usize - 1);
            let k = j * n + i;
            let altura = mundo_total_sample.height.get(k).copied().unwrap_or(0.0);
            let cor = if mundo_total_sample.mask.get(k).copied().unwrap_or(1) == 0 {
                [10, 16, 28, 255]
            } else if altura <= mundo_total_sample.sea + 0.5
                || mundo_total_sample.river.get(k).copied().unwrap_or(0.0) > 0.55
            {
                [24, 118, 220, 255]
            } else {
                let base = mundo_total_sample.color.get(k).copied().unwrap_or([70, 170, 80]);
                let relevo = if hmax > hmin {
                    0.72 + 0.55 * ((altura - hmin) / (hmax - hmin)).clamp(0.0, 1.0)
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
            t.pixel(x, y, cor);
        }
    }
    // Grade leve de referencia, um sexto do mundo por celula.
    for passo in 1..6 {
        let p = passo * lado / 6;
        t.retangulo(p, 0, 2, lado, [255, 255, 255, 34]);
        t.retangulo(0, p, lado, 2, [255, 255, 255, 34]);
    }

    // Marcadores primeiro, etiquetas depois por prioridade:
    // atual, capital, cidade, vila, aldeia e o resto.
    let mundo_m = mundo_total_sample.world;
    let posicoes: Vec<(i32, i32)> = assentamentos_globais
        .iter()
        .map(|a| {
            let (px, py) = ponto_minimapa(a.centro_x, a.centro_z, mundo_m);
            (px.round() as i32, py.round() as i32)
        })
        .collect();
    for (i, a) in assentamentos_globais.iter().enumerate() {
        let (px, py) = posicoes[i];
        let cor = cor_tipo(&a.tipo);
        let raio = raio_tipo(&a.tipo);
        t.circulo(px, py, raio + 5, PRETO);
        t.circulo(px, py, raio, cor);
        t.circulo(px, py, 4, TEXTO);
        if atual == Some(i) {
            t.anel(px, py, raio + 13, 5, TEXTO);
            t.anel(px, py, raio + 19, 3, PRETO);
        }
    }

    // Selo do norte reservado no topo central, marcadores e
    // jogador tambem, para nenhuma etiqueta nascer embaixo
    // deles nem cobrir outro marcador.
    let norte = (lado / 2 - 30, 10, 60, 92);
    let mut ocupados: Vec<(i32, i32, i32, i32)> =
        vec![(norte.0 - 6, norte.1 - 6, norte.2 + 12, norte.3 + 12)];
    for (i, a) in assentamentos_globais.iter().enumerate() {
        let (px, py) = posicoes[i];
        let r = raio_tipo(&a.tipo) + 8;
        ocupados.push((px - r, py - r, r * 2, r * 2));
    }
    let (jogador_x, jogador_y) =
        ponto_minimapa(olho_global[0] as f64, olho_global[2] as f64, mundo_m);
    ocupados.push((
        jogador_x.round() as i32 - 40,
        jogador_y.round() as i32 - 40,
        80,
        80,
    ));

    let prioridade = |i: usize| -> u8 {
        if atual == Some(i) {
            0
        } else {
            match assentamentos_globais[i].tipo.as_str() {
                "capital" => 1,
                "cidade" => 2,
                "vila" => 3,
                "aldeia" => 4,
                _ => 5,
            }
        }
    };
    let mut ordem: Vec<usize> = (0..assentamentos_globais.len()).collect();
    ordem.sort_by_key(|&i| (prioridade(i), i));

    for i in ordem {
        let a = &assentamentos_globais[i];
        let (px, py) = posicoes[i];
        let cor = if atual == Some(i) { TEXTO } else { cor_tipo(&a.tipo) };
        let texto = etiqueta_assentamento(i, &a.nome, 11);
        let escala = 4;
        let (w, h) = Tela::tamanho_etiqueta(&texto, escala);
        let raio = raio_tipo(&a.tipo);
        // Candidatos em aneis ao redor do marcador: perto
        // primeiro, afastando so quando o aglomerado pede.
        let mut candidatos: Vec<(i32, i32)> = Vec::new();
        for anel in [0, 44, 88, 132, 176, 220] {
            candidatos.extend([
                (px + raio + 12 + anel, py - h / 2),
                (px - raio - 12 - anel - w, py - h / 2),
                (px - w / 2, py - raio - 14 - anel - h),
                (px - w / 2, py + raio + 14 + anel),
                (px + raio + 10 + anel, py - raio - 12 - anel / 2 - h),
                (px + raio + 10 + anel, py + raio + 12 + anel / 2),
                (px - raio - 10 - anel - w, py - raio - 12 - anel / 2 - h),
                (px - raio - 10 - anel - w, py + raio + 12 + anel / 2),
                (px - w / 2 + anel, py - raio - 14 - h),
                (px - w / 2 - anel, py + raio + 14),
                (px - w / 2 - anel, py - raio - 14 - h),
                (px - w / 2 + anel, py + raio + 14),
            ]);
        }
        // Melhor candidato: dentro da textura e com a menor
        // sobreposicao com o que ja esta no mapa. O empate
        // fica com a posicao mais perto do marcador.
        let mut melhor: Option<(i64, (i32, i32, i32, i32))> = None;
        for (cx, cy) in candidatos {
            let ex = cx.clamp(6, (lado - w - 6).max(6));
            let ey = cy.clamp(6, (lado - h - 6).max(6));
            let ret = (ex, ey, w, h);
            let sobreposicao: i64 = ocupados.iter().map(|o| area_sobreposta(ret, *o)).sum();
            let distancia = ((ex + w / 2 - px).abs() + (ey + h / 2 - py).abs()) as i64;
            let custo = sobreposicao * 16 + distancia;
            if melhor.map(|(c, _)| custo < c).unwrap_or(true) {
                melhor = Some((custo, ret));
            }
        }
        let ret = melhor.map(|(_, r)| r).unwrap_or((6, 6, w, h));
        // Fio curto do marcador ate a etiqueta escolhida.
        let alvo_x = (ret.0 + ret.2 / 2).clamp(ret.0, ret.0 + ret.2);
        let alvo_y = (ret.1 + ret.3 / 2).clamp(ret.1, ret.1 + ret.3);
        t.linha(px, py, alvo_x, alvo_y, 5, [0, 0, 0, 170]);
        t.linha(px, py, alvo_x, alvo_y, 2, cor);
        let desenhado = t.etiqueta(ret.0, ret.1, escala, cor, &texto);
        ocupados.push(desenhado);
    }

    // Jogador por cima: seta branca com contorno preto na
    // direcao do rumo e miolo rosa.
    let (jx, jy) = ponto_minimapa(olho_global[0] as f64, olho_global[2] as f64, mundo_m);
    let rad = rumo_atual_graus.to_radians();
    let (dx, dy) = (rad.sin() as f32, -rad.cos() as f32);
    let ponta = ((jx + dx * 46.0).round() as i32, (jy + dy * 46.0).round() as i32);
    let esquerda = (
        (jx - dy * 24.0 - dx * 20.0).round() as i32,
        (jy + dx * 24.0 - dy * 20.0).round() as i32,
    );
    let direita = (
        (jx + dy * 24.0 - dx * 20.0).round() as i32,
        (jy - dx * 24.0 - dy * 20.0).round() as i32,
    );
    for (espessura, cor) in [(13, PRETO), (7, TEXTO)] {
        t.linha(ponta.0, ponta.1, esquerda.0, esquerda.1, espessura, cor);
        t.linha(ponta.0, ponta.1, direita.0, direita.1, espessura, cor);
        t.linha(esquerda.0, esquerda.1, direita.0, direita.1, espessura, cor);
    }
    t.circulo(jx.round() as i32, jy.round() as i32, 13, PRETO);
    t.circulo(jx.round() as i32, jy.round() as i32, 9, ROSA);

    // Selo do norte desenhado por ultimo no espaco reservado.
    t.retangulo(norte.0, norte.1, norte.2, norte.3, FUNDO_ETIQUETA);
    t.borda(norte.0, norte.1, norte.2, norte.3, 3, BORDA);
    t.texto_centrado(lado / 2, norte.1 + 8, 5, ROSA, "N");
    t.linha(lado / 2, norte.1 + 82, lado / 2, norte.1 + 56, 6, TEXTO);
    t.linha(lado / 2, norte.1 + 52, lado / 2 - 11, norte.1 + 66, 6, TEXTO);
    t.linha(lado / 2, norte.1 + 52, lado / 2 + 11, norte.1 + 66, 6, TEXTO);

    t.borda(0, 0, lado, lado, 6, BORDA);
    t.rgba
}

/// Rasteriza a bussola compacta: faixa de cento e oitenta
/// graus centrada no rumo atual, cardeais, marcadores
/// numerados na direcao certa e etiquetas das quatro
/// estruturas mais proximas em uma linha. Devolve RGBA de
/// `BUSSOLA_TEXTURA_LARGURA` por `BUSSOLA_TEXTURA_ALTURA`.
pub fn gerar_bussola_rgba(
    assentamentos_globais: &[Assentamento],
    olho_global: [f32; 3],
    rumo_atual_graus: f64,
    atual: Option<usize>,
) -> Vec<u8> {
    let largura = BUSSOLA_TEXTURA_LARGURA as i32;
    let altura = BUSSOLA_TEXTURA_ALTURA as i32;
    let centro_x = largura / 2;
    let mut t = Tela::nova(BUSSOLA_TEXTURA_LARGURA, BUSSOLA_TEXTURA_ALTURA);
    t.retangulo(0, 0, largura, altura, FUNDO);
    t.retangulo(10, 10, largura - 20, 100, FUNDO_TAPE);
    t.retangulo(10, 116, largura - 20, altura - 126, [10, 18, 32, 255]);

    // Linha do rumo atual no centro da faixa.
    t.retangulo(centro_x - 3, 58, 6, 52, ROSA);

    // Cardeais e marcas a cada quinze graus.
    for grau in (0..360).step_by(15) {
        let dif = diferenca_rumo(grau as f64, rumo_atual_graus);
        if dif.abs() > 90.0 {
            continue;
        }
        let x = centro_x + (dif / 90.0 * (centro_x - 36) as f64).round() as i32;
        let maior = grau % 45 == 0;
        if maior {
            t.retangulo(x - 2, 58, 5, 20, TEXTO_FRACO);
        } else {
            t.retangulo(x - 1, 64, 3, 14, TEXTO_FRACO);
        }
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
            let rx = x.clamp(52, largura - 52);
            t.texto_centrado(rx, 14, 5, cor, r);
        }
    }
    // Triangulo do centro abaixo do cardeal, sem cobrir a
    // letra quando o rumo aponta exatamente para ele.
    t.linha(centro_x - 14, 58, centro_x + 14, 58, 6, ROSA);
    t.linha(centro_x - 14, 58, centro_x, 76, 6, ROSA);
    t.linha(centro_x + 14, 58, centro_x, 76, 6, ROSA);

    let ordenados = proximos(olho_global, assentamentos_globais);

    // Marcadores numerados na faixa, os mais longe primeiro
    // para os proximos ficarem por cima quando encostam.
    for (i, a, _) in ordenados.iter().rev() {
        let rumo = rumo_graus(
            a.centro_x - olho_global[0] as f64,
            a.centro_z - olho_global[2] as f64,
        );
        let dif = diferenca_rumo(rumo, rumo_atual_graus);
        if dif.abs() > 90.0 {
            continue;
        }
        let x = (centro_x + (dif / 90.0 * (centro_x - 36) as f64).round() as i32)
            .clamp(44, largura - 44);
        let cor = cor_tipo(&a.tipo);
        t.circulo(x, 92, 15, PRETO);
        t.circulo(x, 92, 11, cor);
        if atual == Some(*i) {
            t.anel(x, 92, 18, 4, TEXTO);
        }
        let numero = format!("{}", i + 1);
        let (w, _) = Tela::tamanho_etiqueta(&numero, 3);
        let ex = if x + 20 + w <= largura - 8 { x + 20 } else { x - 20 - w };
        t.etiqueta(ex, 78, 3, cor, &numero);
    }

    // Fora da faixa: seta numerada na borda do lado certo,
    // so para as tres mais proximas, sem empilhar seta.
    let mut setas = [0usize; 2];
    for (ordem, (i, a, _)) in ordenados.iter().enumerate() {
        if ordem >= 3 {
            break;
        }
        let rumo = rumo_graus(
            a.centro_x - olho_global[0] as f64,
            a.centro_z - olho_global[2] as f64,
        );
        let dif = diferenca_rumo(rumo, rumo_atual_graus);
        if dif.abs() <= 90.0 {
            continue;
        }
        let lado_seta = if dif < 0.0 { 0 } else { 1 };
        let passo = setas[lado_seta] as i32 * 110;
        setas[lado_seta] += 1;
        let cor = cor_tipo(&a.tipo);
        let numero = format!("{}", i + 1);
        let (w, _) = Tela::tamanho_etiqueta(&numero, 3);
        if dif < 0.0 {
            t.texto_centrado(40 + passo, 66, 5, cor, "<");
            t.etiqueta(66 + passo, 74, 3, cor, &numero);
        } else {
            t.texto_centrado(largura - 40 - passo, 66, 5, cor, ">");
            t.etiqueta(largura - 66 - passo - w, 74, 3, cor, &numero);
        }
    }

    // Rumo numerico no canto superior direito da faixa.
    let rumo_txt = format!("RUMO {:03.0}", rumo_atual_graus.rem_euclid(360.0).round().rem_euclid(360.0));
    let (w, _) = Tela::tamanho_etiqueta(&rumo_txt, 3);
    t.etiqueta(largura - 16 - w, 14, 3, OURO, &rumo_txt);

    // Etiquetas das quatro mais proximas em uma linha, cada
    // coluna com nome grande e detalhe com tipo, distancia
    // e seta do lado para onde virar.
    if ordenados.is_empty() {
        t.texto_centrado(centro_x, 128, 4, TEXTO_FRACO, "SEM ASSENTAMENTO PROXIMO");
        t.texto_centrado(centro_x, 168, 3, TEXTO_FRACO, "GERE NO MARDUK OU NO BOTAO DO EET");
    } else {
        let coluna_largura = (largura - 48) / 4;
        for (ordem, (i, a, dist)) in ordenados.iter().take(4).enumerate() {
            let x = 24 + ordem as i32 * coluna_largura;
            let cor = cor_tipo(&a.tipo);
            if atual == Some(*i) {
                t.retangulo(x - 8, 122, coluna_largura - 8, 82, [36, 22, 44, 255]);
                t.borda(x - 8, 122, coluna_largura - 8, 82, 3, BORDA);
            }
            let rumo = rumo_graus(
                a.centro_x - olho_global[0] as f64,
                a.centro_z - olho_global[2] as f64,
            );
            let dif = diferenca_rumo(rumo, rumo_atual_graus);
            let seta = if dif.abs() < 8.0 {
                "^"
            } else if dif < 0.0 {
                "<"
            } else {
                ">"
            };
            t.circulo(x + 14, 146, 15, PRETO);
            t.circulo(x + 14, 146, 11, cor);
            let titulo = etiqueta_assentamento(*i, &a.nome, 15);
            let cor_titulo = if atual == Some(*i) { TEXTO } else { cor };
            t.texto_sombra(x + 38, 130, 4, cor_titulo, &titulo);
            let detalhe = format!(
                "{} {} {}",
                nome_curto(&a.tipo, 9),
                distancia_texto(*dist),
                seta
            );
            t.texto(x + 38, 168, 3, TEXTO_FRACO, &detalhe);
        }
    }

    t.borda(0, 0, largura, altura, 6, BORDA);
    t.rgba
}

/// Um overlay na GPU: textura dinamica, uniforme do
/// retangulo e grupo de ligacao proprios.
struct OverlayGpu {
    uniform: wgpu::Buffer,
    textura: wgpu::Texture,
    bind: wgpu::BindGroup,
    largura: u32,
    altura: u32,
    ultima_rgba: Vec<u8>,
}

impl OverlayGpu {
    fn novo(
        r: &Renderer,
        bgl: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        largura: u32,
        altura: u32,
        rotulo: &str,
    ) -> OverlayGpu {
        let uniform = r.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(rotulo),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let textura = r.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(rotulo),
            size: wgpu::Extent3d { width: largura, height: altura, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let vista = textura.create_view(&Default::default());
        let bind = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(rotulo),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&vista),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        OverlayGpu { uniform, textura, bind, largura, altura, ultima_rgba: Vec::new() }
    }

    /// Sobe o RGBA so quando ele muda e tem o tamanho certo.
    fn subir(&mut self, r: &Renderer, rgba: &[u8]) {
        if rgba.len() != (self.largura * self.altura * 4) as usize
            || rgba == self.ultima_rgba.as_slice()
        {
            return;
        }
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
                bytes_per_row: Some(self.largura * 4),
                rows_per_image: Some(self.altura),
            },
            wgpu::Extent3d { width: self.largura, height: self.altura, depth_or_array_layers: 1 },
        );
        self.ultima_rgba = rgba.to_vec();
    }

    fn posicionar(&self, r: &Renderer, janela: (u32, u32), retangulo: (f32, f32, f32, f32)) {
        let (x, y, w, h) = retangulo;
        let (jw, jh) = (janela.0.max(1) as f32, janela.1.max(1) as f32);
        let ndc = [
            x / jw * 2.0 - 1.0,
            1.0 - (y + h) / jh * 2.0,
            (x + w) / jw * 2.0 - 1.0,
            1.0 - y / jh * 2.0,
        ];
        let mut bytes = [0u8; 16];
        for (i, f) in ndc.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&f.to_le_bytes());
        }
        r.queue.write_buffer(&self.uniform, 0, &bytes);
    }
}

/// Passe GPU do HUD: dois quads, minimapa superior esquerdo
/// e bussola inferior central, no mesmo passe sem
/// profundidade, por cima da cena.
pub struct MinimapaGpu {
    pipe: wgpu::RenderPipeline,
    mapa: OverlayGpu,
    bussola: OverlayGpu,
}

impl MinimapaGpu {
    pub fn novo(r: &Renderer, format: wgpu::TextureFormat) -> MinimapaGpu {
        let sampler = r.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("hud-amost"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bgl = r.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hud-bgl"),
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
        let layout = r.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hud-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let sh = r.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hud"),
            source: wgpu::ShaderSource::Wgsl(include_str!("minimapa.wgsl").into()),
        });
        let pipe = r.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hud-pipe"),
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
        let mapa = OverlayGpu::novo(
            r,
            &bgl,
            &sampler,
            MAPA_TEXTURA_LARGURA,
            MAPA_TEXTURA_ALTURA,
            "hud-minimapa",
        );
        let bussola = OverlayGpu::novo(
            r,
            &bgl,
            &sampler,
            BUSSOLA_TEXTURA_LARGURA,
            BUSSOLA_TEXTURA_ALTURA,
            "hud-bussola",
        );
        MinimapaGpu { pipe, mapa, bussola }
    }

    /// Desenha os dois overlays: `mapa_rgba` de
    /// `gerar_mapa_rgba` no retangulo do minimapa e
    /// `bussola_rgba` de `gerar_bussola_rgba` no retangulo
    /// da bussola, ambos para a janela dada.
    pub fn desenhar(
        &mut self,
        r: &Renderer,
        view: &wgpu::TextureView,
        janela: (u32, u32),
        mapa_rgba: &[u8],
        bussola_rgba: &[u8],
    ) {
        self.mapa.subir(r, mapa_rgba);
        self.bussola.subir(r, bussola_rgba);
        self.mapa.posicionar(r, janela, retangulo_minimapa(janela));
        self.bussola.posicionar(r, janela, retangulo_bussola(janela));
        let mut enc = r.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hud-minimapa-bussola"),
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
            pass.set_bind_group(0, &self.mapa.bind, &[]);
            pass.draw(0..6, 0..1);
            pass.set_bind_group(0, &self.bussola.bind, &[]);
            pass.draw(0..6, 0..1);
        }
        r.queue.submit([enc.finish()]);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn assentamento(nome: &str, tipo: &str, x: f64, z: f64) -> Assentamento {
        Assentamento {
            nome: nome.to_string(),
            tipo: tipo.to_string(),
            terreno: None,
            centro_x: x,
            centro_z: z,
            cota_base_m: 0.0,
            raio_m: 100.0,
            objetos: None,
            casas: None,
            depth: None,
            pai: None,
        }
    }

    #[test]
    fn retangulos_e_densidade() {
        assert_eq!(MAPA_TEXTURA_LARGURA as f32, MAPA_EXIBICAO_LADO * ESCALA_TEXTURA as f32);
        assert_eq!(
            BUSSOLA_TEXTURA_LARGURA as f32,
            BUSSOLA_EXIBICAO_LARGURA * ESCALA_TEXTURA as f32
        );
        assert_eq!(
            BUSSOLA_TEXTURA_ALTURA as f32,
            BUSSOLA_EXIBICAO_ALTURA * ESCALA_TEXTURA as f32
        );
        assert_eq!(retangulo_minimapa((1600, 900)), (12.0, 12.0, 240.0, 240.0));
        assert_eq!(retangulo_bussola((1600, 900)), (520.0, 816.0, 560.0, 72.0));
    }

    #[test]
    fn rumo_e_ordem() {
        assert!(rumo_graus(0.0, -1.0).abs() < 0.01);
        assert!((rumo_graus(1.0, 0.0) - 90.0).abs() < 0.01);
        assert!((diferenca_rumo(10.0, 350.0) - 20.0).abs() < 0.01);
        let lista = vec![
            assentamento("Longe", "vila", 9000.0, 9000.0),
            assentamento("Perto", "capital", 1000.0, 1000.0),
        ];
        let ordenados = proximos([1100.0, 0.0, 1000.0], &lista);
        assert_eq!(ordenados[0].0, 1);
    }

    #[test]
    fn clique_e_raster() {
        let lista = vec![assentamento("Capital", "capital", 6000.0, 6000.0)];
        let (rx, ry, rw, rh) = retangulo_minimapa((1600, 900));
        let (tx, ty) = ponto_minimapa(6000.0, 6000.0, 12000.0);
        let clique = (
            (rx + tx / MAPA_TEXTURA_LARGURA as f32 * rw) as f64,
            (ry + ty / MAPA_TEXTURA_ALTURA as f32 * rh) as f64,
        );
        assert_eq!(
            assentamento_do_clique(clique, (1600, 900), 12000.0, &lista),
            Some(0)
        );
        assert_eq!(
            assentamento_do_clique((800.0, 450.0), (1600, 900), 12000.0, &lista),
            None
        );
        let mundo = World {
            n: 2,
            world: 12000.0,
            sea: 0.0,
            height: vec![10.0, 20.0, 30.0, 40.0],
            water: vec![0.0; 4],
            river: vec![0.0; 4],
            temp: vec![0.5; 4],
            humid: vec![0.5; 4],
            color: vec![[70, 170, 80]; 4],
            mask: vec![1; 4],
        };
        let mapa = gerar_mapa_rgba(&mundo, &lista, [6000.0, 80.0, 6500.0], 0.0, Some(0));
        assert_eq!(mapa.len(), (MAPA_TEXTURA_LARGURA * MAPA_TEXTURA_ALTURA * 4) as usize);
        let bussola = gerar_bussola_rgba(&lista, [6000.0, 80.0, 6500.0], 0.0, Some(0));
        assert_eq!(
            bussola.len(),
            (BUSSOLA_TEXTURA_LARGURA * BUSSOLA_TEXTURA_ALTURA * 4) as usize
        );
    }
}
