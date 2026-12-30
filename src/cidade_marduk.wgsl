// Cidade do Marduk no passe proprio do EET, sobre o mundo do
// Enki: textura procedural da Ishtar por material do MTL, tinta
// Kd do MTL por cima, luz somada por sol, sombra do terreno,
// especular pelo brilho do material e nevoa do terreno com fase
// Henyey-Greenstein, igual as arvores. Geometria e do Marduk,
// sem copia e sem mexer no render dela.

struct Cam {
  view_proj: mat4x4<f32>,
  eye: vec4<f32>,
  // tempo, lado do mundo, numero de sois, lod desenhado
  params: vec4<f32>,
  sois: array<vec4<f32>, 4>,
  sois_cor: array<vec4<f32>, 4>,
  // densidade da nevoa do terreno dela em x
  extra: vec4<f32>,
};
@group(0) @binding(0) var<uniform> cam: Cam;
@group(0) @binding(1) var tex_cor: texture_2d_array<f32>;
@group(0) @binding(2) var tex_normal: texture_2d_array<f32>;
@group(0) @binding(3) var tex_sombra: texture_2d<f32>;
@group(0) @binding(4) var amost: sampler;

// Vertice preparado pelo leitor: posicao ja transposta para o
// mundo, normal, tinta Kd, camada da textura da Ishtar, escala
// de UV em repeticoes por metro e brilho especular.
struct VIn {
  @location(0) pos: vec3<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) kd: vec3<f32>,
  @location(3) dados: vec3<f32>,
};

struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) wp: vec3<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) kd: vec3<f32>,
  @location(3) dados: vec3<f32>,
};

@vertex
fn vs(i: VIn) -> VOut {
  var o: VOut;
  o.clip = cam.view_proj * vec4<f32>(i.pos, 1.0);
  o.wp = i.pos;
  o.nrm = normalize(i.nrm);
  o.kd = i.kd;
  o.dados = i.dados;
  return o;
}

// Projecao pela face dominante da normal, UV em metros do
// mundo: parede, telhado e chao da cidade leem textura sem
// esticar e sem UV no OBJ, que o Marduk nao entrega.
fn uv_mundo(p: vec3<f32>, n: vec3<f32>, escala: f32) -> vec2<f32> {
  let an = abs(n);
  var uv: vec2<f32>;
  if (an.x >= an.y && an.x >= an.z) {
    uv = p.zy;
  } else if (an.y >= an.z) {
    uv = p.xz;
  } else {
    uv = p.xy;
  }
  return uv * escala;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
  let dcam = distance(i.wp, cam.eye.xyz);
  let perto = exp(-dcam / 300.0);
  let camada = i32(i.dados.x + 0.5);
  let uv = uv_mundo(i.wp, i.nrm, i.dados.y);
  let tex = textureSample(tex_cor, amost, uv, camada).rgb;
  let lum = dot(tex, vec3<f32>(0.299, 0.587, 0.114));
  // Tinta do MTL manda na cor, textura da Ishtar manda no
  // relevo: mistura declarada, azul e ouro nao viram pedra cinza.
  // Chao claro nao estoura: albedo limitado abaixo de 1 e luz
  // difusa contida, rua e praca leem terra e pedra, nao branco.
  var albedo = clamp(mix(tex, i.kd * (0.30 + 1.05 * lum), 0.72), vec3<f32>(0.0), vec3<f32>(0.88));
  var n = normalize(i.nrm);
  let ntex = textureSample(tex_normal, amost, uv, camada).rgb * 2.0 - vec3<f32>(1.0);
  n = normalize(n + (ntex - vec3<f32>(0.0, 0.0, 1.0)) * 0.35 * perto);
  // Sombra do terreno dela por celula, igual as arvores.
  let uv_sombra = clamp(i.wp.xz / max(cam.params.y, 1.0), vec2<f32>(0.0), vec2<f32>(1.0));
  let sombra = textureSample(tex_sombra, amost, uv_sombra).r;
  var luz = mix(vec3<f32>(0.18, 0.22, 0.26), vec3<f32>(0.38, 0.46, 0.58),
                n.y * 0.5 + 0.5);
  let vista = normalize(cam.eye.xyz - i.wp);
  let brilho = i.dados.z;
  let n_sois = i32(cam.params.z + 0.5);
  for (var k = 0; k < 4; k++) {
    if (k >= n_sois) { break; }
    let l = normalize(cam.sois[k].xyz);
    let peso = cam.sois[k].w * sombra;
    let difusa = max(dot(n, l), 0.0);
    let meio = normalize(l + vista);
    let especular = pow(max(dot(n, meio), 0.0), mix(8.0, 90.0, brilho)) * brilho;
    luz += cam.sois_cor[k].rgb * peso * (difusa * 0.78 + especular * difusa * 1.1);
  }
  var col = albedo * luz;
  col = col / (vec3<f32>(1.0) + col * 0.18);
  let fog = 1.0 - exp(-pow(dcam * cam.extra.x, 1.7));
  var fase_hg = 0.0;
  let vista_fog = normalize(i.wp - cam.eye.xyz);
  for (var k = 0; k < 4; k++) {
    if (k >= n_sois) { break; }
    let mu = dot(normalize(cam.sois[k].xyz), vista_fog);
    let g = 0.55;
    fase_hg += cam.sois[k].w * (1.0 - g * g)
      / pow(max(1.0 + g * g - 2.0 * g * mu, 0.05), 1.5) * 0.055;
  }
  let cor_nevoa = clamp(vec3<f32>(0.58, 0.65, 0.74)
    + vec3<f32>(1.0, 0.88, 0.62) * fase_hg * 0.55, vec3<f32>(0.0), vec3<f32>(0.85));
  col = mix(col, cor_nevoa, clamp(fog, 0.0, 0.92));
  return vec4<f32>(col, 1.0);
}
