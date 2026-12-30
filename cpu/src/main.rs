//! EET CPU-only: software render sem GPU, wgpu, winit, Fortran ou
//! dependencias. Le o TMNKWRLD do Enki por amostragem com seek,
//! nunca carrega a grade inteira, e desenha terreno, agua, cidade
//! OBJ limitada e vegetacao por hash num z-buffer proprio.
//!
//! Alvos declarados: Asus EeePC 701 x86 de 32 bits, x86_64 ate
//! ThinkPad linha P recente, ARM64, RISC-V 64, SPARC64 Linux e
//! UltraSPARC Solaris onde houver Rust. SPARC V8 e Solaris sem
//! Rust usam o reserva C99 ao lado, `eet_cpu.c`, mesmo formato e
//! mesmos perfis. Todo numero do arquivo e little-endian explicito,
//! entao big-endian SPARC le igual.

use std::env;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Perfil {
    nome: &'static str,
    largura: usize,
    altura: usize,
    grade: usize,
    vista_m: f32,
    passo_m: f32,
    triangulos: usize,
    memoria_mb: usize,
    nucleos: usize,
    alvo_ms: f32,
}

const EEEPC701: Perfil = Perfil { nome: "eeepc701", largura: 400, altura: 240, grade: 128, vista_m: 900.0, passo_m: 7.0, triangulos: 12_000, memoria_mb: 64, nucleos: 1, alvo_ms: 100.0 };
const SPARC_V8: Perfil = Perfil { nome: "sparc-v8", largura: 320, altura: 240, grade: 128, vista_m: 800.0, passo_m: 8.0, triangulos: 8_000, memoria_mb: 64, nucleos: 1, alvo_ms: 125.0 };
const ULTRASPARC: Perfil = Perfil { nome: "ultrasparc", largura: 512, altura: 320, grade: 192, vista_m: 1400.0, passo_m: 6.0, triangulos: 30_000, memoria_mb: 128, nucleos: 2, alvo_ms: 80.0 };
const EQUILIBRADO: Perfil = Perfil { nome: "equilibrado", largura: 800, altura: 450, grade: 256, vista_m: 2200.0, passo_m: 5.0, triangulos: 80_000, memoria_mb: 256, nucleos: 4, alvo_ms: 50.0 };
const THINKPAD_P: Perfil = Perfil { nome: "thinkpad-p", largura: 1280, altura: 720, grade: 512, vista_m: 4500.0, passo_m: 4.0, triangulos: 300_000, memoria_mb: 1024, nucleos: 8, alvo_ms: 33.0 };

fn perfil_nome(nome: &str) -> Option<Perfil> {
    match nome.to_ascii_lowercase().as_str() {
        "eeepc701" | "eeepc" | "701" | "minimo" => Some(EEEPC701),
        "sparc-v8" | "sparcv8" | "sparc-v" => Some(SPARC_V8),
        "ultrasparc" | "sparc64" | "sparcv9" => Some(ULTRASPARC),
        "equilibrado" | "medio" => Some(EQUILIBRADO),
        "thinkpad-p" | "thinkpad" | "alto" | "maximo" => Some(THINKPAD_P),
        _ => None,
    }
}

fn memoria_mb() -> usize {
    // Linux e o caminho comum do EeePC e do ThinkPad. Sem /proc,
    // a arquitetura decide e o usuario pode forcar o perfil.
    if let Ok(texto) = std::fs::read_to_string("/proc/meminfo") {
        for linha in texto.lines() {
            if let Some(v) = linha.strip_prefix("MemTotal:") {
                if let Some(kb) = v.split_whitespace().next().and_then(|x| x.parse::<usize>().ok()) {
                    return kb / 1024;
                }
            }
        }
    }
    0
}

fn perfil_auto() -> Perfil {
    let arch = env::consts::ARCH;
    let mem = memoria_mb();
    let nucleos = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    if arch == "sparc" { return SPARC_V8; }
    if arch == "sparc64" { return ULTRASPARC; }
    if arch == "x86" || (mem > 0 && mem <= 768) { return EEEPC701; }
    if mem > 0 && mem <= 2048 { return ULTRASPARC; }
    if nucleos >= 8 && (mem == 0 || mem >= 8192) { return THINKPAD_P; }
    EQUILIBRADO
}

#[derive(Clone)]
struct Mundo {
    grade_origem: usize,
    n: usize,
    mundo_m: f32,
    mar_m: f32,
    altura: Vec<f32>,
    rio: Vec<f32>,
    cor: Vec<[u8; 3]>,
    mascara: Vec<u8>,
}

