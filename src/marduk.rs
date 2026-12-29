//! Cidade do Marduk Open Structures Generator dentro do EET.
//!
//! O Marduk gera a cidade fora daqui e entrega OBJ, MTL, binario e
//! manifesto na pasta `saida/`. O EET so le e mostra: leitor OBJ e
//! MTL validado, manifesto conferido contra a malha, preparo de
//! vertices agrupados
//! por material e escolha de LOD por distancia. Nenhuma geometria
//! nova nasce aqui e o Enki nao e tocado: a cidade entra no 3D em
//! passe proprio do EET, igual a agua e as arvores da Ishtar.
//!
//! Dois modos de coordenada, declarados no manifesto. Cidade
//! generica, sem `--bin` no gerador, vem em coordenadas locais
//! com centro perto da origem e o EET transpoe para o spawn.
//! Cidade gerada com `--bin` para um mundo especifico vem em
//! coordenadas do mundo Enki, x e z em metros de 0 ate o lado do
//! mundo e y absoluto, ja assentada no terreno real: o manifesto
//! declara `coordenadas` igual a `mundo_enki`, centro, cota base
//! e a identidade do mundo, e o EET entra com deslocamento zero,
//! conferindo centro e identidade contra o mundo carregado.
//!
//! Material do MTL vira textura procedural existente da Ishtar por
//! nome, com a cor Kd do MTL como tinta: parede e pedra, tijolo e
//! telhado e terra, madeira e tronco, areia e areia, grama e
//! grama, folha e folha, azul e ouro e pedra com tinta forte e
//! brilho. Nome desconhecido cai em pedra com a tinta dele,
//! contado no resumo, nunca descartado em silencio.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Materiais da Ishtar usados pela cidade, ordem fixa da camada
/// no array de texturas do passe. A camada de cada material do
/// MTL sai daqui, nao de ordem de leitura do arquivo.
pub const MATERIAIS_ISHTAR: [ishtar::Material; 8] = [
    ishtar::Material::Pedra,
    ishtar::Material::Terra,
    ishtar::Material::Areia,
    ishtar::Material::Grama,
    ishtar::Material::Tronco,
    ishtar::Material::Folha,
    ishtar::Material::Rocha,
    ishtar::Material::Copa,
];

/// Escala em metros do tile de cada material acima, mesma ordem.
pub const ESCALA_MATERIAL_M: [f32; 8] = [6.0, 4.0, 8.0, 6.0, 3.0, 2.0, 5.0, 6.0];

/// Distancia da camera ao centro da cidade onde o LOD1 assume,
/// quando o pacote traz LOD1. Perto vale a malha cheia.
pub const DISTANCIA_LOD1_M: f32 = 700.0;

/// Mapeamento nome do MTL para material da Ishtar, brilho
/// especular e escala de UV em metros por repeticao. O segundo
/// valor e o nome conhecido ou nao, para o resumo contar.
pub fn material_ishtar(nome: &str) -> (ishtar::Material, f32, f32, bool) {
    let n = nome.to_ascii_lowercase();
    let (m, brilho, escala) = match n.as_str() {
        "parede" | "parede2" => (ishtar::Material::Pedra, 0.05, 0.22),
        "pedra" => (ishtar::Material::Rocha, 0.05, 0.18),
        "tijolo" => (ishtar::Material::Terra, 0.03, 0.35),
        "telhado" => (ishtar::Material::Terra, 0.08, 0.30),
        "tecido" => (ishtar::Material::Terra, 0.02, 0.25),
        "madeira" => (ishtar::Material::Tronco, 0.06, 0.30),
        "areia" => (ishtar::Material::Areia, 0.02, 0.10),
        "grama" => (ishtar::Material::Grama, 0.02, 0.16),
        "folha" => (ishtar::Material::Folha, 0.04, 0.40),
        "azul_lapis" => (ishtar::Material::Pedra, 0.35, 0.25),
        "ouro" => (ishtar::Material::Pedra, 0.90, 0.25),
        "vao_escuro" => (ishtar::Material::Rocha, 0.0, 0.20),
        "agua" => (ishtar::Material::Pedra, 0.85, 0.08),
        _ => return (ishtar::Material::Pedra, 0.05, 0.22, false),
    };
    (m, brilho, escala, true)
}

fn camada_de(material: ishtar::Material) -> usize {
    MATERIAIS_ISHTAR
        .iter()
        .position(|&m| m == material)
        .unwrap_or(0)
}

