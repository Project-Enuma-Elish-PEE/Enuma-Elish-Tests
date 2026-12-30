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
//!
//! A rede de caminhos do Marduk vem em grupos `caminho_*` nos
//! dois LODs, com depth e pontes no manifesto. Rua, estrutura,
//! caminho e ponte exportam zonas em `limpeza-arvores.csv`: o
//! EET apaga so arvore do scatter dentro da zona, com indice
//! espacial, e mantem pedra, arbusto e graminea onde estavam.

use std::collections::{BTreeMap, HashMap};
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

/// Distancia maxima da camera a borda de um assentamento para
/// ele ser desenhado, quando a malha traz grupos nomeados.
/// Alem disso o assentamento sai do quadro ate o teleporte
/// chegar perto dele. Sem grupos nomeados nada muda.
pub const DISTANCIA_CULLING_M: f32 = 2500.0;

/// Decisao pura de desenho de um grupo: None corta o grupo,
/// Some(0) desenha LOD0 e Some(1) desenha LOD1. A distancia
/// vale ate a borda do grupo, centro menos raio, para
/// assentamento grande nao trocar de LOD nem sumir com a
/// camera ja dentro dele. O corte usa o menor entre
/// DISTANCIA_CULLING_M e o far do quadro. Sem grupos
/// nomeados o comportamento e o antigo: nunca corta, so
/// troca de LOD pela distancia ao centro.
pub fn decisao_grupo(
    distancia_centro_m: f32,
    raio_m: f32,
    far_m: f32,
    tem_lod1: bool,
    tem_grupos: bool,
) -> Option<usize> {
    let borda = (distancia_centro_m - raio_m.max(0.0)).max(0.0);
    if tem_grupos {
        let limite = if far_m > 0.0 {
            DISTANCIA_CULLING_M.min(far_m)
        } else {
            DISTANCIA_CULLING_M
        };
        if borda > limite {
            return None;
        }
    }
    let referencia = if tem_grupos { borda } else { distancia_centro_m };
    Some(if referencia > DISTANCIA_LOD1_M && tem_lod1 { 1 } else { 0 })
}

/// Proximo assentamento no ciclo da tecla T, funcao pura:
/// sem atual vai para o primeiro, depois anda e volta ao
/// primeiro no fim. Lista vazia nao tem alvo.
pub fn proximo_assentamento(atual: Option<usize>, total: usize) -> Option<usize> {
    if total == 0 {
        None
    } else {
        Some(match atual {
            Some(i) if i + 1 < total => i + 1,
            _ => 0,
        })
    }
}

/// Alvo direto das teclas 1 a 9, funcao pura: digito fora da
/// lista nao teleporta.
pub fn assentamento_da_tecla(digito: usize, total: usize) -> Option<usize> {
    if (1..=9).contains(&digito) && digito <= total {
        Some(digito - 1)
    } else {
        None
    }
}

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
        "rua" => (ishtar::Material::Terra, 0.02, 0.14),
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
    /// Grupo OBJ do triangulo, `o` ou `g` vigente na face,
    /// indice em `Cidade::grupos`. Grupo vazio e face sem
    /// grupo declarado, o formato antigo de cidade unica.
    pub grupo: usize,
}

/// Caixa de um grupo OBJ da cidade, nas coordenadas da
/// malha: centro e raio no plano XZ para culling e LOD por
/// assentamento, sem depender do manifesto.
#[derive(Clone, Debug)]
pub struct GrupoCidade {
    pub nome: String,
    pub centro: [f32; 3],
    pub raio_m: f32,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub triangulos: usize,
}

/// Faixa de indices de um grupo no preparo de GPU: o passe
/// desenha so a faixa, com o LOD decidido por grupo.
#[derive(Clone, Debug)]
pub struct FaixaGrupoGpu {
    pub nome: String,
    /// Centro ja com o deslocamento aplicado, metros do mundo.
    pub centro: [f32; 3],
    pub raio_m: f32,
    /// Caixa do grupo ja com o deslocamento aplicado, para
    /// o frustum cortar assentamento fora da vista mesmo
    /// dentro da distancia de culling.
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// Inicio e quantidade na lista de indices do LOD.
    pub inicio: usize,
    pub quantidade: usize,
    pub triangulos: usize,
}

/// Chunk de GPU de um grupo, indexado de verdade: vertice
/// repetido entre triangulos do mesmo material entra uma vez
/// so, com remapa local. O passe sobe chunks sob demanda por
/// grupo e LOD, nunca a cidade inteira num buffer so: na
/// UHD 620 do Mateus o LOD0 com vertice duplicado por
/// triangulo passava de 417 MB contra teto de 256 MB por
/// buffer e a janela fechava.
#[derive(Clone, Debug)]
pub struct ChunkGrupoCpu {
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    pub triangulos: usize,
}

impl ChunkGrupoCpu {
    /// Bytes somados de vb e ib deste chunk.
    pub fn bytes(&self) -> usize {
        self.vertices.len() * 4 + self.indices.len() * 4
    }
}

/// Assentamento declarado no manifesto novo do Marduk, ou
/// resolvido da caixa dos grupos quando o manifesto nao
/// traz a lista. Capital primeiro quando vem do manifesto.
/// Centro e cota nas coordenadas da malha no manifesto e
/// nas coordenadas do mundo depois de
/// `PacoteCidade::assentamentos_no_mundo`.
#[derive(Clone, Debug)]
pub struct Assentamento {
    pub nome: String,
    pub tipo: String,
    pub terreno: Option<String>,
    pub centro_x: f64,
    pub centro_z: f64,
    pub cota_base_m: f64,
    pub raio_m: f64,
    pub objetos: Option<i64>,
    pub casas: Option<i64>,
    /// Depth na rede de caminhos do Marduk: 0 capital, pai
    /// mais um ao ligar pelo tronco. Ausente em pacote antigo.
    pub depth: Option<i64>,
    pub pai: Option<i64>,
}