impl Mundo {
    fn celula(&self) -> f32 { self.mundo_m / (self.n as f32 - 1.0).max(1.0) }
    fn amostra(&self, x: f32, z: f32) -> Option<(f32, [u8; 3], f32)> {
        let c = self.celula();
        let fx = x / c;
        let fz = z / c;
        if fx < 0.0 || fz < 0.0 || fx > (self.n - 1) as f32 || fz > (self.n - 1) as f32 { return None; }
        let i0 = fx.floor() as usize;
        let j0 = fz.floor() as usize;
        let i1 = (i0 + 1).min(self.n - 1);
        let j1 = (j0 + 1).min(self.n - 1);
        let tx = fx - i0 as f32;
        let tz = fz - j0 as f32;
        let idx = |i: usize, j: usize| j * self.n + i;
        if self.mascara[idx(i0, j0)] == 0 && self.mascara[idx(i1, j1)] == 0 { return None; }
        let bil = |v: &dyn Fn(usize) -> f32| {
            let a = v(idx(i0, j0)) * (1.0 - tx) + v(idx(i1, j0)) * tx;
            let b = v(idx(i0, j1)) * (1.0 - tx) + v(idx(i1, j1)) * tx;
            a * (1.0 - tz) + b * tz
        };
        let h = bil(&|k| self.altura[k]);
        let rio = bil(&|k| self.rio[k]);
        let mut cor = [0u8; 3];
        for canal in 0..3 {
            cor[canal] = bil(&|k| self.cor[k][canal] as f32).round().clamp(0.0, 255.0) as u8;
        }
        Some((h, cor, rio))
    }
    fn altura_em(&self, x: f32, z: f32) -> f32 {
        self.amostra(x, z).map(|a| a.0).unwrap_or(self.mar_m)
    }
}

fn u32le(b: &[u8]) -> u32 { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }
fn u64le(b: &[u8]) -> u64 { let mut a = [0u8; 8]; a.copy_from_slice(&b[0..8]); u64::from_le_bytes(a) }

fn ler_em(f: &mut File, pos: u64, buf: &mut [u8]) -> Result<(), String> {
    f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
    f.read_exact(buf).map_err(|e| e.to_string())
}

/// Amostra a grade por seek. Um mundo 8100 vira no maximo a grade
/// do perfil, 128 no EeePC e 512 no ThinkPad P. Campos water,
/// temp e humid nao entram: agua apresentada nasce de altura, rio
/// e nivel do mar, sem usar o gabarito water do Enki.
fn carregar_amostrado(caminho: &Path, grade_max: usize) -> Result<Mundo, String> {
    let mut f = File::open(caminho).map_err(|e| format!("abrir {}: {e}", caminho.display()))?;
    let mut cab = [0u8; 36];
    ler_em(&mut f, 0, &mut cab)?;
    if &cab[0..8] != b"TMNKWRLD" { return Err("assinatura TMNKWRLD invalida".into()); }
    if u32le(&cab[8..12]) != 2 { return Err("formato de mundo nao suportado".into()); }
    let n64 = u64le(&cab[20..28]);
    if !(2..=65535).contains(&n64) { return Err(format!("grade invalida {n64}")); }
    let origem = n64 as usize;
    let mundo_m = f32::from_bits(u32le(&cab[28..32]));
    let mar_m = f32::from_bits(u32le(&cab[32..36]));
    let nn = origem.checked_mul(origem).ok_or("grade grande demais")?;
    let esperado = 36u64 + (nn as u64) * 24;
    let tamanho = f.metadata().map_err(|e| e.to_string())?.len();
    if tamanho != esperado { return Err(format!("tamanho {tamanho} nao confere com grade {origem}, esperado {esperado}")); }
    let n = origem.min(grade_max.max(16));
    let base_altura = 36u64;
    let base_rio = base_altura + (nn as u64) * 8;
    let base_cor = base_altura + (nn as u64) * 20;
    let base_mascara = base_cor + (nn as u64) * 3;
    let mut altura = vec![0f32; n * n];
    let mut rio = vec![0f32; n * n];
    let mut cor = vec![[0u8; 3]; n * n];
    let mut mascara = vec![0u8; n * n];
    let mut b4 = [0u8; 4];
    for j in 0..n {
        let jo = if n == 1 { 0 } else { j * (origem - 1) / (n - 1) };
        for i in 0..n {
            let io = if n == 1 { 0 } else { i * (origem - 1) / (n - 1) };
            let k = jo * origem + io;
            let d = j * n + i;
            ler_em(&mut f, base_altura + (k as u64) * 4, &mut b4)?;
            altura[d] = f32::from_bits(u32le(&b4));
            ler_em(&mut f, base_rio + (k as u64) * 4, &mut b4)?;
            rio[d] = f32::from_bits(u32le(&b4));
            ler_em(&mut f, base_cor + (k as u64) * 3, &mut cor[d])?;
            ler_em(&mut f, base_mascara + k as u64, &mut mascara[d..d + 1])?;
        }
    }
    Ok(Mundo { grade_origem: origem, n, mundo_m, mar_m, altura, rio, cor, mascara })
}