#[derive(Clone, Debug)]
pub struct MaterialCidade {
    pub nome: String,
    /// Cor difusa Kd do MTL, tinta sobre a textura da Ishtar.
    pub kd: [f32; 3],
    pub ishtar: ishtar::Material,
    /// Camada no array de texturas do passe da cidade.
    pub camada: usize,
    pub brilho: f32,
    pub escala_uv: f32,
    pub conhecido: bool,
    pub triangulos: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct TrianguloCidade {
    pub indices: [u32; 3],
    pub material: usize,
}

/// Malha de cidade lida e validada, em metros. Coordenadas
/// locais do Marduk, centro perto da origem, ou coordenadas do
/// mundo Enki quando o manifesto declara `mundo_enki`.
#[derive(Clone, Debug)]
pub struct Cidade {
    pub origem: PathBuf,
    pub vertices: Vec<[f32; 3]>,
    pub normais: Vec<[f32; 3]>,
    pub triangulos: Vec<TrianguloCidade>,
    pub materiais: Vec<MaterialCidade>,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub degenerados: usize,
    pub sem_normal: usize,
}

impl Cidade {
    pub fn centro_local(&self) -> [f32; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }

    pub fn tamanho(&self) -> [f32; 3] {
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }

    /// Transposicao para o mundo do Enki: centro da cidade no
    /// centro do mundo, base local y igual a zero assentada no
    /// chao do centro menos meio metro de afundamento, para a
    /// saia de terreno da cidade cruzar o terreno dele sem
    /// flutuar na borda. Devolve o deslocamento somado a cada
    /// vertice local.
    pub fn transposicao(&self, centro_mundo_xz: [f32; 2], chao_centro: f32) -> [f32; 3] {
        let c = self.centro_local();
        [
            centro_mundo_xz[0] - c[0],
            chao_centro - 0.5,
            centro_mundo_xz[1] - c[2],
        ]
    }