/// Zona de limpeza de arvore exportada pelo Marduk, nas
/// coordenadas da malha: circulo de estrutura ou praca e
/// segmento com largura de rua, canal, caminho e ponte.
#[derive(Clone, Copy, Debug)]
pub enum ZonaLimpeza {
    Circulo { x: f32, z: f32, raio: f32 },
    Segmento { x0: f32, z0: f32, x1: f32, z1: f32, largura: f32 },
}
impl ZonaLimpeza {
    fn caixa(&self) -> (f32, f32, f32, f32) {
        match *self {
            ZonaLimpeza::Circulo { x, z, raio } => (x - raio, z - raio, x + raio, z + raio),
            ZonaLimpeza::Segmento { x0, z0, x1, z1, largura } => {
                let m = largura / 2.0;
                (x0.min(x1) - m, z0.min(z1) - m, x0.max(x1) + m, z0.max(z1) + m)
            }
        }
    }
    fn contem(&self, x: f32, z: f32) -> bool {
        match *self {
            ZonaLimpeza::Circulo { x: cx, z: cz, raio } => {
                (x - cx).hypot(z - cz) <= raio
            }
            ZonaLimpeza::Segmento { x0, z0, x1, z1, largura } => {
                let (vx, vz) = (x1 - x0, z1 - z0);
                let t = (((x - x0) * vx + (z - z0) * vz)
                    / (vx * vx + vz * vz).max(0.001))
                .clamp(0.0, 1.0);
                (x - (x0 + vx * t)).hypot(z - (z0 + vz * t)) <= largura / 2.0
            }
        }
    }
}

/// Apaga so arvore dentro de zona de limpeza do Marduk.
/// Props chegam em coordenadas locais da janela carregada e
/// zonas nas coordenadas da malha; `deslocamento` e o mesmo
/// da cidade, somado a zona para cair no quadro local. Indice
/// em grade de 128 m: zona longa entra em toda celula que a
/// caixa dela cruza, prop so testa zona da propria celula.
/// Devolve props mantidos e quantas arvores sairam.
pub fn filtrar_arvores_limpeza(
    props: &[enki::render::PropInst],
    zonas: &[ZonaLimpeza],
    deslocamento: [f32; 3],
) -> (Vec<enki::render::PropInst>, usize) {
    if zonas.is_empty() {
        return (props.to_vec(), 0);
    }
    const CELULA: f32 = 128.0;
    let mut grade: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    for (i, zona) in zonas.iter().enumerate() {
        let (x0, z0, x1, z1) = zona.caixa();
        let (x0, z0) = (x0 + deslocamento[0], z0 + deslocamento[2]);
        let (x1, z1) = (x1 + deslocamento[0], z1 + deslocamento[2]);
        for gx in (x0 / CELULA).floor() as i32..=(x1 / CELULA).floor() as i32 {
            for gz in (z0 / CELULA).floor() as i32..=(z1 / CELULA).floor() as i32 {
                grade.entry((gx, gz)).or_default().push(i);
            }
        }
    }
    let mut mantidos = Vec::with_capacity(props.len());
    let mut removidas = 0usize;
    for q in props {
        let arvore = enki::terrain::scatter::species_kind(q.species)
            == enki::terrain::scatter::Kind::Tree;
        let dentro = arvore && {
            let chave = (
                (q.pos[0] / CELULA).floor() as i32,
                (q.pos[2] / CELULA).floor() as i32,
            );
            grade.get(&chave).is_some_and(|indices| {
                indices.iter().any(|&i| {
                    // Zona deslocada para o quadro local dos props.
                    let zona = match zonas[i] {
                        ZonaLimpeza::Circulo { x, z, raio } => ZonaLimpeza::Circulo {
                            x: x + deslocamento[0],
                            z: z + deslocamento[2],
                            raio,
                        },
                        ZonaLimpeza::Segmento { x0, z0, x1, z1, largura } => {
                            ZonaLimpeza::Segmento {
                                x0: x0 + deslocamento[0],
                                z0: z0 + deslocamento[2],
                                x1: x1 + deslocamento[0],
                                z1: z1 + deslocamento[2],
                                largura,
                            }
                        }
                    };
                    zona.contem(q.pos[0], q.pos[2])
                })
            })
        };
        if dentro {
            removidas += 1;
        } else {
            mantidos.push(*q);
        }
    }
    (mantidos, removidas)
}