fn fixture(grade: usize) -> Mundo {
    let n = grade.clamp(32, 512);
    let mundo_m = 3000.0;
    let mar_m = 0.0;
    let mut altura = vec![0f32; n * n];
    let mut rio = vec![0f32; n * n];
    let mut cor = vec![[0u8; 3]; n * n];
    let mut mascara = vec![1u8; n * n];
    for j in 0..n {
        for i in 0..n {
            let x = i as f32 / (n - 1) as f32;
            let z = j as f32 / (n - 1) as f32;
            let dx = x - 0.5;
            let dz = z - 0.5;
            let raio = (dx * dx + dz * dz).sqrt();
            let k = j * n + i;
            let rio_x = 0.5 + 0.12 * (z * 9.0).sin();
            let dist_rio = (x - rio_x).abs();
            altura[k] = 90.0 * (-raio * 3.0).exp() + 18.0 * (x * 17.0).sin() * (z * 13.0).cos() - 55.0 * raio;
            if dist_rio < 0.025 { altura[k] -= 8.0; rio[k] = 1.0; }
            if raio > 0.48 { mascara[k] = 0; }
            cor[k] = if altura[k] < 2.0 { [194, 178, 128] } else if altura[k] > 55.0 { [130, 128, 124] } else { [54, 142, 62] };
        }
    }
    Mundo { grade_origem: n, n, mundo_m, mar_m, altura, rio, cor, mascara }
}

#[derive(Clone, Copy)]
struct Tri { v: [[f32; 3]; 3], cor: [u8; 3] }

fn carregar_obj(caminho: &Path, limite: usize) -> Result<Vec<Tri>, String> {
    let texto = std::fs::read_to_string(caminho).map_err(|e| format!("ler {}: {e}", caminho.display()))?;
    let mut verts: Vec<[f32; 3]> = Vec::new();
    let mut tris = Vec::new();
    let mut cor = [176u8, 150, 112];
    for linha in texto.lines() {
        let p: Vec<&str> = linha.split_whitespace().collect();
        if p.len() >= 4 && p[0] == "v" {
            if let (Ok(x), Ok(y), Ok(z)) = (p[1].parse(), p[2].parse(), p[3].parse()) {
                verts.push([x, y, z]);
            }
        } else if p.len() >= 2 && p[0] == "usemtl" {
            cor = match p[1] {
                "pedra" | "rocha" => [128, 124, 118],
                "madeira" | "tronco" => [116, 78, 48],
                "telha" | "barro" => [154, 82, 58],
                "agua" => [38, 110, 190],
                "folha" | "copa" => [42, 128, 58],
                _ => [190, 166, 124],
            };
        } else if p.len() >= 4 && p[0] == "f" && tris.len() < limite {
            let idx: Vec<usize> = p[1..].iter().filter_map(|s| {
                s.split('/').next()?.parse::<usize>().ok().map(|v| v.saturating_sub(1))
            }).collect();
            if idx.len() >= 3 && idx.iter().all(|&i| i < verts.len()) {
                for t in 1..idx.len() - 1 {
                    if tris.len() >= limite { break; }
                    tris.push(Tri { v: [verts[idx[0]], verts[idx[t]], verts[idx[t + 1]]], cor });
                }
            }
        }
        if tris.len() >= limite && verts.len() > limite * 2 { break; }
    }
    Ok(tris)
}

struct Quadro {
    largura: usize,
    altura: usize,
    rgb: Vec<u8>,
    profundidade: Vec<f32>,
}

impl Quadro {
    fn novo(largura: usize, altura: usize, hora: f32) -> Self {
        let mut rgb = vec![0u8; largura * altura * 3];
        let dia = ((hora - 6.0) / 12.0 * std::f32::consts::PI).sin().clamp(0.0, 1.0);
        for y in 0..altura {
            let t = y as f32 / altura.max(1) as f32;
            let r = (70.0 + 90.0 * dia) * (1.0 - t * 0.45);
            let g = (120.0 + 90.0 * dia) * (1.0 - t * 0.35);
            let b = 190.0 + 55.0 * dia;
            for x in 0..largura {
                let k = (y * largura + x) * 3;
                rgb[k] = r as u8; rgb[k + 1] = g as u8; rgb[k + 2] = b.min(255.0) as u8;
            }
        }
        Self { largura, altura, rgb, profundidade: vec![f32::INFINITY; largura * altura] }
    }
    fn pixel(&mut self, x: i32, y: i32, cor: [u8; 3], dist: f32) {
        if x < 0 || y < 0 || x >= self.largura as i32 || y >= self.altura as i32 { return; }
        let k = y as usize * self.largura + x as usize;
        if dist < self.profundidade[k] {
            self.profundidade[k] = dist;
            self.rgb[k * 3..k * 3 + 3].copy_from_slice(&cor);
        }
    }
}