    /// Preparo para a GPU: vertices e indices agrupados por
    /// material, na ordem dos materiais, com o deslocamento ja
    /// aplicado. Layout de 12 floats por vertice, o do shader
    /// `cidade_marduk.wgsl`: posicao, normal, tinta Kd, camada
    /// da textura, escala de UV e brilho. Vertice repetido entre
    /// materiais continua repetido, igual ao OBJ; nada de solda
    /// nova aqui.
    pub fn preparo_gpu(&self, deslocamento: [f32; 3]) -> (Vec<f32>, Vec<u32>, Vec<(String, usize)>) {
        let mut por_material: Vec<Vec<TrianguloCidade>> =
            vec![Vec::new(); self.materiais.len()];
        for t in &self.triangulos {
            por_material[t.material].push(*t);
        }
        let mut vertices: Vec<f32> = Vec::with_capacity(self.triangulos.len() * 3 * 12);
        let mut indices: Vec<u32> = Vec::with_capacity(self.triangulos.len() * 3);
        let mut grupos: Vec<(String, usize)> = Vec::new();
        for (mi, tris) in por_material.iter().enumerate() {
            if tris.is_empty() {
                continue;
            }
            let mat = &self.materiais[mi];
            grupos.push((mat.nome.clone(), tris.len()));
            for t in tris {
                for &vi in &t.indices {
                    let p = self.vertices[vi as usize];
                    let n = self.normais[vi as usize];
                    indices.push((vertices.len() / 12) as u32);
                    vertices.extend_from_slice(&[
                        p[0] + deslocamento[0],
                        p[1] + deslocamento[1],
                        p[2] + deslocamento[2],
                        n[0],
                        n[1],
                        n[2],
                        mat.kd[0],
                        mat.kd[1],
                        mat.kd[2],
                        mat.camada as f32,
                        mat.escala_uv,
                        mat.brilho,
                    ]);
                }
            }
        }
        (vertices, indices, grupos)
    }
}

/// Manifesto do Marduk, campos que o EET confere. Leitura por
/// chave numerica, sem dependencia nova: o manifesto e pequeno e
/// o formato e do gerador, chave ausente vira None e a conferencia
/// correspondente nao roda, declarada no resumo.
#[derive(Clone, Debug, Default)]
pub struct Manifesto {
    pub semente: Option<i64>,
    pub objetos: Option<i64>,
    pub casas: Option<i64>,
    pub vertices: Option<i64>,
    pub triangulos: Option<i64>,
    pub triangulos_lod1: Option<i64>,
    pub maior_transposicao_m2: Option<f64>,
    pub conectados: Option<i64>,
    pub total_conectividade: Option<i64>,
    /// `mundo_enki` quando a cidade foi gerada com `--bin` para
    /// um mundo especifico e ja vem nas coordenadas dele, x e z
    /// em metros de 0 ate o lado do mundo e y absoluto. `local`
    /// ou ausente e a cidade generica de sempre.
    pub coordenadas: Option<String>,
    /// Centro da cidade no mundo, metros, modo `mundo_enki`.
    pub centro_mundo_x: Option<f64>,
    pub centro_mundo_z: Option<f64>,
    /// Cota base da cidade, y absoluto em metros.
    pub cota_base_m: Option<f64>,
    /// Arquivo do mundo para o qual a cidade foi gerada.
    pub mundo_arquivo: Option<String>,
    /// Chave u64 do cabecalho do `.bin` daquele mundo, lida
    /// exata do texto, sem passar por float.
    pub mundo_chave: Option<u64>,
    /// Grade e lado daquele mundo, e o nivel do mar dele.
    pub mundo_grade: Option<i64>,
    pub mundo_m: Option<f64>,
    pub mar_m: Option<f64>,
}

fn numero_manifesto(texto: &str, chave: &str) -> Option<f64> {
    let padrao = format!("\"{chave}\"");
    let inicio = texto.find(&padrao)? + padrao.len();
    let resto = texto[inicio..].trim_start().strip_prefix(':')?.trim_start();
    let fim = resto
        .find(|c: char| !(c.is_ascii_digit() || c == '-' || c == '.' || c == 'e' || c == 'E' || c == '+'))
        .unwrap_or(resto.len());
    resto[..fim].parse().ok()
}

/// Valor texto de uma chave do manifesto, com escapes simples
/// do JSON, para `coordenadas` e `mundo_arquivo`. Chave ausente
/// ou valor que nao e texto vira None.
fn texto_manifesto(texto: &str, chave: &str) -> Option<String> {
    let padrao = format!("\"{chave}\"");
    let inicio = texto.find(&padrao)? + padrao.len();
    let resto = texto[inicio..].trim_start().strip_prefix(':')?.trim_start();
    let mut chars = resto.strip_prefix('"')?.chars();
    let mut saida = String::new();
    loop {
        match chars.next()? {
            '"' => return Some(saida),
            '\\' => match chars.next()? {
                '"' => saida.push('"'),
                '\\' => saida.push('\\'),
                '/' => saida.push('/'),
                'n' => saida.push('\n'),
                'r' => saida.push('\r'),
                't' => saida.push('\t'),
                'b' => saida.push('\u{0008}'),
                'f' => saida.push('\u{000c}'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let codigo = u32::from_str_radix(&hex, 16).ok()?;
                    saida.push(char::from_u32(codigo)?);
                }
                outro => saida.push(outro),
            },
            c => saida.push(c),
        }
    }
}

/// Inteiro sem sinal exato de uma chave do manifesto, para a
/// chave u64 do mundo: float perderia os digitos finais e a
/// conferencia contra o mundo carregado viraria aproximacao.
/// O Marduk emite a chave como texto hexadecimal de 16 digitos,
/// seguro em JSON acima do i64, e manifesto antigo pode trazer
/// numero decimal: os dois formatos leem o mesmo u64. Texto
/// com prefixo `0x` tambem entra, pelo mesmo caminho hex.
pub(crate) fn u64_manifesto(texto: &str, chave: &str) -> Option<u64> {
    let padrao = format!("\"{chave}\"");
    let inicio = texto.find(&padrao)? + padrao.len();
    let resto = texto[inicio..].trim_start().strip_prefix(':')?.trim_start();
    if let Some(hex) = resto.strip_prefix('"') {
        let fim = hex.find('"')?;
        let hex = &hex[..fim];
        let hex = hex.strip_prefix("0x").or_else(|| hex.strip_prefix("0X")).unwrap_or(hex);
        if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        return u64::from_str_radix(hex, 16).ok();
    }
    let fim = resto
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(resto.len());
    if fim == 0 {
        return None;
    }
    resto[..fim].parse().ok()
}

pub fn ler_manifesto(caminho: &Path) -> Result<Manifesto, String> {
    let texto = std::fs::read_to_string(caminho)
        .map_err(|e| format!("manifesto {}: {e}", caminho.display()))?;
    let inteiro = |chave: &str| numero_manifesto(&texto, chave).map(|v| v as i64);
    Ok(Manifesto {
        semente: inteiro("semente"),
        objetos: inteiro("objetos"),
        casas: inteiro("casas"),
        vertices: inteiro("vertices"),
        triangulos: inteiro("triangulos"),
        triangulos_lod1: inteiro("triangulos_lod1"),
        maior_transposicao_m2: numero_manifesto(&texto, "maior_transposicao_m2"),
        conectados: inteiro("conectados"),
        total_conectividade: inteiro("total_conectividade"),
        coordenadas: texto_manifesto(&texto, "coordenadas"),
        centro_mundo_x: numero_manifesto(&texto, "centro_mundo_x"),
        centro_mundo_z: numero_manifesto(&texto, "centro_mundo_z"),
        cota_base_m: numero_manifesto(&texto, "cota_base_m"),
        mundo_arquivo: texto_manifesto(&texto, "mundo_arquivo"),
        mundo_chave: u64_manifesto(&texto, "mundo_chave"),
        mundo_grade: inteiro("mundo_grade"),
        mundo_m: numero_manifesto(&texto, "mundo_m"),
        mar_m: numero_manifesto(&texto, "mar_m"),
    })
}

/// Pacote da cidade: LOD0 sempre, LOD1 quando o gerador entregou
/// ao lado, manifesto quando existe. E o que o 3D guarda.
#[derive(Clone, Debug)]
pub struct PacoteCidade {
    pub lod0: Cidade,
    pub lod1: Option<Cidade>,
    pub manifesto: Option<Manifesto>,
    /// Conferencia do manifesto contra a malha, texto pronto
    /// para o console e para o smoke.
    pub conferencia: Vec<String>,
}

impl PacoteCidade {
    /// Cidade gerada com `--bin` para um mundo especifico, ja
    /// nas coordenadas dele e assentada no terreno real. So o
    /// manifesto declara isso; sem manifesto ou com `local`, a
    /// cidade e generica e vai para o spawn, como antes.
    pub fn coordenadas_mundo_enki(&self) -> bool {
        self.manifesto
            .as_ref()
            .and_then(|m| m.coordenadas.as_deref())
            == Some("mundo_enki")
    }

