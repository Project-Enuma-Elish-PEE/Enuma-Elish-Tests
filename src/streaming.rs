//! Streaming de mundo grande do EET: grade 8100 sem OOM.
//!
//! Mundo no padrao da Haruna tem `.bin` de 1500 MiB, 12 km por 12 km,
//! grade 8100, 65,61 milhoes de celulas. O caminho antigo lia o
//! arquivo inteiro, clonava os campos para o `World` dela, rodava o
//! scatter do mundo inteiro e gerava textura n por n: varias copias
//! de 1,5 GiB e OOM kill no processo dela. Aqui nao:
//!
//! - abertura le so o cabecalho de 36 bytes e confere o tamanho do
//!   arquivo contra a grade, sem ler campo nenhum;
//! - regiao sai por leitura posicionada, linha a linha de cada
//!   campo, so os bytes da regiao pedida;
//! - chunk de textura da Ishtar e scatter do Enki rodam por area,
//!   com halo pequeno, nunca pelo mundo inteiro;
//! - cache de chunks com teto de bytes configuravel e despejo LRU,
//!   fila de pedidos com limite e deduplicacao;
//! - progresso em linhas `PROGRESS` com memoria RSS e cache, no
//!   mesmo formato que a interface Java ja le.
//!
//! Responsabilidades nao mudam: Enki gera mundo e espalhamento,
//! Ishtar so mostra, agua so da Ishtar e campo `water` so gabarito
//! de teste. O scatter por area usa o `scatter` real dela sobre a
//! subgrade da area: as posicoes sao locais a area e o ruido de
//! moita dela enxerga coordenada local, entao o resultado nao e bit
//! a bit o scatter do mundo inteiro. E o preco declarado de nao
//! carregar 65 milhoes de celulas, e a proposta para a Haruna e
//! scatter com origem de mundo no Enki.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[cfg(unix)]
use std::os::unix::fs::FileExt;

use enki::terrain::scatter::{species_kind, species_name, Kind};
use enki::terrain::{Params, World};
use ishtar::{
    Astronomia, CamposEnki, GeneroNuvem, MarcaArvore, Pedido, TempoAtmosferico, Textura, Tipo,
};

use crate::{sol_da_hora, Mundo, Servidor};

const ASSINATURA: &[u8; 8] = b"TMNKWRLD";
const FORMATO: u32 = 2;
const CABECALHO: u64 = 36;

/// Grade acima da qual render, shot3d e jogar3d entram em streaming
/// sozinhos. 2048 ao quadrado sao 4,19 milhoes de celulas, cerca de
/// 100 MiB de campos por copia: acima disso a copia inteira nao vale.
pub const GRADE_STREAMING: usize = 2048;

/// Cabecalho de um `.bin` do Enki, lido sem tocar nos campos.
#[derive(Clone, Copy, Debug)]
pub struct Cabecalho {
    pub n: usize,
    pub mundo_m: f32,
    pub mar_m: f32,
    pub chave: u64,
    pub bytes_arquivo: u64,
}

impl Cabecalho {
    pub fn celula_m(&self) -> f32 {
        self.mundo_m / (self.n as f32 - 1.0)
    }
    pub fn celulas(&self) -> u64 {
        self.n as u64 * self.n as u64
    }
}

/// Memoria residente atual e pico do processo, em MiB, de
/// `/proc/self/status`. Fora do Linux devolve zero declarado.
pub fn memoria_mib() -> (f64, f64) {
    let Ok(texto) = std::fs::read_to_string("/proc/self/status") else {
        return (0.0, 0.0);
    };
    let mut rss = 0.0;
    let mut pico = 0.0;
    for linha in texto.lines() {
        if let Some(v) = linha.strip_prefix("VmRSS:") {
            rss = v.trim().trim_end_matches(" kB").trim().parse::<f64>().unwrap_or(0.0) / 1024.0;
        }
        if let Some(v) = linha.strip_prefix("VmHWM:") {
            pico = v.trim().trim_end_matches(" kB").trim().parse::<f64>().unwrap_or(0.0) / 1024.0;
        }
    }
    (rss, pico)
}

/// Linha de progresso no formato do Enki, com memoria e cache: a
/// interface Java ja transforma em barra, e a etapa carrega os MiB.
pub fn progresso(fracao: f64, etapa: &str, cache_mib: f64) {
    let (rss, pico) = memoria_mib();
    println!(
        "PROGRESS {:.3} {} memoria {:.0} MiB pico {:.0} MiB cache {:.1} MiB",
        fracao.clamp(0.0, 1.0),
        etapa,
        rss,
        pico,
        cache_mib
    );
    let _ = std::io::stdout().flush();
}