#[derive(Clone, Copy)]
struct Camera { x: f32, z: f32, olho: f32, rumo: f32, inclinacao: f32 }

fn sombrear(cor: [u8; 3], luz: f32, dist: f32, vista: f32) -> [u8; 3] {
    let nevoa = (dist / vista).clamp(0.0, 1.0).powf(1.6) * 0.72;
    let ceu = [150.0, 190.0, 235.0];
    let mut out = [0u8; 3];
    for i in 0..3 {
        let v = cor[i] as f32 * luz.clamp(0.25, 1.25);
        out[i] = (v * (1.0 - nevoa) + ceu[i] * nevoa).clamp(0.0, 255.0) as u8;
    }
    out
}

fn hash2(i: i32, j: i32, sal: u32) -> u32 {
    let mut h = (i as u32).wrapping_mul(0x9e3779b1) ^ (j as u32).wrapping_mul(0x85ebca6b) ^ sal;
    h ^= h >> 15; h = h.wrapping_mul(0x2c1b3c6d); h ^= h >> 12; h
}

/// Voxel-space por coluna com passo crescente: custo limitado por
/// largura vezes amostras, sem malha do mundo inteiro. Cidade entra
/// depois como triangulos no mesmo z-buffer.
fn renderizar(mundo: &Mundo, tris: &[Tri], perfil: Perfil, cam: Camera, hora: f32, escala: f32) -> Quadro {
    let largura = ((perfil.largura as f32 * escala) as usize).clamp(160, perfil.largura);
    let altura = ((perfil.altura as f32 * escala) as usize).clamp(100, perfil.altura);
    let mut q = Quadro::novo(largura, altura, hora);
    let fov = 1.15f32;
    let horizonte = altura as f32 * (0.42 + cam.inclinacao * 0.35);
    let focal = altura as f32 * 0.9;
    let sol = ((hora - 6.0) / 12.0 * std::f32::consts::PI).sin().clamp(0.08, 1.0);
    for px in 0..largura {
        let t = px as f32 / (largura - 1).max(1) as f32 - 0.5;
        let ang = cam.rumo + t * fov;
        let dx = ang.sin();
        let dz = ang.cos();
        let mut topo = altura as i32;
        let mut dist = perfil.passo_m;
        while dist < perfil.vista_m {
            let x = cam.x + dx * dist;
            let z = cam.z + dz * dist;
            if let Some((h, cor_base, rio)) = mundo.amostra(x, z) {
                let agua = h < mundo.mar_m || rio > 0.35;
                let superficie = if agua { mundo.mar_m.max(h + rio * 0.4) } else { h };
                let y = (horizonte - (superficie - cam.olho) / dist * focal) as i32;
                if y < topo {
                    let cor = if agua { [28, 112, 196] } else { cor_base };
                    let luz = 0.55 + 0.65 * sol;
                    let pintada = sombrear(cor, luz, dist, perfil.vista_m);
                    for yy in y.max(0)..topo.min(altura as i32) {
                        q.pixel(px as i32, yy, pintada, dist);
                    }
                    topo = y;
                    if topo <= 0 { break; }
                }
            }
            dist += perfil.passo_m * (1.0 + dist / 350.0);
        }
    }
    // Vegetacao deterministica por celula amostrada. Nao inventa
    // scatter do Enki: e detalhe CPU quando nao ha props no pacote.
    let celula = mundo.celula().max(8.0);
    let raio = (perfil.vista_m / celula) as i32;
    let ci = (cam.x / celula) as i32;
    let cj = (cam.z / celula) as i32;
    let salto = if perfil.grade <= 128 { 2 } else { 1 };
    for j in (cj - raio)..=(cj + raio) {
        for i in (ci - raio)..=(ci + raio) {
            if (i + j) % salto != 0 { continue; }
            let hsh = hash2(i, j, 0x51ab);
            if hsh % 100 >= 12 { continue; }
            let x = (i as f32 + ((hsh >> 8) % 100) as f32 / 100.0) * celula;
            let z = (j as f32 + ((hsh >> 16) % 100) as f32 / 100.0) * celula;
            let Some((h, _, rio)) = mundo.amostra(x, z) else { continue };
            if h <= mundo.mar_m + 0.5 || rio > 0.2 { continue; }
            projetar_ponto(&mut q, cam, [x, h + 7.0, z], [34, 118, 52], perfil, horizonte, focal, 3);
        }
    }
    for tri in tris {
        rasterizar(&mut q, cam, *tri, perfil, horizonte, focal, sol);
    }
    q
}