    /// Coordenadas declaradas no manifesto, quando declara.
    pub fn coordenadas_declaradas(&self) -> Option<&str> {
        self.manifesto
            .as_ref()
            .and_then(|m| m.coordenadas.as_deref())
    }

    /// Centro da cidade no mundo, metros: o do manifesto no
    /// modo `mundo_enki`, ou o centro da malha quando o
    /// manifesto nao traz centro.
    pub fn centro_mundo_xz(&self) -> [f64; 2] {
        let m = self.manifesto.as_ref();
        let c = self.lod0.centro_local();
        [
            m.and_then(|m| m.centro_mundo_x).unwrap_or(c[0] as f64),
            m.and_then(|m| m.centro_mundo_z).unwrap_or(c[2] as f64),
        ]
    }

    /// Cota base da cidade, y absoluto: a do manifesto, ou o
    /// y minimo da malha quando o manifesto nao traz cota.
    pub fn cota_base_m(&self) -> f64 {
        self.manifesto
            .as_ref()
            .and_then(|m| m.cota_base_m)
            .unwrap_or(self.lod0.min[1] as f64)
    }

    /// LOD pela distancia da camera ao centro transposto:
    /// perto LOD0, longe LOD1 quando existe.
    pub fn lod_para_distancia(&self, distancia_m: f32) -> usize {
        if distancia_m > DISTANCIA_LOD1_M && self.lod1.is_some() {
            1
        } else {
            0
        }
    }

    pub fn cidade_lod(&self, lod: usize) -> &Cidade {
        if lod == 1 {
            self.lod1.as_ref().unwrap_or(&self.lod0)
        } else {
            &self.lod0
        }
    }

