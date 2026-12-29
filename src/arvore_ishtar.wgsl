// Arvores 3D do EET com material da Ishtar. O scatter e o modelo
// de especie sao do Enki; sem gancho de textura externa no render
// dela, o EET desenha as arvores em passe proprio instanciado e
// nao passa arvore para o set_props dela. Copa, folha e tronco
// vem do nucleo Fortran da Ishtar, cor e normal. Luz somada por
// sol, sombra do terreno amostrada do mapa da Ishtar, vento leve
// na copa e nevoa igual a da agua.

struct Cam {
  view_proj: mat4x4<f32>,
  eye: vec4<f32>,
  // tempo em x, lado do mundo em y, numero de sois em z
  params: vec4<f32>,
  sois: array<vec4<f32>, 4>,
  sois_cor: array<vec4<f32>, 4>,
};
@group(0) @binding(0) var<uniform> cam: Cam;
@group(0) @binding(1) var tex_copa: texture_2d<f32>;
@group(0) @binding(2) var tex_copa_normal: texture_2d<f32>;
@group(0) @binding(3) var tex_folha: texture_2d<f32>;
@group(0) @binding(4) var tex_tronco: texture_2d<f32>;
@group(0) @binding(5) var tex_tronco_normal: texture_2d<f32>;
@group(0) @binding(6) var tex_sombra: texture_2d<f32>;
@group(0) @binding(7) var amost: sampler;

// Vertice unitario: posicao, normal, uv e parte, 0 tronco ou
// galho, 1 copa. Instancia: posicao da base, altura, rotacao,
// especie, semente, centro e raio do aglomerado em fracao da
// altura, tinta rgb e variacao.
struct VIn {
  @location(0) pos: vec3<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) uv: vec2<f32>,
  @location(3) parte: f32,
  @location(4) ipos: vec3<f32>,
  @location(5) ialtura: f32,
  @location(6) irot: f32,
  @location(7) iespecie: f32,
  @location(8) isemente: f32,
  @location(9) icentro: vec3<f32>,
  @location(10) iraio: vec3<f32>,
  @location(11) itinta: vec3<f32>,
  @location(12) ivariacao: f32,
};

struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) wp: vec3<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) uv: vec2<f32>,
  @location(3) parte: f32,
  @location(4) tinta: vec3<f32>,
  @location(5) semente: f32,
  @location(6) especie: f32,
  @location(7) altura_rel: f32,
  @location(8) variacao: f32,
};

fn hash1(x: f32) -> f32 {
  return fract(sin(x * 127.1) * 43758.5453);
}

@vertex
fn vs(i: VIn) -> VOut {
  var o: VOut;
  let c = cos(i.irot);
  let s = sin(i.irot);
  var local = i.pos;
  var nrm = i.nrm;
  if (i.parte > 0.5) {
    // Aglomerado de copa: esfera unitaria deslocada pelo ruido da
    // semente, sem gradificacao, e balanco de vento no topo.
    let ruido = hash1(i.isemente * 91.7 + dot(i.pos, vec3<f32>(12.3, 45.6, 78.9)));
    local = i.pos * (0.82 + 0.36 * ruido);
    let tempo = cam.params.x;
    let balanco = sin(tempo * 1.3 + i.isemente * 39.0 + i.ipos.x * 0.05) * 0.012
      + sin(tempo * 2.7 + i.isemente * 71.0) * 0.006;
    local.x += balanco * (i.icentro.y + 0.4);
    local.z += balanco * 0.6 * (i.icentro.y + 0.4);
    let esc = i.ialtura * i.iraio;
    local = vec3<f32>(local.x * esc.x, local.y * esc.y, local.z * esc.z)
      + i.icentro * i.ialtura;
  } else {
    // Tronco e galhos: raio pela especie na instancia, altura
    // inteira, leve curvatura pela semente.
    let esc = vec3<f32>(i.iraio.x, i.ialtura, i.iraio.x);
    local = vec3<f32>(local.x * esc.x, local.y * esc.y, local.z * esc.z);
    local.x += sin(local.y / max(i.ialtura, 0.1) * 2.2 + i.isemente * 17.0)
      * i.ialtura * 0.012 * i.pos.y;
  }
  let girado = vec3<f32>(local.x * c - local.z * s, local.y, local.x * s + local.z * c);
  let wp = i.ipos + girado;
  o.clip = cam.view_proj * vec4<f32>(wp, 1.0);
  o.wp = wp;
  o.nrm = normalize(vec3<f32>(nrm.x * c - nrm.z * s, nrm.y, nrm.x * s + nrm.z * c));
  o.uv = i.uv;
  o.parte = i.parte;
  o.tinta = i.itinta;
  o.semente = i.isemente;
  o.especie = i.iespecie;
  o.altura_rel = clamp(girado.y / max(i.ialtura, 0.1), 0.0, 1.2);
  o.variacao = i.ivariacao;
  return o;
}