fn projetar(cam: Camera, p: [f32; 3], largura: usize, horizonte: f32, focal: f32) -> Option<(f32, f32, f32)> {
    let dx = p[0] - cam.x;
    let dz = p[2] - cam.z;
    let frente = dx * cam.rumo.sin() + dz * cam.rumo.cos();
    if frente < 1.0 { return None; }
    let lado = dx * cam.rumo.cos() - dz * cam.rumo.sin();
    let x = largura as f32 * 0.5 + lado / frente * focal;
    let y = horizonte - (p[1] - cam.olho) / frente * focal;
    Some((x, y, frente))
}

fn projetar_ponto(q: &mut Quadro, cam: Camera, p: [f32; 3], cor: [u8; 3], perfil: Perfil, horizonte: f32, focal: f32, raio: i32) {
    if let Some((x, y, d)) = projetar(cam, p, q.largura, horizonte, focal) {
        if d > perfil.vista_m { return; }
        let r = (raio as f32 * 80.0 / d).clamp(1.0, 5.0) as i32;
        let c = sombrear(cor, 0.9, d, perfil.vista_m);
        for yy in -r..=r { for xx in -r..=r { q.pixel(x as i32 + xx, y as i32 + yy, c, d); } }
    }
}

fn rasterizar(q: &mut Quadro, cam: Camera, tri: Tri, perfil: Perfil, horizonte: f32, focal: f32, sol: f32) {
    let Some(a) = projetar(cam, tri.v[0], q.largura, horizonte, focal) else { return };
    let Some(b) = projetar(cam, tri.v[1], q.largura, horizonte, focal) else { return };
    let Some(c) = projetar(cam, tri.v[2], q.largura, horizonte, focal) else { return };
    let dist = (a.2 + b.2 + c.2) / 3.0;
    if dist > perfil.vista_m { return; }
    let minx = a.0.min(b.0).min(c.0).floor() as i32;
    let maxx = a.0.max(b.0).max(c.0).ceil() as i32;
    let miny = a.1.min(b.1).min(c.1).floor() as i32;
    let maxy = a.1.max(b.1).max(c.1).ceil() as i32;
    if maxx < 0 || maxy < 0 || minx >= q.largura as i32 || miny >= q.altura as i32 { return; }
    // Limite duro de area evita triangulo gigante travar CPU fraca.
    if (maxx - minx).saturating_mul(maxy - miny) > (q.largura * q.altura) as i32 { return; }
    let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    if area.abs() < 0.001 { return; }
    let cor = sombrear(tri.cor, 0.55 + 0.65 * sol, dist, perfil.vista_m);
    for y in miny.max(0)..=maxy.min(q.altura as i32 - 1) {
        for x in minx.max(0)..=maxx.min(q.largura as i32 - 1) {
            let w0 = ((b.0 - x as f32) * (c.1 - y as f32) - (b.1 - y as f32) * (c.0 - x as f32)) / area;
            let w1 = ((c.0 - x as f32) * (a.1 - y as f32) - (c.1 - y as f32) * (a.0 - x as f32)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let d = 1.0 / (w0 / a.2 + w1 / b.2 + w2 / c.2).max(0.0001);
                q.pixel(x, y, cor, d);
            }
        }
    }
}