/// Mundo aberto por streaming: arquivo e cabecalho, nenhum campo.
pub struct MundoStream {
    arquivo: File,
    pub caminho: PathBuf,
    pub cab: Cabecalho,
}

fn ler_exato(arquivo: &File, buf: &mut [u8], pos: u64) -> Result<(), String> {
    #[cfg(unix)]
    {
        arquivo
            .read_exact_at(buf, pos)
            .map_err(|e| format!("leitura posicionada em {pos}: {e}"))
    }
    #[cfg(not(unix))]
    {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = arquivo
            .try_clone()
            .map_err(|e| format!("clone do arquivo: {e}"))?;
        f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        f.read_exact(buf).map_err(|e| format!("leitura em {pos}: {e}"))
    }
}

impl MundoStream {
    /// Abre conferindo assinatura, formato, grade e tamanho exato,
    /// igual ao leitor inteiro, mas lendo so 36 bytes.
    pub fn abrir(caminho: &Path) -> Result<MundoStream, String> {
        let arquivo = File::open(caminho)
            .map_err(|e| format!("nao consegui abrir {}: {e}", caminho.display()))?;
        let bytes_arquivo = arquivo.metadata().map_err(|e| e.to_string())?.len();
        if bytes_arquivo < CABECALHO {
            return Err("arquivo menor que o cabecalho".to_string());
        }
        let mut cab_bytes = [0u8; 36];
        ler_exato(&arquivo, &mut cab_bytes, 0)?;
        if &cab_bytes[0..8] != ASSINATURA {
            return Err("nao e um mundo do Enki (assinatura invalida)".to_string());
        }
        let u32_em = |o: usize| u32::from_le_bytes(cab_bytes[o..o + 4].try_into().unwrap());
        let formato = u32_em(8);
        if formato != FORMATO {
            return Err(format!("formato {formato} nao suportado (esperado {FORMATO})"));
        }
        let chave = u64::from_le_bytes(cab_bytes[12..20].try_into().unwrap());
        let n = u64::from_le_bytes(cab_bytes[20..28].try_into().unwrap()) as usize;
        if !(2..=65_535).contains(&n) {
            return Err(format!("grade invalida no cabecalho: {n}"));
        }
        let nn = (n as u64).checked_mul(n as u64).ok_or("grade grande demais")?;
        let esperado = CABECALHO + nn * 24;
        if bytes_arquivo != esperado {
            return Err(format!(
                "tamanho do arquivo nao confere com a grade {n}x{n} (truncado ou de outra versao)"
            ));
        }
        Ok(MundoStream {
            arquivo,
            caminho: caminho.to_path_buf(),
            cab: Cabecalho {
                n,
                mundo_m: f32::from_bits(u32_em(28)),
                mar_m: f32::from_bits(u32_em(32)),
                chave,
                bytes_arquivo,
            },
        })
    }

    fn offset_campo(&self, campo: usize) -> u64 {
        CABECALHO + campo as u64 * 4 * self.cab.celulas()
    }

    /// Uma linha de um campo f32, so o trecho [i0, i0+largura).
    fn linha_f32(&self, campo: usize, j: usize, i0: usize, largura: usize) -> Result<Vec<f32>, String> {
        let pos = self.offset_campo(campo) + (j as u64 * self.cab.n as u64 + i0 as u64) * 4;
        let mut bruto = vec![0u8; largura * 4];
        ler_exato(&self.arquivo, &mut bruto, pos)?;
        Ok(bruto
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect())
    }