fn luz(n: vec3<f32>, wp: vec3<f32>, translucidez: f32) -> vec3<f32> {
  let uv_sombra = clamp(wp.xz / max(cam.params.y, 1.0), vec2<f32>(0.0), vec2<f32>(1.0));
  let sombra = textureSample(tex_sombra, amost, uv_sombra).r;
  // Ambiente de ceu forte e claro, chao esverdeado por baixo.
  var total = mix(vec3<f32>(0.16, 0.22, 0.12), vec3<f32>(0.42, 0.52, 0.66),
                  n.y * 0.5 + 0.5);
  let v = normalize(cam.eye.xyz - wp);
  let n_sois = i32(cam.params.z + 0.5);
  for (var k = 0; k < 4; k++) {
    if (k >= n_sois) { break; }
    let l = normalize(cam.sois[k].xyz);
    let peso = cam.sois[k].w * sombra;
    let difusa = max(dot(n, l), 0.0);
    // Folha translucida: sol atras da copa atravessa um pouco.
    let atras = pow(max(dot(-l, v), 0.0), 3.0) * translucidez;
total += cam.sois_cor[k].rgb * peso * (difusa * 1.15 + atras * 0.55);
  }
  return total;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
  let dcam = distance(i.wp, cam.eye.xyz);
  var albedo: vec3<f32>;
  var n = normalize(i.nrm);
  var translucidez = 0.0;
  if (i.parte > 0.5) {
    // Copa: aglomerado da Ishtar em duas escalas, folha por cima
    // de perto, tinta da especie e variacao por instancia. De
    // longe a segunda escala some e a cor media segura, LOD sem
    // cintilar.
    let uv1 = i.uv * (5.0 + i.variacao * 2.0) + vec2<f32>(i.semente * 7.0, i.semente * 3.0);
    let uv2 = i.uv * 14.0 + vec2<f32>(i.semente * 13.0, i.semente * 5.0);
    let copa = textureSample(tex_copa, amost, uv1).rgb;
    let folha = textureSample(tex_folha, amost, uv2).rgb;
    let perto = exp(-dcam / 260.0);
    var tex = mix(copa, folha, 0.45 * perto + 0.15);
    // Luminancia da textura modula a tinta forte da especie:
    // outono vira laranja de verdade, pinheiro verde escuro,
    // salgueiro verde claro, sem apagar o aglomerado.
    let lum = dot(tex, vec3<f32>(0.299, 0.587, 0.114));
    albedo = mix(tex, i.tinta * (0.45 + 1.25 * lum), 0.72);
    albedo *= 0.82 + 0.36 * i.variacao;
    // Normal do material perturba a esfera de perto.
    let ntex = textureSample(tex_copa_normal, amost, uv1).rgb * 2.0 - vec3<f32>(1.0);
    n = normalize(n + (ntex - vec3<f32>(0.0, 0.0, 1.0)) * 0.35 * perto);
    // Borda irregular: buraco de folha onde a textura e escura e
    // o fragmento esta na silhueta, sem quad chapado.
    let silhueta = 1.0 - abs(dot(n, normalize(cam.eye.xyz - i.wp)));
    if (perto > 0.25 && lum < 0.16 && silhueta > 0.72) {
      discard;
    }
    // Sombra interna da copa: embaixo mais escuro.
    albedo *= 0.62 + 0.55 * clamp(i.altura_rel, 0.0, 1.0);
    translucidez = 0.7;
  } else {
    // Tronco e galho: casca da Ishtar com normal, tinta por
    // especie, bétula clara, pinheiro escuro, palmeira cinzenta.
    let uv = vec2<f32>(i.uv.x * 2.0 + i.semente * 5.0, i.uv.y * 3.0);
    let casca = textureSample(tex_tronco, amost, uv).rgb;
    let lum = dot(casca, vec3<f32>(0.299, 0.587, 0.114));
    albedo = mix(casca, i.tinta * (0.35 + 1.35 * lum), 0.78);
    let perto = exp(-dcam / 180.0);
    let ntex = textureSample(tex_tronco_normal, amost, uv).rgb * 2.0 - vec3<f32>(1.0);
    n = normalize(n + (ntex - vec3<f32>(0.0, 0.0, 1.0)) * 0.45 * perto);
  }
  var col = albedo * luz(n, i.wp, translucidez);
  let fog = 1.0 - exp(-pow(dcam * 0.00022, 1.7));
  var fase_hg = 0.0;
  let vista = normalize(i.wp - cam.eye.xyz);
  let n_sois_f = i32(cam.params.z + 0.5);
  for (var k = 0; k < 4; k++) {
    if (k >= n_sois_f) { break; }
    let mu = dot(normalize(cam.sois[k].xyz), vista);
    let g = 0.55;
    fase_hg += cam.sois[k].w * (1.0 - g * g)
      / pow(max(1.0 + g * g - 2.0 * g * mu, 0.05), 1.5) * 0.055;
  }
  let cor_nevoa = clamp(vec3<f32>(0.46, 0.60, 0.80)
    + vec3<f32>(1.0, 0.88, 0.62) * fase_hg, vec3<f32>(0.0), vec3<f32>(1.0));
  col = mix(col, cor_nevoa, clamp(fog, 0.0, 0.96));
  return vec4<f32>(col, 1.0);
}