fn crc32(dados: &[u8]) -> u32 {
    let mut crc = 0xffffffffu32;
    for &b in dados {
        crc ^= b as u32;
        for _ in 0..8 { crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb88320 } else { crc >> 1 }; }
    }
    !crc
}
fn adler32(dados: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in dados { a = (a + x as u32) % 65521; b = (b + a) % 65521; }
    (b << 16) | a
}
fn chunk_png(out: &mut Vec<u8>, nome: &[u8; 4], dados: &[u8]) {
    out.extend_from_slice(&(dados.len() as u32).to_be_bytes());
    out.extend_from_slice(nome);
    out.extend_from_slice(dados);
    let mut crc_dados = nome.to_vec();
    crc_dados.extend_from_slice(dados);
    out.extend_from_slice(&crc32(&crc_dados).to_be_bytes());
}
fn gravar_png(q: &Quadro, caminho: &Path) -> Result<(), String> {
    let mut bruto = Vec::with_capacity((q.largura * 3 + 1) * q.altura);
    for y in 0..q.altura {
        bruto.push(0);
        bruto.extend_from_slice(&q.rgb[y * q.largura * 3..(y + 1) * q.largura * 3]);
    }
    // zlib com blocos stored: sem biblioteca, valido em qualquer CPU.
    let mut zlib = vec![0x78, 0x01];
    for (idx, bloco) in bruto.chunks(65535).enumerate() {
        let ultimo = (idx + 1) * 65535 >= bruto.len();
        zlib.push(if ultimo { 1 } else { 0 });
        zlib.extend_from_slice(&(bloco.len() as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(bloco.len() as u16)).to_le_bytes());
        zlib.extend_from_slice(bloco);
    }
    zlib.extend_from_slice(&adler32(&bruto).to_be_bytes());
    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(q.largura as u32).to_be_bytes());
    ihdr.extend_from_slice(&(q.altura as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk_png(&mut png, b"IHDR", &ihdr);
    chunk_png(&mut png, b"IDAT", &zlib);
    chunk_png(&mut png, b"IEND", &[]);
    std::fs::write(caminho, png).map_err(|e| e.to_string())
}
fn gravar_ppm(q: &Quadro, caminho: &Path) -> Result<(), String> {
    let mut f = File::create(caminho).map_err(|e| e.to_string())?;
    write!(f, "P6\n{} {}\n255\n", q.largura, q.altura).map_err(|e| e.to_string())?;
    f.write_all(&q.rgb).map_err(|e| e.to_string())
}

fn checksum(q: &Quadro) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &b in &q.rgb { h ^= b as u64; h = h.wrapping_mul(0x100000001b3); }
    h
}

struct Opcoes {
    comando: String,
    bin: Option<PathBuf>,
    cidade: Option<PathBuf>,
    saida: PathBuf,
    perfil: Perfil,
    hora: f32,
    x: Option<f32>,
    z: Option<f32>,
    rumo: f32,
    quadros: usize,
}

fn analisar(args: &[String]) -> Result<Opcoes, String> {
    let comando = args.first().cloned().unwrap_or_else(|| "ajuda".into());
    let mut op = Opcoes { comando, bin: None, cidade: None, saida: PathBuf::from("cpu.png"), perfil: perfil_auto(), hora: 10.5, x: None, z: None, rumo: 0.0, quadros: 0 };
    let mut i = 1;
    while i < args.len() {
        let valor = |i: &mut usize| { *i += 1; args.get(*i).cloned().ok_or_else(|| "faltou valor".to_string()) };
        match args[i].as_str() {
            "--bin" | "--world-file" => op.bin = Some(PathBuf::from(valor(&mut i)?)),
            "--cidade" | "--marduk" => op.cidade = Some(PathBuf::from(valor(&mut i)?)),
            "--out" => op.saida = PathBuf::from(valor(&mut i)?),
            "--perfil" => { let v = valor(&mut i)?; op.perfil = if v == "auto" { perfil_auto() } else { perfil_nome(&v).ok_or_else(|| format!("perfil desconhecido {v}"))? }; }
            "--hora" => op.hora = valor(&mut i)?.parse().map_err(|_| "hora invalida")?,
            "--x" => op.x = Some(valor(&mut i)?.parse().map_err(|_| "x invalido")?),
            "--z" => op.z = Some(valor(&mut i)?.parse().map_err(|_| "z invalido")?),
            "--rumo" => op.rumo = valor(&mut i)?.parse::<f32>().map_err(|_| "rumo invalido")?.to_radians(),
            "--quadros" => op.quadros = valor(&mut i)?.parse().map_err(|_| "quadros invalido")?,
            "--largura" => op.perfil.largura = valor(&mut i)?.parse::<usize>().map_err(|_| "largura invalida")?.clamp(160, 3840),
            "--altura" => op.perfil.altura = valor(&mut i)?.parse::<usize>().map_err(|_| "altura invalida")?.clamp(100, 2160),
            outro => return Err(format!("opcao desconhecida {outro}")),
        }
        i += 1;
    }
    Ok(op)
}