    /// Regiao quadrada com origem (i0, j0) e lado em celulas, com
    /// coordenadas presas na borda do mundo. Le so os bytes dela.
    pub fn ler_regiao(&self, i0: i64, j0: i64, lado: usize) -> Result<Regiao, String> {
        let n = self.cab.n as i64;
        let mut campos: [Vec<f32>; 5] = Default::default();
        for campo in 0..5 {
            campos[campo] = Vec::with_capacity(lado * lado);
        }
        let mut color = Vec::with_capacity(lado * lado);
        let mut mask = Vec::with_capacity(lado * lado);
        let offset_cor = CABECALHO + 20 * self.cab.celulas();
        let offset_mascara = CABECALHO + 23 * self.cab.celulas();
        for dj in 0..lado {
            let j = (j0 + dj as i64).clamp(0, n - 1) as usize;
            // trecho continuo da linha quando a regiao nao cruza a borda
            let dentro = i0 >= 0 && i0 + lado as i64 <= n;
            for campo in 0..5 {
                if dentro {
                    campos[campo].extend(self.linha_f32(campo, j, i0 as usize, lado)?);
                } else {
                    let linha = self.linha_f32(campo, j, 0, self.cab.n)?;
                    for di in 0..lado {
                        let i = (i0 + di as i64).clamp(0, n - 1) as usize;
                        campos[campo].push(linha[i]);
                    }
                }
            }
            if dentro {
                let mut bruto = vec![0u8; lado * 3];
                ler_exato(
                    &self.arquivo,
                    &mut bruto,
                    offset_cor + (j as u64 * self.cab.n as u64 + i0 as u64) * 3,
                )?;
                for c in bruto.chunks_exact(3) {
                    color.push([c[0], c[1], c[2]]);
                }
                let mut m = vec![0u8; lado];
                ler_exato(
                    &self.arquivo,
                    &mut m,
                    offset_mascara + j as u64 * self.cab.n as u64 + i0 as u64,
                )?;
                mask.extend(m);
            } else {
                let mut bruto = vec![0u8; self.cab.n * 3];
                ler_exato(&self.arquivo, &mut bruto, offset_cor + j as u64 * self.cab.n as u64 * 3)?;
                let mut m = vec![0u8; self.cab.n];
                ler_exato(&self.arquivo, &mut m, offset_mascara + j as u64 * self.cab.n as u64)?;
                for di in 0..lado {
                    let i = (i0 + di as i64).clamp(0, n - 1) as usize;
                    color.push([bruto[i * 3], bruto[i * 3 + 1], bruto[i * 3 + 2]]);
                    mask.push(m[i]);
                }
            }
        }
        let [height, water, river, temp, humid] = campos;
        Ok(Regiao {
            i0,
            j0,
            lado,
            height,
            water,
            river,
            temp,
            humid,
            color,
            mask,
        })
    }

    /// Amostra do mundo inteiro em grade menor, lendo linha fonte a
    /// linha fonte: visao geral sem carregar o mundo. Devolve um
    /// `Mundo` comum do tamanho da amostra.
    pub fn ler_amostra(&self, lado_saida: usize) -> Result<Mundo, String> {
        let n = self.cab.n;
        let lado = lado_saida.min(n).max(2);
        let mut campos: [Vec<f32>; 5] = Default::default();
        for campo in 0..5 {
            campos[campo] = Vec::with_capacity(lado * lado);
        }
        let mut color = Vec::with_capacity(lado * lado);
        let mut mask = Vec::with_capacity(lado * lado);
        let offset_cor = CABECALHO + 20 * self.cab.celulas();
        let offset_mascara = CABECALHO + 23 * self.cab.celulas();
        for dj in 0..lado {
            let j = dj * (n - 1) / (lado - 1);
            for campo in 0..5 {
                let linha = self.linha_f32(campo, j, 0, n)?;
                for di in 0..lado {
                    campos[campo].push(linha[di * (n - 1) / (lado - 1)]);
                }
            }
            let mut bruto = vec![0u8; n * 3];
            ler_exato(&self.arquivo, &mut bruto, offset_cor + j as u64 * n as u64 * 3)?;
            let mut m = vec![0u8; n];
            ler_exato(&self.arquivo, &mut m, offset_mascara + j as u64 * n as u64)?;
            for di in 0..lado {
                let i = di * (n - 1) / (lado - 1);
                color.push([bruto[i * 3], bruto[i * 3 + 1], bruto[i * 3 + 2]]);
                mask.push(m[i]);
            }
            if dj % 128 == 0 {
                progresso(dj as f64 / lado as f64 * 0.3, "amostra do mundo grande", 0.0);
            }
        }
        let [height, water, river, temp, humid] = campos;
        Ok(Mundo {
            n: lado,
            mundo_m: self.cab.mundo_m,
            origem_x_m: 0.0,
            origem_z_m: 0.0,
            mundo_total_m: self.cab.mundo_m,
            grade_total: self.cab.n,
            mar_m: self.cab.mar_m,
            chave: self.cab.chave,
            height,
            water,
            river,
            temp,
            humid,
            color,
            mask,
        })
    }

    /// Regiao como `Mundo` comum, para o caminho 3D e o servidor
    /// trabalharem so sobre a janela pedida.
    pub fn extrair_mundo(&self, centro_i: i64, centro_j: i64, lado: usize) -> Result<Mundo, String> {
        let r = self.ler_regiao(centro_i - lado as i64 / 2, centro_j - lado as i64 / 2, lado)?;
        Ok(Mundo {
            n: lado,
            mundo_m: self.cab.celula_m() * (lado as f32 - 1.0),
            origem_x_m: r.i0 as f32 * self.cab.celula_m(),
            origem_z_m: r.j0 as f32 * self.cab.celula_m(),
            mundo_total_m: self.cab.mundo_m,
            grade_total: self.cab.n,
            mar_m: self.cab.mar_m,
            chave: self.cab.chave,
            height: r.height,
            water: r.water,
            river: r.river,
            temp: r.temp,
            humid: r.humid,
            color: r.color,
            mask: r.mask,
        })
    }
}