    pub fn resumo(&self) -> String {
        let c = &self.lod0;
        let t = c.tamanho();
        let desconhecidos: Vec<&str> = c
            .materiais
            .iter()
            .filter(|m| !m.conhecido && m.triangulos > 0)
            .map(|m| m.nome.as_str())
            .collect();
        format!(
            "cidade Marduk {}: {} vertices, {} triangulos, {} materiais, tamanho {:.0}x{:.0}x{:.0} m, degenerados {}, sem normal {}, LOD1 {}, materiais desconhecidos {:?}",
            c.origem.display(),
            c.vertices.len(),
            c.triangulos.len(),
            c.materiais.iter().filter(|m| m.triangulos > 0).count(),
            t[0],
            t[1],
            t[2],
            c.degenerados,
            c.sem_normal,
            match &self.lod1 {
                Some(l) => format!("{} triangulos", l.triangulos.len()),
                None => "ausente".to_string(),
            },
            desconhecidos,
        )
    }
}

fn ler_mtl(caminho: &Path) -> Result<BTreeMap<String, [f32; 3]>, String> {
    let texto = std::fs::read_to_string(caminho)
        .map_err(|e| format!("MTL {}: {e}", caminho.display()))?;
    let mut cores: BTreeMap<String, [f32; 3]> = BTreeMap::new();
    let mut atual: Option<String> = None;
    for (numero, linha) in texto.lines().enumerate() {
        let f: Vec<&str> = linha.split_whitespace().collect();
        match f.first().copied() {
            Some("newmtl") if f.len() >= 2 => {
                atual = Some(f[1].to_string());
                cores.entry(f[1].to_string()).or_insert([0.8, 0.8, 0.8]);
            }
            Some("Kd") if f.len() >= 4 => {
                let nome = atual
                    .clone()
                    .ok_or_else(|| format!("MTL linha {}: Kd sem newmtl", numero + 1))?;
                let mut kd = [0f32; 3];
                for k in 0..3 {
                    kd[k] = f[k + 1]
                        .parse()
                        .map_err(|_| format!("MTL linha {}: Kd invalido", numero + 1))?;
                    if !kd[k].is_finite() {
                        return Err(format!("MTL linha {}: Kd nao finito", numero + 1));
                    }
                }
                cores.insert(nome, kd);
            }
            _ => {}
        }
    }
    Ok(cores)
}

fn indice_obj(texto: &str, total: usize, linha: usize, o_que: &str) -> Result<usize, String> {
    let bruto: i64 = texto
        .parse()
        .map_err(|_| format!("OBJ linha {linha}: indice de {o_que} invalido {texto}"))?;
    let idx = if bruto > 0 {
        bruto - 1
    } else if bruto < 0 {
        total as i64 + bruto
    } else {
        return Err(format!("OBJ linha {linha}: indice de {o_que} zero"));
    };
    if idx < 0 || idx as usize >= total {
        return Err(format!(
            "OBJ linha {linha}: indice de {o_que} {bruto} fora de 1..={total}"
        ));
    }
    Ok(idx as usize)
}

/// Leitor OBJ validado: `v`, `vn`, `f` triangular ou poligono em
/// leque, indice positivo ou negativo, `usemtl` e `mtllib` ao
/// lado. Erro limpo com linha em numero nao finito, indice fora
/// da faixa e face com menos de tres vertices. Normal ausente
/// sai da face, contada; normal presente e normalizada.
pub fn ler_obj(caminho: &Path) -> Result<Cidade, String> {
    let texto = std::fs::read_to_string(caminho)
        .map_err(|e| format!("cidade {}: {e}", caminho.display()))?;
    let pasta = caminho.parent().unwrap_or_else(|| Path::new("."));
    let mut posicoes: Vec<[f32; 3]> = Vec::new();
    let mut normais_obj: Vec<[f32; 3]> = Vec::new();
    let mut cores_mtl: BTreeMap<String, [f32; 3]> = BTreeMap::new();
    let mut materiais: Vec<MaterialCidade> = Vec::new();
    let mut material_atual: Option<usize> = None;
    // Vertice final por par posicao e normal do OBJ, para a
    // normal por face dele nao misturar entre faces.
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut normais: Vec<[f32; 3]> = Vec::new();
    let mut mapa_vertice: BTreeMap<(usize, Option<usize>), u32> = BTreeMap::new();
    let mut triangulos: Vec<TrianguloCidade> = Vec::new();
    let mut degenerados = 0usize;
    let mut sem_normal = 0usize;

    let garantir_material = |nome: &str,
                                 materiais: &mut Vec<MaterialCidade>,
                                 cores: &BTreeMap<String, [f32; 3]>|
     -> usize {
        if let Some(i) = materiais.iter().position(|m| m.nome == nome) {
            return i;
        }
        let (ishtar_mat, brilho, escala_uv, conhecido) = material_ishtar(nome);
        materiais.push(MaterialCidade {
            nome: nome.to_string(),
            kd: cores.get(nome).copied().unwrap_or([0.8, 0.8, 0.8]),
            ishtar: ishtar_mat,
            camada: camada_de(ishtar_mat),
            brilho,
            escala_uv,
            conhecido,
            triangulos: 0,
        });
        materiais.len() - 1
    };

    for (numero, linha) in texto.lines().enumerate() {
        let linha_n = numero + 1;
        let f: Vec<&str> = linha.split_whitespace().collect();
        match f.first().copied() {
            Some("mtllib") if f.len() >= 2 => {
                cores_mtl = ler_mtl(&pasta.join(f[1]))?;
            }
            Some("v") if f.len() >= 4 => {
                let mut p = [0f32; 3];
                for k in 0..3 {
                    p[k] = f[k + 1]
                        .parse()
                        .map_err(|_| format!("OBJ linha {linha_n}: vertice invalido"))?;
                    if !p[k].is_finite() {
                        return Err(format!("OBJ linha {linha_n}: vertice nao finito"));
                    }
                }
                posicoes.push(p);
            }
            Some("vn") if f.len() >= 4 => {
                let mut n = [0f32; 3];
                for k in 0..3 {
                    n[k] = f[k + 1]
                        .parse()
                        .map_err(|_| format!("OBJ linha {linha_n}: normal invalida"))?;
                    if !n[k].is_finite() {
                        return Err(format!("OBJ linha {linha_n}: normal nao finita"));
                    }
                }
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                if len > 1e-9 {
                    n = [n[0] / len, n[1] / len, n[2] / len];
                }
                normais_obj.push(n);
            }
            Some("usemtl") if f.len() >= 2 => {
                material_atual = Some(garantir_material(f[1], &mut materiais, &cores_mtl));
            }
            Some("f") => {
                if f.len() < 4 {
                    return Err(format!("OBJ linha {linha_n}: face com menos de 3 vertices"));
                }
                let material = match material_atual {
                    Some(m) => m,
                    None => {
                        let m = garantir_material("sem_material", &mut materiais, &cores_mtl);
                        material_atual = Some(m);
                        m
                    }
                };
                let mut cantos: Vec<(usize, Option<usize>)> = Vec::with_capacity(f.len() - 1);
                for canto in &f[1..] {
                    let partes: Vec<&str> = canto.split('/').collect();
                    let vi = indice_obj(partes[0], posicoes.len(), linha_n, "vertice")?;
                    let ni = if partes.len() >= 3 && !partes[2].is_empty() {
                        Some(indice_obj(partes[2], normais_obj.len(), linha_n, "normal")?)
                    } else {
                        None
                    };
                    cantos.push((vi, ni));
                }
                for k in 1..cantos.len() - 1 {
                    let tri = [cantos[0], cantos[k], cantos[k + 1]];
                    let a = posicoes[tri[0].0];
                    let b = posicoes[tri[1].0];
                    let c = posicoes[tri[2].0];
                    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                    let cruz = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    let area2 =
                        (cruz[0] * cruz[0] + cruz[1] * cruz[1] + cruz[2] * cruz[2]).sqrt();
                    if area2 < 1e-10 {
                        degenerados += 1;
                    }
                    let normal_face = if area2 > 1e-10 {
                        [cruz[0] / area2, cruz[1] / area2, cruz[2] / area2]
                    } else {
                        [0.0, 1.0, 0.0]
                    };
                    let mut indices = [0u32; 3];
                    for (j, &(vi, ni)) in tri.iter().enumerate() {
                        if ni.is_none() {
                            sem_normal += 1;
                        }
                        let chave = (vi, ni);
                        indices[j] = *mapa_vertice.entry(chave).or_insert_with(|| {
                            vertices.push(posicoes[vi]);
                            normais.push(match ni {
                                Some(n) => normais_obj[n],
                                None => normal_face,
                            });
                            (vertices.len() - 1) as u32
                        });
                    }
                    materiais[material].triangulos += 1;
                    triangulos.push(TrianguloCidade {
                        indices,
                        material,
                    });
                }
            }
            _ => {}
        }
    }
    if posicoes.is_empty() || triangulos.is_empty() {
        return Err(format!(
            "cidade {}: OBJ sem vertices ou sem faces ({} vertices, {} triangulos)",
            caminho.display(),
            posicoes.len(),
            triangulos.len()
        ));
    }
    // Kd pode ter chegado depois do primeiro usemtl em OBJ fora
    // de ordem: reaplica a cor do MTL no fim.
    for m in materiais.iter_mut() {
        if let Some(kd) = cores_mtl.get(&m.nome) {
            m.kd = *kd;
        }
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for p in &vertices {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    Ok(Cidade {
        origem: caminho.to_path_buf(),
        vertices,
        normais,
        triangulos,
        materiais,
        min,
        max,
        degenerados,
        sem_normal,
    })
}

fn conferir_manifesto(pacote: &PacoteCidade) -> Vec<String> {
    let mut linhas = Vec::new();
    let Some(m) = &pacote.manifesto else {
        linhas.push("manifesto ausente, conferencia so da malha".to_string());
        return linhas;
    };
    let confere = |nome: &str, manifesto: Option<i64>, malha: usize| -> Option<String> {
        manifesto.map(|v| {
            format!(
                "manifesto {nome} {v} contra malha {malha}: {}",
                if v == malha as i64 { "confere" } else { "DIVERGE" }
            )
        })
    };
    // O manifesto conta vertice do OBJ antes da separacao por
    // normal; a malha final pode ter mais. Vertice confere como
    // teto, triangulo confere exato.
    if let Some(v) = m.vertices {
        linhas.push(format!(
            "manifesto vertices {v} contra malha {} separados por normal: {}",
            pacote.lod0.vertices.len(),
            if pacote.lod0.vertices.len() >= v as usize {
                "confere"
            } else {
                "DIVERGE"
            }
        ));
    }
    if let Some(l) = confere("triangulos", m.triangulos, pacote.lod0.triangulos.len()) { linhas.push(l); }
    if let Some(lod1) = &pacote.lod1 {
        if let Some(l) = confere("triangulos_lod1", m.triangulos_lod1, lod1.triangulos.len()) { linhas.push(l); }
    }
    if let (Some(objetos), Some(casas)) = (m.objetos, m.casas) {
        linhas.push(format!(
            "manifesto objetos {objetos} casas {casas} semente {:?}",
            m.semente
        ));
    }
    match m.coordenadas.as_deref() {
        Some("mundo_enki") => linhas.push(format!(
            "manifesto coordenadas mundo_enki: centro ({:?}, {:?}), cota base {:?} m, gerada para arquivo {:?}, chave {:?}, grade {:?}, mundo {:?} m, mar {:?} m",
            m.centro_mundo_x, m.centro_mundo_z, m.cota_base_m,
            m.mundo_arquivo, m.mundo_chave, m.mundo_grade, m.mundo_m, m.mar_m
        )),
        Some("local") | None => linhas.push(
            "manifesto coordenadas locais: cidade generica, transposta para o spawn".to_string(),
        ),
        Some(outra) => linhas.push(format!(
            "manifesto coordenadas desconhecidas {outra:?}: tratada como local generica"
        )),
    }
    if let Some(t) = m.maior_transposicao_m2 {
        linhas.push(format!(
            "manifesto maior transposicao {t} m2, conectados {:?} de {:?}",
            m.conectados, m.total_conectividade
        ));
    }
    linhas
}

/// Resolve o caminho pedido: arquivo OBJ direto, pasta com
/// `cidade.obj`, ou pasta do Marduk com `saida/cidade.obj`.
/// LOD1 e manifesto sao procurados ao lado do OBJ escolhido.
pub fn carregar_pacote(caminho: &Path) -> Result<PacoteCidade, String> {
    let obj = if caminho.is_dir() {
        let direto = caminho.join("cidade.obj");
        let saida = caminho.join("saida").join("cidade.obj");
        if direto.is_file() {
            direto
        } else if saida.is_file() {
            saida
        } else {
            return Err(format!(
                "pasta {} sem cidade.obj nem saida/cidade.obj",
                caminho.display()
            ));
        }
    } else {
        caminho.to_path_buf()
    };
    let lod0 = ler_obj(&obj)?;
    let pasta = obj.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
    let tronco = obj
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "cidade".to_string());
    let caminho_lod1 = pasta.join(format!("{tronco}-lod1.obj"));
    let lod1 = if caminho_lod1.is_file() && caminho_lod1 != obj {
        Some(ler_obj(&caminho_lod1)?)
    } else {
        None
    };
    let caminho_manifesto = pasta.join("manifesto.json");
    let manifesto = if caminho_manifesto.is_file() {
        Some(ler_manifesto(&caminho_manifesto)?)
    } else {
        None
    };
    let mut pacote = PacoteCidade {
        lod0,
        lod1,
        manifesto,
        conferencia: Vec::new(),
    };
    pacote.conferencia = conferir_manifesto(&pacote);
    Ok(pacote)
}

/// Cidade sintetica minima do smoke, OBJ e MTL escritos em pasta
/// temporaria e lidos pelo leitor de verdade: dois materiais
/// conhecidos, um desconhecido, poligono de quatro cantos,
/// indice negativo e face sem normal. Nao e saida do Marduk,
/// so prova o leitor sem depender da pasta dele.
pub fn fixture_cidade(pasta: &Path) -> Result<PacoteCidade, String> {
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("cidade.mtl"),
        "newmtl parede\nKd 0.9 0.7 0.5\nnewmtl ouro\nKd 0.98 0.74 0.16\nnewmtl misterio\nKd 0.2 0.4 0.6\n",
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("cidade.obj"),
        "mtllib cidade.mtl\n\
         v -10 0 -10\nv 10 0 -10\nv 10 0 10\nv -10 0 10\n\
         v -5 0 -5\nv 5 0 -5\nv 0 8 0\n\
         vn 0 1 0\n\
         usemtl parede\nf 1//1 2//1 3//1 4//1\n\
         usemtl ouro\nf 5 6 7\n\
         usemtl misterio\nf -3 -2 -1\n",
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("cidade-lod1.obj"),
        "mtllib cidade.mtl\nv -10 0 -10\nv 10 0 -10\nv 0 8 0\nvn 0 1 0\nusemtl parede\nf 1//1 2//1 3//1\n",
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("manifesto.json"),
        "{\"semente\":7,\"objetos\":2,\"casas\":1,\"vertices\":7,\"triangulos\":4,\"triangulos_lod1\":1,\"maior_transposicao_m2\":0,\"conectados\":2,\"total_conectividade\":2}",
    )
    .map_err(|e| e.to_string())?;
    carregar_pacote(pasta)
}

/// Cidade sintetica em coordenadas do mundo Enki, para o smoke
/// provar deteccao e deslocamento zero sem depender do gerador:
/// centro (4321, 7654), cota base 87,5 m, malha de 20x8x20 m ao
/// redor do centro, manifesto completo do contrato `--bin`,
/// chave u64 acima do i64 em texto hexadecimal de 16 digitos,
/// o formato que o Marduk emite, para provar a leitura exata.
/// Nao e saida do Marduk, so fixture declarada.
pub fn fixture_cidade_mundo(pasta: &Path) -> Result<PacoteCidade, String> {
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("cidade.mtl"),
        "newmtl parede\nKd 0.9 0.7 0.5\nnewmtl telhado\nKd 0.6 0.3 0.2\n",
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("cidade.obj"),
        "mtllib cidade.mtl\n\
         v 4311 87.5 7644\nv 4331 87.5 7644\nv 4331 87.5 7664\nv 4311 87.5 7664\n\
         v 4316 87.5 7649\nv 4326 87.5 7649\nv 4321 95.5 7654\n\
         vn 0 1 0\n\
         usemtl parede\nf 1//1 2//1 3//1 4//1\n\
         usemtl telhado\nf 5 6 7\n",
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("cidade-lod1.obj"),
        "mtllib cidade.mtl\nv 4311 87.5 7644\nv 4331 87.5 7644\nv 4321 95.5 7654\nvn 0 1 0\nusemtl parede\nf 1//1 2//1 3//1\n",
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("manifesto.json"),
        "{\"semente\":7,\"objetos\":2,\"casas\":1,\"vertices\":7,\"triangulos\":3,\"triangulos_lod1\":1,\
         \"coordenadas\":\"mundo_enki\",\"centro_mundo_x\":4321,\"centro_mundo_z\":7654,\"cota_base_m\":87.5,\
         \"mundo_arquivo\":\"mundo-fixture.bin\",\"mundo_chave\":\"ab54a98ceb1f0ad2\",\
         \"mundo_grade\":8100,\"mundo_m\":12000,\"mar_m\":0}",
    )
    .map_err(|e| e.to_string())?;
    carregar_pacote(pasta)
}