fn preparar(op: &Opcoes) -> Result<(Mundo, Vec<Tri>, Camera), String> {
    let mundo = match &op.bin {
        Some(p) => carregar_amostrado(p, op.perfil.grade)?,
        None => fixture(op.perfil.grade),
    };
    let tris = match &op.cidade {
        Some(p) => {
            let obj = if p.is_dir() { p.join("cidade-lod1.obj") } else { p.clone() };
            let obj = if obj.exists() { obj } else { p.join("cidade.obj") };
            carregar_obj(&obj, op.perfil.triangulos)?
        }
        None => Vec::new(),
    };
    // Sem posicao pedida, nasce em terra seca perto do centro,
    // nunca sobre rio ou mar da fixture e do mundo real.
    let (padrao_x, padrao_z) = {
        let mut melhor = (mundo.mundo_m * 0.5, mundo.mundo_m * 0.32);
        let mut nota = f32::NEG_INFINITY;
        for j in 0..mundo.n {
            for i in 0..mundo.n {
                let k = j * mundo.n + i;
                if mundo.mascara[k] == 0 || mundo.altura[k] <= mundo.mar_m + 2.0 || mundo.rio[k] > 0.2 { continue; }
                let x = i as f32 * mundo.celula();
                let z = j as f32 * mundo.celula();
                let dist_centro = ((x - mundo.mundo_m * 0.5).powi(2) + (z - mundo.mundo_m * 0.35).powi(2)).sqrt();
                let n = mundo.altura[k] - dist_centro / mundo.mundo_m * 80.0;
                if n > nota { nota = n; melhor = (x, z); }
            }
        }
        melhor
    };
    let x = op.x.unwrap_or(padrao_x);
    let z = op.z.unwrap_or(padrao_z);
    let olho = mundo.altura_em(x, z).max(mundo.mar_m) + 18.0;
    Ok((mundo, tris, Camera { x, z, olho, rumo: op.rumo, inclinacao: 0.0 }))
}

fn jogar(op: &Opcoes) -> Result<(), String> {
    let (mundo, tris, mut cam) = preparar(op)?;
    // Terminal cru via stty quando existe. Sem tty, roda quadros
    // contados e sai, que e o caminho de smoke e de SPARC serial.
    let tty = atty_stdin();
    let _guard = if tty { TerminalCru::ativar() } else { None };
    let mut escala = 1.0f32;
    let mut quadro = 0usize;
    loop {
        let t = Instant::now();
        let q = renderizar(&mundo, &tris, op.perfil, cam, op.hora, escala);
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        if ms > op.perfil.alvo_ms && escala > 0.45 { escala *= 0.85; }
        if ms < op.perfil.alvo_ms * 0.55 && escala < 1.0 { escala = (escala * 1.08).min(1.0); }
        if tty { desenhar_terminal(&q, ms, escala, cam)?; } else {
            println!("quadro {} {}x{} {:.1} ms escala {:.2} checksum {:016x}", quadro, q.largura, q.altura, ms, escala, checksum(&q));
        }
        quadro += 1;
        if op.quadros > 0 && quadro >= op.quadros { break; }
        if !tty && op.quadros == 0 { break; }
        if op.quadros > 0 { continue; }
        let mut b = [0u8; 1];
        if io::stdin().read(&mut b).map_err(|e| e.to_string())? == 0 { break; }
        let passo = 18.0;
        match b[0] {
            b'q' | 27 => break,
            b'w' | b'W' => { cam.x += cam.rumo.sin() * passo; cam.z += cam.rumo.cos() * passo; }
            b's' | b'S' => { cam.x -= cam.rumo.sin() * passo; cam.z -= cam.rumo.cos() * passo; }
            b'a' | b'A' => cam.rumo -= 0.12,
            b'd' | b'D' => cam.rumo += 0.12,
            b'r' | b'R' => cam.olho += 4.0,
            b'f' | b'F' => cam.olho -= 4.0,
            _ => {}
        }
        cam.x = cam.x.clamp(0.0, mundo.mundo_m);
        cam.z = cam.z.clamp(0.0, mundo.mundo_m);
        let minimo = mundo.altura_em(cam.x, cam.z).max(mundo.mar_m) + 2.0;
        if cam.olho < minimo { cam.olho = minimo; }
    }
    Ok(())
}

fn atty_stdin() -> bool {
    // Sem libc: stty -g so responde em terminal de verdade.
    std::process::Command::new("stty").arg("-g").stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .status().map(|s| s.success()).unwrap_or(false)
}
struct TerminalCru(String);
impl TerminalCru {
    fn ativar() -> Option<Self> {
        let saida = std::process::Command::new("stty").arg("-g").output().ok()?;
        let estado = String::from_utf8_lossy(&saida.stdout).trim().to_string();
        let _ = std::process::Command::new("stty").args(["-echo", "-icanon", "min", "1", "time", "0"]).status();
        print!("\x1b[?25l");
        Some(Self(estado))
    }
}
impl Drop for TerminalCru {
    fn drop(&mut self) {
        print!("\x1b[?25h\x1b[0m\n");
        let _ = std::process::Command::new("stty").arg(&self.0).status();
    }
}
fn desenhar_terminal(q: &Quadro, ms: f32, escala: f32, cam: Camera) -> Result<(), String> {
    let mut out = String::with_capacity(q.largura * q.altura / 2);
    out.push_str("\x1b[H");
    for y in (0..q.altura - 1).step_by(2) {
        for x in 0..q.largura {
            let a = (y * q.largura + x) * 3;
            let b = ((y + 1) * q.largura + x) * 3;
            out.push_str(&format!("\x1b[38;2;{};{};{}m\x1b[48;2;{};{};{}m\u{2580}",
                q.rgb[a], q.rgb[a + 1], q.rgb[a + 2], q.rgb[b], q.rgb[b + 1], q.rgb[b + 2]));
        }
        out.push_str("\x1b[0m\n");
    }
    out.push_str(&format!("WASD move e gira, R/F altura, Q sai | {:.1} ms escala {:.2} x {:.0} z {:.0} olho {:.0}\n", ms, escala, cam.x, cam.z, cam.olho));
    print!("{out}");
    io::stdout().flush().map_err(|e| e.to_string())
}