/// Campos de uma regiao quadrada, o chunk do streaming.
pub struct Regiao {
    pub i0: i64,
    pub j0: i64,
    pub lado: usize,
    pub height: Vec<f32>,
    /// Gabarito de teste, nunca entrada da agua da Ishtar.
    pub water: Vec<f32>,
    pub river: Vec<f32>,
    pub temp: Vec<f32>,
    pub humid: Vec<f32>,
    pub color: Vec<[u8; 3]>,
    pub mask: Vec<u8>,
}

impl Regiao {
    pub fn bytes(&self) -> usize {
        self.lado * self.lado * 24
    }
    fn campos(&self, mundo_m: f64, mar_m: f64) -> CamposEnki<'_> {
        CamposEnki {
            n: self.lado,
            mundo_m,
            mar_m,
            height: &self.height,
            river: &self.river,
            temp: &self.temp,
            humid: &self.humid,
            mask: &self.mask,
        }
    }
}

/// Cache de chunks com teto de bytes e despejo LRU. Chunk maior que
/// o teto nao entra: e usado e solto, sem estourar o teto.
pub struct CacheChunks {
    teto_bytes: usize,
    mapa: HashMap<(i64, i64, usize), Arc<Regiao>>,
    ordem: VecDeque<(i64, i64, usize)>,
    pub bytes: usize,
    pub acertos: u64,
    pub faltas: u64,
    pub despejos: u64,
}

impl CacheChunks {
    pub fn novo(teto_bytes: usize) -> CacheChunks {
        CacheChunks {
            teto_bytes,
            mapa: HashMap::new(),
            ordem: VecDeque::new(),
            bytes: 0,
            acertos: 0,
            faltas: 0,
            despejos: 0,
        }
    }

    pub fn mib(&self) -> f64 {
        self.bytes as f64 / 1048576.0
    }

    pub fn obter(
        &mut self,
        stream: &MundoStream,
        i0: i64,
        j0: i64,
        lado: usize,
    ) -> Result<Arc<Regiao>, String> {
        let chave = (i0, j0, lado);
        if let Some(r) = self.mapa.get(&chave) {
            self.acertos += 1;
            let r = Arc::clone(r);
            self.ordem.retain(|k| *k != chave);
            self.ordem.push_back(chave);
            return Ok(r);
        }
        self.faltas += 1;
        let regiao = Arc::new(stream.ler_regiao(i0, j0, lado)?);
        let tamanho = regiao.bytes();
        if tamanho <= self.teto_bytes {
            while self.bytes + tamanho > self.teto_bytes {
                let Some(velha) = self.ordem.pop_front() else { break };
                if let Some(r) = self.mapa.remove(&velha) {
                    self.bytes -= r.bytes();
                    self.despejos += 1;
                }
            }
            self.bytes += tamanho;
            self.mapa.insert(chave, Arc::clone(&regiao));
            self.ordem.push_back(chave);
        }
        Ok(regiao)
    }
}

/// Fila de pedidos de chunk com limite: pedido repetido coalesce,
/// fila cheia devolve erro limpo em vez de crescer sem teto.
pub struct FilaChunks {
    limite: usize,
    fila: VecDeque<(i64, i64, usize)>,
}

impl FilaChunks {
    pub fn nova(limite: usize) -> FilaChunks {
        FilaChunks {
            limite: limite.max(1),
            fila: VecDeque::new(),
        }
    }
    pub fn enfileirar(&mut self, pedido: (i64, i64, usize)) -> Result<bool, String> {
        if self.fila.contains(&pedido) {
            return Ok(false);
        }
        if self.fila.len() >= self.limite {
            return Err(format!(
                "fila de chunks cheia no limite {}: espere processar antes de pedir mais",
                self.limite
            ));
        }
        self.fila.push_back(pedido);
        Ok(true)
    }
    pub fn proximo(&mut self) -> Option<(i64, i64, usize)> {
        self.fila.pop_front()
    }
    pub fn pendentes(&self) -> usize {
        self.fila.len()
    }
}

/// Opcoes do render de regiao em streaming.
#[derive(Clone, Debug)]
pub struct OpcoesStream {
    pub centro_i: i64,
    pub centro_j: i64,
    pub lado: usize,
    pub chunk: usize,
    pub cache_bytes: usize,
    pub fila_limite: usize,
    pub semente: i64,
    pub hora: f32,
    pub genero_nuvem: GeneroNuvem,
    pub tempo_atm: Option<TempoAtmosferico>,
    /// Astronomia do ceu: sol principal da efemeride ilumina a
    /// regiao e o pedido de agua leva a efemeride inteira.
    pub astronomia: Option<Astronomia>,
    pub saida: PathBuf,
}