/// Le `limpeza-arvores.csv` ao lado do OBJ. Ausente e pacote
/// antigo, zonas vazias. Linha invalida e erro com numero,
/// nunca zona descartada em silencio.
pub fn ler_limpeza_arvores(caminho: &Path) -> Result<Vec<ZonaLimpeza>, String> {
    if !caminho.is_file() {
        return Ok(Vec::new());
    }
    let texto = std::fs::read_to_string(caminho)
        .map_err(|e| format!("limpeza de arvores {}: {e}", caminho.display()))?;
    let mut zonas = Vec::new();
    for (numero, linha) in texto.lines().enumerate() {
        if numero == 0 && linha.starts_with("tipo,") {
            continue;
        }
        if linha.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = linha.split(',').collect();
        let numero_campo = |i: usize| -> Result<f32, String> {
            f.get(i)
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .ok_or_else(|| {
                    format!("limpeza de arvores linha {}: campo invalido", numero + 1)
                })
        };
        match f.first().copied() {
            Some("circulo") if f.len() >= 4 => zonas.push(ZonaLimpeza::Circulo {
                x: numero_campo(1)?,
                z: numero_campo(2)?,
                raio: numero_campo(3)?.max(0.0),
            }),
            Some("segmento") if f.len() >= 6 => zonas.push(ZonaLimpeza::Segmento {
                x0: numero_campo(1)?,
                z0: numero_campo(2)?,
                largura: numero_campo(3)?.max(0.0),
                x1: numero_campo(4)?,
                z1: numero_campo(5)?,
            }),
            _ => {
                return Err(format!(
                    "limpeza de arvores linha {}: tipo desconhecido {:?}",
                    numero + 1,
                    f.first()
                ))
            }
        }
    }
    Ok(zonas)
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
    /// Nomes dos grupos OBJ na ordem da primeira aparicao,
    /// `assentamento_<i>_<tipo>` no contrato novo. Nome vazio
    /// e o grupo implicito de face sem `o` nem `g`.
    pub grupos: Vec<String>,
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

    /// Verdadeiro quando a malha traz grupo nomeado, o sinal
    /// do contrato de varios assentamentos. Sem grupo
    /// nomeado o desenho segue o caminho antigo, sem corte.
    pub fn tem_grupos_nomeados(&self) -> bool {
        self.grupos.iter().any(|g| !g.is_empty())
    }

    /// Caixa, centro e raio de cada grupo com triangulo, na
    /// ordem dos grupos do OBJ. A mesma ordem vale no LOD1
    /// pelo contrato, e o passe casa as faixas pelo nome.
    pub fn grupos_info(&self) -> Vec<GrupoCidade> {
        let mut caixas: Vec<Option<([f32; 3], [f32; 3], usize)>> =
            vec![None; self.grupos.len()];
        for t in &self.triangulos {
            let entrada = &mut caixas[t.grupo];
            let (min, max, conta) = entrada.get_or_insert((
                [f32::INFINITY; 3],
                [f32::NEG_INFINITY; 3],
                0,
            ));
            *conta += 1;
            for &vi in &t.indices {
                let p = self.vertices[vi as usize];
                for k in 0..3 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
            }
        }
        let mut saida = Vec::new();
        for (nome, caixa) in self.grupos.iter().zip(caixas) {
            let Some((min, max, triangulos)) = caixa else { continue };
            let dx = (max[0] - min[0]) * 0.5;
            let dz = (max[2] - min[2]) * 0.5;
            saida.push(GrupoCidade {
                nome: nome.clone(),
                centro: [
                    (min[0] + max[0]) * 0.5,
                    (min[1] + max[1]) * 0.5,
                    (min[2] + max[2]) * 0.5,
                ],
                raio_m: (dx * dx + dz * dz).sqrt().max(1.0),
                min,
                max,
                triangulos,
            });
        }
        saida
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

    /// Preparo para a GPU agrupado por grupo OBJ e, dentro do
    /// grupo, por material: vertices, indices e a faixa de
    /// cada grupo com centro deslocado e raio da caixa dele.
    /// E o que permite cortar assentamento longe e trocar o
    /// LOD de cada um sem redesenhar a malha inteira. Sem
    /// grupo nomeado sai uma faixa so, a malha toda.
    pub fn preparo_gpu_por_grupo(
        &self,
        deslocamento: [f32; 3],
    ) -> (Vec<f32>, Vec<u32>, Vec<FaixaGrupoGpu>) {
        let info = self.grupos_info();
        // Baldes grupo vezes material numa passada so: com
        // muitos assentamentos, filtrar a malha inteira por
        // grupo e material custaria o produto dos tres.
        let mut baldes: Vec<Vec<&TrianguloCidade>> =
            vec![Vec::new(); self.grupos.len() * self.materiais.len().max(1)];
        for t in &self.triangulos {
            baldes[t.grupo * self.materiais.len().max(1) + t.material].push(t);
        }
        let mut vertices: Vec<f32> = Vec::with_capacity(self.triangulos.len() * 3 * 12);
        let mut indices: Vec<u32> = Vec::with_capacity(self.triangulos.len() * 3);
        let mut faixas: Vec<FaixaGrupoGpu> = Vec::new();
        for grupo in &info {
            let inicio = indices.len();
            let indice_grupo = self
                .grupos
                .iter()
                .position(|g| g == &grupo.nome)
                .unwrap_or(0);
            for (mi, mat) in self.materiais.iter().enumerate() {
                for t in &baldes[indice_grupo * self.materiais.len().max(1) + mi] {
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
            faixas.push(FaixaGrupoGpu {
                nome: grupo.nome.clone(),
                centro: [
                    grupo.centro[0] + deslocamento[0],
                    grupo.centro[1] + deslocamento[1],
                    grupo.centro[2] + deslocamento[2],
                ],
                raio_m: grupo.raio_m,
                min: [
                    grupo.min[0] + deslocamento[0],
                    grupo.min[1] + deslocamento[1],
                    grupo.min[2] + deslocamento[2],
                ],
                max: [
                    grupo.max[0] + deslocamento[0],
                    grupo.max[1] + deslocamento[1],
                    grupo.max[2] + deslocamento[2],
                ],
                inicio,
                quantidade: indices.len() - inicio,
                triangulos: grupo.triangulos,
            });
        }
        (vertices, indices, faixas)
    }

    /// Chunks indexados de um grupo so, para subir sob demanda:
    /// casa o grupo pelo nome e, sem nome igual, pela posicao
    /// na ordem dos grupos com triangulo, o contrato entre
    /// LOD0 e LOD1. Cada chunk respeita `max_bytes` somando vb
    /// e ib, com folga para o pior triangulo seguinte, entao
    /// nenhum buffer nasce acima do teto que o passe pediu.
    /// Vertice entra uma vez por material: o mesmo vertice em
    /// dois materiais continua duplicado, porque tinta, camada
    /// e brilho moram no vertice do shader.
    pub fn preparo_gpu_grupo(
        &self,
        deslocamento: [f32; 3],
        nome: &str,
        ordinal: usize,
        max_bytes: usize,
    ) -> Vec<ChunkGrupoCpu> {
        let alvo = match self.grupos.iter().position(|g| g == nome) {
            Some(i) => i,
            None => {
                let info = self.grupos_info();
                match info.get(ordinal) {
                    Some(g) => self
                        .grupos
                        .iter()
                        .position(|n| n == &g.nome)
                        .unwrap_or(0),
                    None => return Vec::new(),
                }
            }
        };
        // Pior triangulo: 3 vertices novos de 48 bytes e 3
        // indices de 4 bytes.
        let teto = max_bytes.max(3 * 48 + 3 * 4);
        let mut chunks: Vec<ChunkGrupoCpu> = Vec::new();
        let mut vertices: Vec<f32> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut triangulos = 0usize;
        let mut remapa: HashMap<(u32, usize), u32> = HashMap::new();
        for t in self.triangulos.iter().filter(|t| t.grupo == alvo) {
            let pior = vertices.len() * 4 + indices.len() * 4 + 3 * 48 + 3 * 4;
            if triangulos > 0 && pior > teto {
                chunks.push(ChunkGrupoCpu {
                    vertices: std::mem::take(&mut vertices),
                    indices: std::mem::take(&mut indices),
                    triangulos,
                });
                triangulos = 0;
                remapa.clear();
            }
            let mat = &self.materiais[t.material];
            for &vi in &t.indices {
                let chave = (vi, t.material);
                let indice = match remapa.get(&chave) {
                    Some(&i) => i,
                    None => {
                        let p = self.vertices[vi as usize];
                        let n = self.normais[vi as usize];
                        let i = (vertices.len() / 12) as u32;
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
                        remapa.insert(chave, i);
                        i
                    }
                };
                indices.push(indice);
            }
            triangulos += 1;
        }
        if triangulos > 0 {
            chunks.push(ChunkGrupoCpu {
                vertices,
                indices,
                triangulos,
            });
        }
        chunks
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
    /// Assentamentos do contrato novo, capital primeiro,
    /// centro da capital igual ao centro do mundo declarado.
    /// Vazio em manifesto antigo de cidade unica.
    pub assentamentos: Vec<Assentamento>,
    /// Rede de caminhos do Marduk, quando o manifesto traz.
    pub ligacoes_caminhos: Option<i64>,
    pub extras_vilas: Option<i64>,
    pub pontes_estruturais: Option<i64>,
    pub zonas_limpeza_arvores: Option<i64>,
    pub todos_ligados: Option<bool>,
    pub depth_maximo: Option<i64>,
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

/// Fatia do array `assentamentos` do manifesto, do colchete
/// de abertura ao fechamento casado, respeitando texto entre
/// aspas. None quando o manifesto antigo nao traz a lista.
fn fatia_assentamentos(texto: &str) -> Option<(usize, usize)> {
    let chave = texto.find("\"assentamentos\"")?;
    let resto = &texto[chave..];
    let abre = chave + resto.find('[')?;
    let mut profundidade = 0i32;
    let mut em_texto = false;
    let mut escape = false;
    for (i, c) in texto[abre..].char_indices() {
        if em_texto {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                em_texto = false;
            }
            continue;
        }
        match c {
            '"' => em_texto = true,
            '[' => profundidade += 1,
            ']' => {
                profundidade -= 1;
                if profundidade == 0 {
                    return Some((abre, abre + i + 1));
                }
            }
            _ => {}
        }
    }
    None
}

/// Objetos do array `assentamentos`, um texto por objeto,
/// chaves casadas e texto entre aspas respeitado. Leitura
/// sem dependencia nova, igual ao resto do manifesto.
fn objetos_assentamentos(texto: &str) -> Vec<String> {
    let Some((abre, fecha)) = fatia_assentamentos(texto) else {
        return Vec::new();
    };
    let dentro = &texto[abre + 1..fecha - 1];
    let mut objetos = Vec::new();
    let mut inicio: Option<usize> = None;
    let mut profundidade = 0i32;
    let mut em_texto = false;
    let mut escape = false;
    for (i, c) in dentro.char_indices() {
        if em_texto {
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                em_texto = false;
            }
            continue;
        }
        match c {
            '"' => em_texto = true,
            '{' => {
                if profundidade == 0 {
                    inicio = Some(i);
                }
                profundidade += 1;
            }
            '}' => {
                profundidade -= 1;
                if profundidade == 0 {
                    if let Some(de) = inicio.take() {
                        objetos.push(dentro[de..=i].to_string());
                    }
                }
            }
            _ => {}
        }
    }
    objetos
}

/// Lista de assentamentos do manifesto: nome, tipo, terreno,
/// centro, cota, raio, objetos e casas de cada um, na ordem
/// declarada, capital primeiro. Entrada sem centro nao tem
/// para onde teleportar e fica fora, contada na conferencia
/// pela diferenca para os grupos da malha.
fn ler_assentamentos(texto: &str) -> Vec<Assentamento> {
    let mut saida = Vec::new();
    for (i, objeto) in objetos_assentamentos(texto).iter().enumerate() {
        let (Some(centro_x), Some(centro_z)) = (
            numero_manifesto(objeto, "centro_mundo_x"),
            numero_manifesto(objeto, "centro_mundo_z"),
        ) else {
            continue;
        };
        saida.push(Assentamento {
            nome: texto_manifesto(objeto, "nome")
                .unwrap_or_else(|| format!("assentamento_{i}")),
            tipo: texto_manifesto(objeto, "tipo")
                .unwrap_or_else(|| "assentamento".to_string()),
            terreno: texto_manifesto(objeto, "terreno"),
            centro_x,
            centro_z,
            cota_base_m: numero_manifesto(objeto, "cota_base_m").unwrap_or(0.0),
            raio_m: numero_manifesto(objeto, "raio_m").unwrap_or(0.0).max(0.0),
            objetos: numero_manifesto(objeto, "objetos").map(|v| v as i64),
            casas: numero_manifesto(objeto, "casas").map(|v| v as i64),
            depth: numero_manifesto(objeto, "depth").map(|v| v as i64),
            pai: numero_manifesto(objeto, "pai").map(|v| v as i64),
        });
    }
    saida
}

pub fn ler_manifesto(caminho: &Path) -> Result<Manifesto, String> {
    let bruto = std::fs::read_to_string(caminho)
        .map_err(|e| format!("manifesto {}: {e}", caminho.display()))?;
    let assentamentos = ler_assentamentos(&bruto);
    // Campos escalares leem fora do array de assentamentos:
    // objetos, casas e centro de dentro da lista nao podem
    // passar pelos totais e pelo centro do manifesto.
    let texto = match fatia_assentamentos(&bruto) {
        Some((abre, fecha)) => {
            let mut limpo = String::with_capacity(bruto.len());
            limpo.push_str(&bruto[..abre]);
            limpo.push_str("[]");
            limpo.push_str(&bruto[fecha..]);
            limpo
        }
        None => bruto,
    };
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
        ligacoes_caminhos: numero_manifesto(&texto, "ligacoes").map(|v| v as i64),
        extras_vilas: numero_manifesto(&texto, "extras_vilas").map(|v| v as i64),
        pontes_estruturais: numero_manifesto(&texto, "pontes_estruturais").map(|v| v as i64),
        zonas_limpeza_arvores: numero_manifesto(&texto, "zonas_limpeza_arvores")
            .map(|v| v as i64),
        todos_ligados: if texto.contains("\"todos_ligados\":true") {
            Some(true)
        } else if texto.contains("\"todos_ligados\":false") {
            Some(false)
        } else {
            None
        },
        depth_maximo: numero_manifesto(&texto, "depth_maximo").map(|v| v as i64),
        assentamentos,
    })
}

/// Pacote da cidade: LOD0 sempre, LOD1 quando o gerador entregou
/// ao lado, manifesto quando existe. E o que o 3D guarda.
#[derive(Clone, Debug)]
pub struct PacoteCidade {
    pub lod0: Cidade,
    pub lod1: Option<Cidade>,
    pub manifesto: Option<Manifesto>,
    /// Zonas onde arvore do scatter nao fica, coordenadas da malha.
    pub zonas_limpeza: Vec<ZonaLimpeza>,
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

    /// Assentamentos nas coordenadas do mundo carregado,
    /// capital primeiro: os do manifesto quando a lista
    /// existe, com o deslocamento aplicado, zero na cidade
    /// `mundo_enki`. Sem lista no manifesto, cai para a
    /// caixa de cada grupo nomeado da malha, tipo tirado do
    /// nome `assentamento_<i>_<tipo>`. Sem grupo nomeado,
    /// um assentamento so com a caixa da cidade inteira,
    /// para spawn e teleporte funcionarem tambem no
    /// formato antigo.
    pub fn assentamentos_no_mundo(&self, deslocamento: [f32; 3]) -> Vec<Assentamento> {
        if let Some(m) = &self.manifesto {
            if !m.assentamentos.is_empty() {
                return m
                    .assentamentos
                    .iter()
                    .map(|a| Assentamento {
                        nome: a.nome.clone(),
                        tipo: a.tipo.clone(),
                        terreno: a.terreno.clone(),
                        centro_x: a.centro_x + deslocamento[0] as f64,
                        centro_z: a.centro_z + deslocamento[2] as f64,
                        cota_base_m: a.cota_base_m + deslocamento[1] as f64,
                        raio_m: if a.raio_m > 0.0 { a.raio_m } else { 60.0 },
                        objetos: a.objetos,
                        casas: a.casas,
                        depth: a.depth,
                        pai: a.pai,
                    })
                    .collect();
            }
        }
        let grupos = self.lod0.grupos_info();
        let nomeados: Vec<&GrupoCidade> = grupos
            .iter()
            .filter(|g| g.nome.starts_with("assentamento_"))
            .collect();
        if !nomeados.is_empty() {
            return nomeados
                .iter()
                .map(|g| {
                    let tipo = g
                        .nome
                        .strip_prefix("assentamento_")
                        .and_then(|resto| resto.split_once('_'))
                        .map(|(_, tipo)| tipo.to_string())
                        .unwrap_or_else(|| "assentamento".to_string());
                    Assentamento {
                        nome: g.nome.clone(),
                        tipo,
                        terreno: None,
                        centro_x: (g.centro[0] + deslocamento[0]) as f64,
                        centro_z: (g.centro[2] + deslocamento[2]) as f64,
                        cota_base_m: (g.min[1] + deslocamento[1]) as f64,
                        raio_m: g.raio_m as f64,
                        objetos: None,
                        casas: None,
                        depth: None,
                        pai: None,
                    }
                })
                .collect();
        }
        let centro = self.lod0.centro_local();
        let tamanho = self.lod0.tamanho();
        vec![Assentamento {
            nome: "cidade".to_string(),
            tipo: "cidade".to_string(),
            terreno: None,
            centro_x: (centro[0] + deslocamento[0]) as f64,
            centro_z: (centro[2] + deslocamento[2]) as f64,
            cota_base_m: (self.lod0.min[1] + deslocamento[1]) as f64,
            raio_m: (((tamanho[0] * 0.5).powi(2) + (tamanho[2] * 0.5).powi(2)).sqrt()
                as f64)
                .max(30.0),
            objetos: None,
            casas: None,
            depth: None,
            pai: None,
        }]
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
            "cidade Marduk {}: {} vertices, {} triangulos, {} materiais, {} grupos, tamanho {:.0}x{:.0}x{:.0} m, degenerados {}, sem normal {}, LOD1 {}, materiais desconhecidos {:?}",
            c.origem.display(),
            c.vertices.len(),
            c.triangulos.len(),
            c.materiais.iter().filter(|m| m.triangulos > 0).count(),
            c.grupos_info().len(),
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
/// leque, indice positivo ou negativo, `o` e `g` guardados por
/// triangulo para culling e LOD por assentamento, `usemtl` e
/// `mtllib` ao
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
    // Grupos `o` e `g` na ordem da primeira aparicao. Nome
    // repetido volta ao mesmo grupo, para o culling tratar
    // o assentamento inteiro como uma faixa so.
    let mut grupos: Vec<String> = Vec::new();
    let mut grupo_atual: Option<usize> = None;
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
            Some("o") | Some("g") => {
                let nome = if f.len() >= 2 {
                    f[1..].join(" ")
                } else {
                    String::new()
                };
                grupo_atual = Some(match grupos.iter().position(|g| g == &nome) {
                    Some(i) => i,
                    None => {
                        grupos.push(nome);
                        grupos.len() - 1
                    }
                });
            }
            Some("usemtl") if f.len() >= 2 => {
                material_atual = Some(garantir_material(f[1], &mut materiais, &cores_mtl));
            }
            Some("f") => {
                if f.len() < 4 {
                    return Err(format!("OBJ linha {linha_n}: face com menos de 3 vertices"));
                }
                let grupo = match grupo_atual {
                    Some(g) => g,
                    None => {
                        let g = match grupos.iter().position(|g| g.is_empty()) {
                            Some(i) => i,
                            None => {
                                grupos.push(String::new());
                                grupos.len() - 1
                            }
                        };
                        grupo_atual = Some(g);
                        g
                    }
                };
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
                        grupo,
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
        grupos,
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
    let grupos_todos = pacote.lod0.grupos_info();
    let grupos_caminho = grupos_todos
        .iter()
        .filter(|g| g.nome.starts_with("caminho_"))
        .count();
    if !m.assentamentos.is_empty() {
        let grupos = &grupos_todos;
        let nomeados = grupos
            .iter()
            .filter(|g| g.nome.starts_with("assentamento_"))
            .count();
        linhas.push(format!(
            "manifesto assentamentos {} contra grupos nomeados da malha {}: {}, capital {} ({}) centro ({:.0}, {:.0}) cota {:.1} m raio {:.0} m",
            m.assentamentos.len(),
            nomeados,
            if m.assentamentos.len() == nomeados {
                "confere"
            } else {
                "DIVERGE, culling segue os grupos da malha e teleporte segue o manifesto"
            },
            m.assentamentos[0].nome,
            m.assentamentos[0].tipo,
            m.assentamentos[0].centro_x,
            m.assentamentos[0].centro_z,
            m.assentamentos[0].cota_base_m,
            m.assentamentos[0].raio_m,
        ));
    }
    if grupos_caminho > 0 {
        linhas.push(format!(
            "grupos caminho_* da rede na malha: {grupos_caminho}"
        ));
    }
    if m.ligacoes_caminhos.is_some() || !pacote.zonas_limpeza.is_empty() {
        linhas.push(format!(
            "rede de caminhos Marduk: {:?} ligacoes, {:?} extras entre vilas, {:?} pontes estruturais, depth maximo {:?}, todos ligados {:?}, {} zonas de limpeza de arvore lidas: {}",
            m.ligacoes_caminhos,
            m.extras_vilas,
            m.pontes_estruturais,
            m.depth_maximo,
            m.todos_ligados,
            pacote.zonas_limpeza.len(),
            if m.zonas_limpeza_arvores
                .map(|v| v == pacote.zonas_limpeza.len() as i64)
                .unwrap_or(true)
            {
                "confere"
            } else {
                "DIVERGE"
            }
        ));
    }
    if let Some(t) = m.maior_transposicao_m2 {
        linhas.push(format!(
            "manifesto maior transposicao {t} m2, conectados {:?} de {:?}",
            m.conectados, m.total_conectividade
        ));
    }
    linhas
}

/// Resolve o caminho pedido para o OBJ da cidade. Aceita a
/// pasta do gerador, a pasta `saida`, `cidade.obj` direto,
/// `cidade-lod1.obj` resolvendo o `cidade.obj` irmao,
/// `cidade.bin` resolvendo o `cidade.obj` ao lado dele, o
/// caso de Mateus em 2026-12-29 que selecionou o `.bin` da
/// cidade e nao achou a cidade no 3D, e `manifesto.json`
/// resolvendo o OBJ ao lado. Arquivo existente de outra
/// extensao segue como OBJ, igual antes. Sem achar, erro
/// claro nomeando o que foi tentado, nunca cidade sumida em
/// silencio.
pub fn resolver_obj_cidade(caminho: &Path) -> Result<PathBuf, String> {
    let mut tentados: Vec<PathBuf> = Vec::new();
    let tentar = |candidato: PathBuf, tentados: &mut Vec<PathBuf>| -> Option<PathBuf> {
        if candidato.is_file() {
            Some(candidato)
        } else {
            if !tentados.contains(&candidato) {
                tentados.push(candidato);
            }
            None
        }
    };
    if caminho.is_dir() {
        if let Some(obj) = tentar(caminho.join("cidade.obj"), &mut tentados) {
            return Ok(obj);
        }
        if let Some(obj) = tentar(caminho.join("saida").join("cidade.obj"), &mut tentados) {
            return Ok(obj);
        }
        if let Some(obj) = tentar(caminho.join("cidade-lod1.obj"), &mut tentados) {
            return Ok(obj);
        }
        if let Some(obj) = tentar(
            caminho.join("saida").join("cidade-lod1.obj"),
            &mut tentados,
        ) {
            return Ok(obj);
        }
    } else {
        let pasta = caminho
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let extensao = caminho
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let tronco = caminho
            .file_stem()
            .map(|t| t.to_string_lossy().to_string())
            .unwrap_or_else(|| "cidade".to_string());
        match extensao.as_str() {
            "obj" => {
                if let Some(base) = tronco.strip_suffix("-lod1") {
                    if let Some(obj) = tentar(pasta.join(format!("{base}.obj")), &mut tentados) {
                        return Ok(obj);
                    }
                }
                if caminho.is_file() {
                    return Ok(caminho.to_path_buf());
                }
                tentados.push(caminho.to_path_buf());
            }
            "bin" | "json" => {
                if let Some(obj) = tentar(pasta.join("cidade.obj"), &mut tentados) {
                    return Ok(obj);
                }
                if extensao == "bin" {
                    if let Some(obj) = tentar(pasta.join(format!("{tronco}.obj")), &mut tentados)
                    {
                        return Ok(obj);
                    }
                }
                if let Some(obj) = tentar(pasta.join("saida").join("cidade.obj"), &mut tentados) {
                    return Ok(obj);
                }
                if let Some(obj) = tentar(pasta.join("cidade-lod1.obj"), &mut tentados) {
                    return Ok(obj);
                }
            }
            _ => {
                if caminho.is_file() {
                    return Ok(caminho.to_path_buf());
                }
                tentados.push(caminho.to_path_buf());
                if let Some(obj) = tentar(pasta.join("cidade.obj"), &mut tentados) {
                    return Ok(obj);
                }
            }
        }
    }
    Err(format!(
        "cidade do Marduk nao encontrada a partir de {}: tentei {:?}. Aceito pasta do gerador, pasta saida, cidade.obj, cidade-lod1.obj, cidade.bin com cidade.obj ao lado e manifesto.json com cidade.obj ao lado",
        caminho.display(),
        tentados
            .iter()
            .map(|t| t.display().to_string())
            .collect::<Vec<_>>()
    ))
}

/// Carrega o pacote da cidade a partir de qualquer caminho
/// que `resolver_obj_cidade` aceita. LOD1 e manifesto sao
/// procurados ao lado do OBJ resolvido, manifesto tambem na
/// pasta mae, para `saida/cidade.obj` com manifesto na raiz
/// do gerador. A conferencia declara a resolucao quando o
/// caminho pedido nao era o OBJ em si.
pub fn carregar_pacote(caminho: &Path) -> Result<PacoteCidade, String> {
    let obj = resolver_obj_cidade(caminho)?;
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
    let manifesto = [pasta.join("manifesto.json")]
        .into_iter()
        .chain(pasta.parent().map(|mae| mae.join("manifesto.json")))
        .find(|c| c.is_file())
        .map(|c| ler_manifesto(&c))
        .transpose()?;
    let zonas_limpeza = ler_limpeza_arvores(&pasta.join("limpeza-arvores.csv"))?;
    let mut pacote = PacoteCidade {
        lod0,
        lod1,
        manifesto,
        zonas_limpeza,
        conferencia: Vec::new(),
    };
    pacote.conferencia = conferir_manifesto(&pacote);
    if caminho != obj.as_path() {
        pacote.conferencia.insert(
            0,
            format!(
                "caminho pedido {} resolvido para {}",
                caminho.display(),
                obj.display()
            ),
        );
    }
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

/// Cidade sintetica de varios assentamentos do contrato
/// novo, para o smoke: tres grupos `assentamento_<i>_<tipo>`
/// na mesma ordem no LOD0 e no LOD1, manifesto com a lista
/// `assentamentos` capital primeiro e centro do mundo igual
/// ao da capital, coordenadas `mundo_enki`. O pacote e
/// carregado pelo `cidade.bin` ao lado, o caminho que Mateus
/// selecionou, provando a resolucao para o `cidade.obj`
/// irmao. O `.bin` daqui e so marcador da fixture, nao e
/// binario do Marduk nem do Enki. Nao e saida do gerador,
/// so fixture declarada.
pub fn fixture_cidade_assentamentos(pasta: &Path) -> Result<PacoteCidade, String> {
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("cidade.mtl"),
        "newmtl parede\nKd 0.9 0.7 0.5\nnewmtl telhado\nKd 0.6 0.3 0.2\n",
    )
    .map_err(|e| e.to_string())?;
    // Capital em (1000, 1000) cota 50, vila em (4000, 1500)
    // cota 70, aldeia em (7000, 6000) cota 90. Cada grupo:
    // quad de chao em leque, dois triangulos, mais telhado.
    std::fs::write(
        pasta.join("cidade.obj"),
        "mtllib cidade.mtl\n\
         o assentamento_0_capital\n\
         v 940 50 940\nv 1060 50 940\nv 1060 50 1060\nv 940 50 1060\n\
         v 970 50 970\nv 1030 50 970\nv 1000 78 1000\n\
         vn 0 1 0\n\
         usemtl parede\nf 1//1 2//1 3//1 4//1\n\
         usemtl telhado\nf 5 6 7\n\
         o assentamento_1_vila\n\
         v 3960 70 1460\nv 4040 70 1460\nv 4040 70 1540\nv 3960 70 1540\n\
         v 3980 70 1480\nv 4020 70 1480\nv 4000 88 1500\n\
         usemtl parede\nf 8//1 9//1 10//1 11//1\n\
         usemtl telhado\nf 12 13 14\n\
         g assentamento_2_aldeia\n\
         v 6970 90 5970\nv 7030 90 5970\nv 7030 90 6030\nv 6970 90 6030\n\
         v 6985 90 5985\nv 7015 90 5985\nv 7000 104 6000\n\
         usemtl parede\nf 15//1 16//1 17//1 18//1\n\
         usemtl telhado\nf 19 20 21\n\
         o caminho_0_1_depth1\n\
         v 1000 52 1000\nv 4000 72 1500\nv 4000 72 1510\nv 1000 52 1010\n\
         usemtl parede\nf 22//1 23//1 24//1 25//1\n",
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("cidade-lod1.obj"),
        "mtllib cidade.mtl\n\
         o assentamento_0_capital\n\
         v 940 50 940\nv 1060 50 940\nv 1000 78 1000\n\
         vn 0 1 0\n\
         usemtl parede\nf 1//1 2//1 3//1\n\
         o assentamento_1_vila\n\
         v 3960 70 1460\nv 4040 70 1460\nv 4000 88 1500\n\
         usemtl parede\nf 4//1 5//1 6//1\n\
         g assentamento_2_aldeia\n\
         v 6970 90 5970\nv 7030 90 5970\nv 7000 104 6000\n\
         usemtl parede\nf 7//1 8//1 9//1\n\
         o caminho_0_1_depth1\n\
         v 1000 52 1000\nv 4000 72 1500\nv 4000 72 1510\nv 1000 52 1010\n\
         usemtl parede\nf 10//1 11//1 12//1 13//1\n",
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("manifesto.json"),
        "{\"semente\":7,\"objetos\":30,\"casas\":12,\"vertices\":25,\"triangulos\":11,\"triangulos_lod1\":5,\
         \"coordenadas\":\"mundo_enki\",\"centro_mundo_x\":1000,\"centro_mundo_z\":1000,\"cota_base_m\":50,\
         \"mundo_arquivo\":\"mundo-fixture.bin\",\"mundo_chave\":\"ab54a98ceb1f0ad2\",\
         \"mundo_grade\":8100,\"mundo_m\":12000,\"mar_m\":0,\
         \"assentamentos\":[\
         {\"nome\":\"Capital Fixture\",\"tipo\":\"capital\",\"terreno\":\"planicie\",\"centro_mundo_x\":1000,\"centro_mundo_z\":1000,\"cota_base_m\":50,\"raio_m\":120,\"objetos\":18,\"casas\":7,\"depth\":0,\"pai\":null},\
         {\"nome\":\"Vila Fixture\",\"tipo\":\"vila\",\"terreno\":\"colina\",\"centro_mundo_x\":4000,\"centro_mundo_z\":1500,\"cota_base_m\":70,\"raio_m\":80,\"objetos\":8,\"casas\":3,\"depth\":1,\"pai\":0},\
         {\"nome\":\"Aldeia Fixture\",\"tipo\":\"aldeia\",\"terreno\":\"mata\",\"centro_mundo_x\":7000,\"centro_mundo_z\":6000,\"cota_base_m\":90,\"raio_m\":50,\"objetos\":4,\"casas\":2,\"depth\":2,\"pai\":1}],\
         \"rede_caminhos\":{\"ligacoes\":2,\"extras_vilas\":0,\"pontes_estruturais\":1,\"zonas_limpeza_arvores\":2,\"todos_ligados\":true,\"depth_maximo\":2}}",
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(
        pasta.join("limpeza-arvores.csv"),
        "tipo,x,z,raio_ou_largura,x1,z1\ncirculo,1000,1000,60,,\nsegmento,1000,1000,12,4000,1500\n",
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(pasta.join("cidade.bin"), b"fixture eet, nao e binario do marduk\n")
        .map_err(|e| e.to_string())?;
    carregar_pacote(&pasta.join("cidade.bin"))
}

/// Decisao com histerese de dez por cento nas fronteiras de
/// LOD e culling: andar sobre a linha dos 700 m nao alterna
/// malha quadro a quadro. Sem decisao anterior vale a pura.
pub fn decisao_grupo_histerese(
    distancia_centro_m: f32,
    raio_m: f32,
    far_m: f32,
    tem_lod1: bool,
    tem_grupos: bool,
    anterior: Option<usize>,
) -> Option<usize> {
    let pura = decisao_grupo(distancia_centro_m, raio_m, far_m, tem_lod1, tem_grupos);
    let Some(anterior) = anterior else { return pura };
    let borda = (distancia_centro_m - raio_m.max(0.0)).max(0.0);
    let referencia = if tem_grupos { borda } else { distancia_centro_m };
    match (anterior, pura) {
        (0, Some(1)) if referencia <= DISTANCIA_LOD1_M * 1.10 => Some(0),
        (1, Some(0)) if referencia >= DISTANCIA_LOD1_M * 0.90 => Some(1),
        _ => pura,
    }
}