fn executar(op: &Opcoes) -> Result<(), String> {
    match op.comando.as_str() {
        "perfil" => {
            let p = op.perfil;
            println!("perfil {} arch {} os {} memoria {} MiB nucleos {} quadro {}x{} grade {} vista {:.0} m triangulos {} teto {} MiB alvo {:.0} ms",
                p.nome, env::consts::ARCH, env::consts::OS, memoria_mb(),
                std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
                p.largura, p.altura, p.grade, p.vista_m, p.triangulos, p.memoria_mb, p.alvo_ms);
            Ok(())
        }
        "shot" | "foto" => {
            let (mundo, tris, cam) = preparar(op)?;
            let t = Instant::now();
            let q = renderizar(&mundo, &tris, op.perfil, cam, op.hora, 1.0);
            let ms = t.elapsed().as_secs_f32() * 1000.0;
            if op.saida.extension().and_then(|e| e.to_str()) == Some("ppm") { gravar_ppm(&q, &op.saida)?; }
            else { gravar_png(&q, &op.saida)?; }
            println!("cpu-only perfil {} mundo grade {} amostrado {} triangulos {} quadro {}x{} {:.1} ms checksum {:016x} -> {}",
                op.perfil.nome, mundo.grade_origem, mundo.n, tris.len(), q.largura, q.altura, ms, checksum(&q), op.saida.display());
            Ok(())
        }
        "jogar" | "jogar-cpu" => jogar(op),
        "smoke" => {
            for perfil in [EEEPC701, SPARC_V8, ULTRASPARC, EQUILIBRADO, THINKPAD_P] {
                let mundo = fixture(perfil.grade);
                let cam = Camera { x: 1500.0, z: 960.0, olho: mundo.altura_em(1500.0, 960.0) + 18.0, rumo: 0.0, inclinacao: 0.0 };
                let t = Instant::now();
                let q = renderizar(&mundo, &[], perfil, cam, 10.5, 1.0);
                let cores = q.rgb.chunks(3).filter(|c| c[2] > c[0]).count();
                if cores == 0 || checksum(&q) == 0 { return Err(format!("smoke vazio no perfil {}", perfil.nome)); }
                println!("smoke {} {}x{} grade {} {:.1} ms checksum {:016x}", perfil.nome, q.largura, q.altura, perfil.grade, t.elapsed().as_secs_f32() * 1000.0, checksum(&q));
            }
            println!("smoke cpu-only: 5 perfis, tudo passou");
            Ok(())
        }
        _ => {
            println!("uso: eet-cpu <shot|jogar|smoke|perfil> [--bin mundo.bin] [--cidade pasta|cidade.obj] [--perfil auto|eeepc701|sparc-v8|ultrasparc|equilibrado|thinkpad-p] [--out foto.png|foto.ppm] [--hora H] [--x M] [--z M] [--rumo graus] [--quadros N]");
            Ok(())
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let resultado = analisar(&args).and_then(|op| executar(&op));
    if let Err(e) = resultado {
        eprintln!("erro: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn perfis_cobrem_extremos() {
        assert_eq!(perfil_nome("eeepc701").unwrap().grade, 128);
        assert_eq!(perfil_nome("ultrasparc").unwrap().nome, "ultrasparc");
        assert!(perfil_nome("thinkpad-p").unwrap().largura > perfil_nome("eeepc701").unwrap().largura);
    }
    #[test]
    fn endian_explicito() {
        assert_eq!(u32le(&[1, 0, 0, 0]), 1);
        assert_eq!(u64le(&[0, 0, 0, 0, 0, 0, 0, 1]), 1u64 << 56);
    }
    #[test]
    fn fixture_renderiza() {
        let mundo = fixture(128);
        let cam = Camera { x: 1500.0, z: 960.0, olho: 80.0, rumo: 0.0, inclinacao: 0.0 };
        let q = renderizar(&mundo, &[], EEEPC701, cam, 10.5, 1.0);
        assert_eq!(q.rgb.len(), 400 * 240 * 3);
        assert_ne!(checksum(&q), 0);
    }
}