impl Default for OpcoesStream {
    fn default() -> Self {
        OpcoesStream {
            centro_i: -1,
            centro_j: -1,
            lado: 1024,
            chunk: 512,
            cache_bytes: 256 * 1024 * 1024,
            fila_limite: 8,
            semente: 7,
            hora: 10.5,
            genero_nuvem: GeneroNuvem::Cumulus,
            tempo_atm: None,
            astronomia: None,
            saida: PathBuf::from("amostras-stream"),
        }
    }
}

/// Scatter real dela sobre a area do chunk com halo, filtrado para o
/// miolo. Devolve marcas de arvore em celula local do chunk e a
/// contagem de props e arvores da area.
fn scatter_area(
    stream: &MundoStream,
    cache: &mut CacheChunks,
    i0: i64,
    j0: i64,
    lado: usize,
    semente: i64,
) -> Result<(Vec<MarcaArvore>, usize, usize), String> {
    const HALO: i64 = 64;
    let lado_halo = lado + (HALO as usize) * 2;
    let r = cache.obter(stream, i0 - HALO, j0 - HALO, lado_halo)?;
    let celula = stream.cab.celula_m();
    let mundo = World {
        n: lado_halo,
        world: celula * (lado_halo as f32 - 1.0),
        sea: stream.cab.mar_m,
        height: r.height.clone(),
        water: r.water.clone(),
        river: r.river.clone(),
        temp: r.temp.clone(),
        humid: r.humid.clone(),
        color: r.color.clone(),
        mask: r.mask.clone(),
    };
    let params = Params {
        seed: semente as u32,
        n: lado_halo,
        world: mundo.world,
        sea: stream.cab.mar_m,
        ..Params::default()
    };
    let props = enki::terrain::scatter::scatter(&mundo, &params);
    let mut marcas = Vec::new();
    let mut arvores = 0usize;
    for q in &props {
        let i = (q.x / celula).round() as i64 - HALO;
        let j = (q.z / celula).round() as i64 - HALO;
        if i < 0 || j < 0 || i >= lado as i64 || j >= lado as i64 {
            continue;
        }
        if species_kind(q.species) == Kind::Tree {
            arvores += 1;
            marcas.push(MarcaArvore {
                i: i as usize,
                j: j as usize,
                especie: species_name(q.species),
                escala: q.scale,
            });
        }
    }
    Ok((marcas, props.len(), arvores))
}

/// Render de regiao em streaming: chunk a chunk pela fila, textura
/// da Ishtar por chunk, scatter por area, cache com teto. Saida:
/// `composto-regiao.png` e `tipo-regiao.png` do lado pedido.
pub fn render_regiao(stream: &MundoStream, op: &OpcoesStream) -> Result<Vec<PathBuf>, String> {
    let inicio = Instant::now();
    let centro_i = if op.centro_i < 0 { stream.cab.n as i64 / 2 } else { op.centro_i };
    let centro_j = if op.centro_j < 0 { stream.cab.n as i64 / 2 } else { op.centro_j };
    let lado = op.lado.max(16);
    let chunk = op.chunk.clamp(64, 1024).min(lado);
    let i_ini = centro_i - lado as i64 / 2;
    let j_ini = centro_j - lado as i64 / 2;
    // Todos os sois da efemeride somando, sol da hora no caminho
    // antigo: sombra por sol tambem na regiao em streaming.
    let sois: Vec<crate::SolAtual> = match &op.astronomia {
        Some(astro) => {
            let estado = ishtar::definir_astronomia(astro)?;
            println!(
                "astronomia na regiao: {} sois {} luas somando sombra e luz",
                estado.sois.len(),
                estado.luas.len()
            );
            estado
                .sois
                .iter()
                .map(|sol| crate::SolAtual {
                    elevacao_rad: sol.elevacao_rad as f32,
                    azimute_rad: sol.azimute_rad as f32,
                    intensidade_relativa: (sol.intensidade / 20.0) as f32,
                    cor: [sol.cor[0] as f32, sol.cor[1] as f32, sol.cor[2] as f32],
                    direcao: sol.direcao,
                })
                .collect()
        }
        None => {
            let (elev, azim) = sol_da_hora(op.hora);
            vec![crate::SolAtual {
                elevacao_rad: elev,
                azimute_rad: azim,
                intensidade_relativa: 1.0,
                cor: [1.0, 1.0, 1.0],
                direcao: [0.0, 1.0, 0.0],
            }]
        }
    };
    let (elev, azim) = (sois[0].elevacao_rad, sois[0].azimute_rad);
    let celula = stream.cab.celula_m() as f64;

    let mut cache = CacheChunks::novo(op.cache_bytes);
    let mut fila = FilaChunks::nova(op.fila_limite);
    let mut pedidos: Vec<(i64, i64, usize, usize, usize)> = Vec::new();
    let mut y = 0usize;
    while y < lado {
        let h = chunk.min(lado - y);
        let mut x = 0usize;
        while x < lado {
            let w = chunk.min(lado - x);
            pedidos.push((i_ini + x as i64, j_ini + y as i64, chunk, x, y));
            let _ = (w, h);
            x += chunk;
        }
        y += chunk;
    }
    let total = pedidos.len();
    let mut composto = vec![0u8; lado * lado * 4];
    let mut tipo_rgba = vec![0u8; lado * lado * 4];
    let mut props_total = 0usize;
    let mut arvores_total = 0usize;
    let mut feitos = 0usize;
    let mut proximo_pedido = 0usize;

    while feitos < total {
        while proximo_pedido < total {
            let p = pedidos[proximo_pedido];
            match fila.enfileirar((p.0, p.1, p.2)) {
                Ok(_) => proximo_pedido += 1,
                Err(_) => break,
            }
        }
        let Some((i0, j0, lado_chunk)) = fila.proximo() else {
            return Err("fila de chunks vazia com pedido pendente".to_string());
        };
        let (_, _, _, x, y) = pedidos[feitos];
        let regiao = cache.obter(stream, i0, j0, lado_chunk)?;
        let mundo_m = celula * (lado_chunk as f64 - 1.0);
        let campos = regiao.campos(mundo_m, stream.cab.mar_m as f64);
        let tex_tipo = ishtar::gerar_campos(&campos, false, elev, azim)?;
        let sombras: Vec<Vec<f32>> = sois
            .iter()
            .map(|sol| ishtar::sombra_solar(&campos, sol.elevacao_rad, sol.azimute_rad))
            .collect::<Result<_, _>>()?;
        let iluminacoes: Vec<ishtar::SolIluminacao> =
            sois.iter().map(|sol| sol.iluminacao()).collect();
        let tex_luz = ishtar::gerar_campos_sois(&campos, &iluminacoes, &sombras)?;
        let vis_combinada =
            crate::combinar_sombras(&sois, &sombras, lado_chunk * lado_chunk);
        let superficie = ishtar::superficie_agua(&campos)?;
        let mut pedido_agua = Pedido::novo(Tipo::Agua, op.semente, lado_chunk as u32, lado_chunk as u32);
        pedido_agua.sol_elev = elev;
        pedido_agua.sol_azim = azim;
        pedido_agua.astronomia = op.astronomia;
        pedido_agua.tempo = op.hora;
        let agua = ishtar::gerar(pedido_agua)?;
        let mut base = tex_luz;
        for k in 0..lado_chunk * lado_chunk {
            if regiao.mask[k] == 1 && superficie.profundidade[k] > 0.05 {
                let profundidade = superficie.profundidade[k].clamp(0.0, 60.0) / 60.0;
                let peso = 0.55 + profundidade * 0.45;
                let vk = vis_combinada.get(k).copied().unwrap_or(1.0).clamp(0.0, 1.0);
                let fator_agua = 0.35 + 0.65 * vk;
                for canal in 0..3 {
                    let a = agua.rgba[k * 4 + canal] as f32 * fator_agua;
                    let b = base.rgba[k * 4 + canal] as f32;
                    base.rgba[k * 4 + canal] = (a * peso + b * (1.0 - peso)).min(255.0) as u8;
                }
            }
        }
        let (marcas, props_area, arvores_area) =
            scatter_area(stream, &mut cache, i0, j0, lado_chunk, op.semente)?;
        props_total += props_area;
        arvores_total += arvores_area;
        let com_arvores = ishtar::desenhar_arvores(base, &marcas, false);
        let w = chunk.min(lado - x);
        let h = chunk.min(lado - y);
        for dj in 0..h {
            for di in 0..w {
                let origem = (dj * lado_chunk + di) * 4;
                let destino = ((y + dj) * lado + (x + di)) * 4;
                composto[destino..destino + 4]
                    .copy_from_slice(&com_arvores.rgba[origem..origem + 4]);
                tipo_rgba[destino..destino + 4]
                    .copy_from_slice(&tex_tipo.rgba[origem..origem + 4]);
            }
        }
        feitos += 1;
        progresso(
            feitos as f64 / total as f64,
            &format!("chunk {feitos}/{total} da regiao"),
            cache.mib(),
        );
    }

    std::fs::create_dir_all(&op.saida).map_err(|e| e.to_string())?;
    let mut caminhos = Vec::new();
    for (nome, rgba) in [("composto-regiao", composto), ("tipo-regiao", tipo_rgba)] {
        let textura = Textura {
            pedido: Pedido::novo(Tipo::Classificacao, op.semente, lado as u32, lado as u32),
            rgba,
            tempo_geracao: inicio.elapsed(),
        };
        let caminho = op.saida.join(format!("{nome}.png"));
        ishtar::escrever_png(&textura, &caminho).map_err(|e| e.to_string())?;
        caminhos.push(caminho);
    }
    let (rss, pico) = memoria_mib();
    println!(
        "stream regiao {}x{} em torno de ({}, {}) do mundo grade {}: {} chunks de {}, props das areas {}, arvores {}, cache {:.1} MiB de {:.0} MiB de teto, acertos {}, faltas {}, despejos {}, memoria {:.0} MiB pico {:.0} MiB, {:.1} ms",
        lado,
        lado,
        centro_i,
        centro_j,
        stream.cab.n,
        total,
        chunk,
        props_total,
        arvores_total,
        cache.mib(),
        op.cache_bytes as f64 / 1048576.0,
        cache.acertos,
        cache.faltas,
        cache.despejos,
        rss,
        pico,
        inicio.elapsed().as_secs_f64() * 1000.0
    );
    Ok(caminhos)
}

/// Render das seis camadas em visao geral amostrada, para mundo
/// grande na interface: amostra limitada, servidor comum sobre ela,
/// progresso e memoria nas linhas. Nao carrega o mundo inteiro.
pub fn render_visao_geral(
    stream: &MundoStream,
    semente: i64,
    hora: f32,
    genero: GeneroNuvem,
    tempo_atm: Option<TempoAtmosferico>,
    astronomia: Option<Astronomia>,
    saida: &Path,
) -> Result<(), String> {
    progresso(0.02, "abrindo mundo grande por streaming", 0.0);
    let amostra = stream.ler_amostra(1024)?;
    progresso(0.35, "amostra lida, scatter e camadas sobre a amostra", 0.0);
    let mut servidor = Servidor::novo(amostra, semente, hora);
    servidor.genero_nuvem = genero;
    servidor.tempo_atm = tempo_atm;
    servidor.astronomia = astronomia;
    println!(
        "visao geral amostrada 1024x1024 do mundo grade {}: props do scatter real sobre a amostra {}, arvores {}",
        stream.cab.n,
        servidor.props.len(),
        servidor.total_arvores()
    );
    std::fs::create_dir_all(saida).map_err(|e| e.to_string())?;
    let camadas = crate::Camada::todas();
    for (indice, camada) in camadas.iter().enumerate() {
        let textura = servidor.camada(*camada)?;
        let caminho = saida.join(format!("{}.png", camada.nome()));
        ishtar::escrever_png(&textura, &caminho).map_err(|e| e.to_string())?;
        let pacote = servidor.pacote(*camada)?;
        println!(
            "{} {}x{} pacote {} bytes -> {}",
            camada.nome(),
            textura.pedido.largura,
            textura.pedido.altura,
            pacote.len(),
            caminho.display()
        );
        progresso(
            0.35 + 0.65 * (indice + 1) as f64 / camadas.len() as f64,
            &format!("camada {}", camada.nome()),
            0.0,
        );
    }
    Ok(())
}

/// Fixture grande sintetica gravada em streaming, linha a linha, no
/// formato real: serve para medir grade 8100 sem o arquivo de
/// Mateus e sem montar 65 milhoes de celulas na RAM. Declarada
/// sintetica, nao e saida do Enki. Relevo analitico suave com disco,
/// lago, rio e clima, barato por celula.
pub fn fixture_stream(caminho: &Path, n: usize, semente: i64) -> Result<u64, String> {
    if !(2..=65_535).contains(&n) {
        return Err(format!("grade invalida: {n}"));
    }
    let arquivo = File::create(caminho)
        .map_err(|e| format!("nao consegui criar {}: {e}", caminho.display()))?;
    let mut out = BufWriter::with_capacity(8 * 1024 * 1024, arquivo);
    let mundo_m = 12_000.0f32;
    out.write_all(ASSINATURA).map_err(|e| e.to_string())?;
    out.write_all(&FORMATO.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&(semente as u64).to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&(n as u64).to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&mundo_m.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&0.0f32.to_le_bytes()).map_err(|e| e.to_string())?;

    // grade grossa de ruido para relevo sem custo por oitava e celula
    const G: usize = 257;
    let mut grosso = vec![0f64; G * G];
    for j in 0..G {
        for i in 0..G {
            grosso[j * G + i] = crate::hash01_publico(semente, i as i64, j as i64);
        }
    }
    let ruido = |u: f64, v: f64| -> f64 {
        let x = (u * (G - 1) as f64).clamp(0.0, (G - 1) as f64);
        let y = (v * (G - 1) as f64).clamp(0.0, (G - 1) as f64);
        let (i0, j0) = (x.floor() as usize, y.floor() as usize);
        let (i1, j1) = ((i0 + 1).min(G - 1), (j0 + 1).min(G - 1));
        let (fx, fy) = (x - i0 as f64, y - j0 as f64);
        let suave = |t: f64| t * t * (3.0 - 2.0 * t);
        let (a, b) = (suave(fx), suave(fy));
        let v00 = grosso[j0 * G + i0];
        let v10 = grosso[j0 * G + i1];
        let v01 = grosso[j1 * G + i0];
        let v11 = grosso[j1 * G + i1];
        v00 + (v10 - v00) * a + (v01 - v00) * b + (v00 - v10 - v01 + v11) * a * b
    };
    let celula = |i: usize, j: usize| -> (f32, f32, f32, f32, f32, [u8; 3], u8) {
        let u = i as f64 / (n - 1) as f64;
        let v = j as f64 / (n - 1) as f64;
        let (dx, dy) = (u - 0.5, v - 0.5);
        let raio = (dx * dx + dy * dy).sqrt() * 2.0;
        let mask = if raio <= 0.98 { 1 } else { 0 };
        let relevo = ruido(u, v) * 0.65 + ruido(u * 3.0 % 1.0, v * 3.0 % 1.0) * 0.35;
        let queda = (1.0 - raio * raio).max(0.0);
        let mut h = (relevo - 0.30) * 1700.0 * queda - 100.0 * raio;
        // lago fechado a noroeste do centro, depressao suave
        let dl = ((u - 0.38).powi(2) + (v - 0.42).powi(2)).sqrt();
        if dl < 0.09 {
            h = h.min(-18.0 + dl * 220.0);
        }
        let centro_rio = 0.5 + 0.10 * (v * 9.0).sin();
        let dist_rio = (u - centro_rio).abs();
        let river = if h > 0.0 && dist_rio < 0.004 {
            (1.0 - dist_rio / 0.004) as f32
        } else {
            0.0
        };
        let water = if h < 0.0 {
            0.0
        } else if river > 0.3 {
            h as f32 - 1.0
        } else {
            h as f32
        };
        let temp = (0.80 - (h.max(0.0) / 2000.0) * 0.55 - v * 0.15).clamp(0.0, 1.0) as f32;
        let humid = (0.35 + queda * 0.4 + river as f64 * 0.25).clamp(0.0, 1.0) as f32;
        let cor = if h < 0.0 {
            [24, 62, 110]
        } else if river > 0.3 {
            [42, 96, 150]
        } else if h > 1300.0 {
            [235, 238, 242]
        } else if h < 25.0 {
            [214, 196, 140]
        } else {
            [80, (70.0 + humid * 90.0) as u8, 52]
        };
        (h as f32, water, river, temp, humid, cor, mask)
    };

    // campo a campo, linha a linha: memoria de uma linha so
    for campo in 0..5 {
        let mut linha = Vec::with_capacity(n * 4);
        for j in 0..n {
            linha.clear();
            for i in 0..n {
                let c = celula(i, j);
                let valor = [c.0, c.1, c.2, c.3, c.4][campo];
                linha.extend_from_slice(&valor.to_le_bytes());
            }
            out.write_all(&linha).map_err(|e| e.to_string())?;
            if j % 1024 == 0 {
                progresso(
                    (campo as f64 + j as f64 / n as f64) / 7.0,
                    &format!("fixture grande campo {campo}"),
                    0.0,
                );
            }
        }
    }
    let mut linha = Vec::with_capacity(n * 3);
    for j in 0..n {
        linha.clear();
        for i in 0..n {
            linha.extend_from_slice(&celula(i, j).5);
        }
        out.write_all(&linha).map_err(|e| e.to_string())?;
    }
    progresso(6.0 / 7.0, "fixture grande cor", 0.0);
    let mut linha = vec![0u8; n];
    for j in 0..n {
        for i in 0..n {
            linha[i] = celula(i, j).6;
        }
        out.write_all(&linha).map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())?;
    progresso(1.0, "fixture grande pronta", 0.0);
    Ok(CABECALHO + (n as u64) * (n as u64) * 24)
}
