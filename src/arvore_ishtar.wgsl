// Textura da Ishtar no modelo de arvore da Haruna. Escopo
// estrito: so textura. Geometria dela inteira, tronco, galho,
// folhinha assada e tufo de folha do gerador modular dela,
// mesma variante, idade, semente e escala do set_props dela.
// Madeira recebe casca, folhinha e tufo recebem folha com alfa
// e copa, tinta forte por especie, variacao por instancia,
// sombra do terreno e luz somada por sol.

struct Cam {
  view_proj: mat4x4<f32>,
  eye: vec4<f32>,
  // tempo, lado do mundo, numero de sois, modo 0 malha 1 tufo
  params: vec4<f32>,
  sois: array<vec4<f32>, 4>,
  sois_cor: array<vec4<f32>, 4>,
  // densidade da nevoa do terreno dela em x
  extra: vec4<f32>,
};
@group(0) @binding(0) var<uniform> cam: Cam;
@group(0) @binding(1) var tex_copa: texture_2d<f32>;
@group(0) @binding(2) var tex_copa_normal: texture_2d<f32>;
@group(0) @binding(3) var tex_folha: texture_2d<f32>;
@group(0) @binding(4) var tex_tronco: texture_2d<f32>;
@group(0) @binding(5) var tex_tronco_normal: texture_2d<f32>;
@group(0) @binding(6) var tex_sombra: texture_2d<f32>;
@group(0) @binding(7) var amost: sampler;

struct Instancia {
  pos_rot: vec4<f32>,
  // escala, semente, variacao, altura do modelo
  dados: vec4<f32>,
  tinta_copa: vec4<f32>,
  tinta_tronco: vec4<f32>,
};
@group(1) @binding(0) var<storage, read> instancias: array<Instancia>;
@group(1) @binding(1) var<storage, read> mats_tufo: array<mat4x4<f32>>;

// Vertice dela: posicao, normal e parte anotada pelo marcador
// wood dela, 0 madeira, 1 folhinha assada, 2 tufo de folha.
struct VIn {
  @location(0) pos: vec3<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) parte: f32,
};

struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) wp: vec3<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) local_m: vec3<f32>,
  @location(3) nrm_local: vec3<f32>,
  @location(4) parte: f32,
  @location(5) tinta_copa: vec3<f32>,
  @location(6) tinta_tronco: vec3<f32>,
  @location(7) semente: f32,
  @location(8) variacao: f32,
  @location(9) altura_rel: f32,
};

@vertex
fn vs(i: VIn, @builtin(instance_index) ii: u32) -> VOut {
  var o: VOut;
  var indice = ii;
  var local = i.pos;
  var nrm = i.nrm;
  if (cam.params.w > 0.5) {
    let nt = max(arrayLength(&mats_tufo), 1u);
    indice = ii / nt;
    let m = mats_tufo[ii % nt];
    local = (m * vec4<f32>(i.pos, 1.0)).xyz;
    nrm = normalize((m * vec4<f32>(i.nrm, 0.0)).xyz);
  }
  let inst = instancias[indice];
  let escala = inst.dados.x;
  // Rotacao e escala iguais as do props dela.
  let a = inst.pos_rot.w;
  let ca = cos(a);
  let sa = sin(a);
  let girado = vec3<f32>(
    local.x * ca + local.z * sa,
    local.y,
    -local.x * sa + local.z * ca,
  );
  let wp = girado * escala + inst.pos_rot.xyz;
  o.clip = cam.view_proj * vec4<f32>(wp, 1.0);
  o.wp = wp;
  o.nrm = normalize(vec3<f32>(
    nrm.x * ca + nrm.z * sa,
    nrm.y,
    -nrm.x * sa + nrm.z * ca,
  ));
  o.local_m = local * escala;
  o.nrm_local = normalize(nrm);
  o.parte = i.parte;
  o.tinta_copa = inst.tinta_copa.rgb;
  o.tinta_tronco = inst.tinta_tronco.rgb;
  o.semente = inst.dados.y;
  o.variacao = inst.dados.z;
  o.altura_rel = clamp(local.y / max(inst.dados.w, 0.1), 0.0, 1.2);
  return o;
}

// Projecao pela face dominante da normal local: textura em
// metros do modelo, escala legivel de perto sem esticar.
fn uv_local(p: vec3<f32>, n: vec3<f32>, frequencia: f32, desloc: vec2<f32>) -> vec2<f32> {
  let an = abs(n);
  var uv: vec2<f32>;
  if (an.x >= an.y && an.x >= an.z) {
    uv = p.zy;
  } else if (an.y >= an.z) {
    uv = p.xz;
  } else {
    uv = p.xy;
  }
  return uv * frequencia + desloc;
}

fn luz(n: vec3<f32>, wp: vec3<f32>, translucidez: f32) -> vec3<f32> {
  let uv_sombra = clamp(wp.xz / max(cam.params.y, 1.0), vec2<f32>(0.0), vec2<f32>(1.0));
  let sombra = textureSampleLevel(tex_sombra, amost, uv_sombra, 0.0).r;
  var total = mix(vec3<f32>(0.13, 0.20, 0.10), vec3<f32>(0.30, 0.40, 0.48),
                  n.y * 0.5 + 0.5);
  let v = normalize(cam.eye.xyz - wp);
  let n_sois = i32(cam.params.z + 0.5);
  for (var k = 0; k < 4; k++) {
    if (k >= n_sois) { break; }
    let l = normalize(cam.sois[k].xyz);
    let peso = cam.sois[k].w * sombra;
    let difusa = max(dot(n, l), 0.0);
    let atras = pow(max(dot(-l, v), 0.0), 3.0) * translucidez;
    total += cam.sois_cor[k].rgb * peso * (difusa * 1.02 + atras * 0.34);
  }
  return total;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
  let dcam = distance(i.wp, cam.eye.xyz);
  let perto = exp(-dcam / 260.0);
  // LOD de textura por distancia: mip explicito permite pular
  // amostras caras longe sem derivada em fluxo nao uniforme.
  let lod_tex = clamp(log2(max(dcam, 1.0) / 45.0), 0.0, 8.0);
  var albedo: vec3<f32>;
  var n = normalize(i.nrm);
  var translucidez = 0.0;
  if (i.parte > 0.5) {
    // Folhinha e tufo dela: folha com alfa em escala de folha,
    // copa em escala de aglomerado por baixo, tinta da especie
    // modulada pela luminancia para outono e pinheiro lerem.
    let desloc = vec2<f32>(i.semente * 7.0, i.semente * 3.0);
    let uv_folha = uv_local(i.local_m, i.nrm_local, 0.85, desloc);
    let uv_copa = uv_local(i.local_m, i.nrm_local, 0.32, desloc * 1.7);
    let copa = textureSampleLevel(tex_copa, amost, uv_copa, lod_tex).rgb;
    var tex = copa;
    if (dcam < 240.0) {
      let folha = textureSampleLevel(tex_folha, amost, uv_folha, lod_tex);
      // Recorte pelo alfa so de perto, onde a folha dela le.
      // Longe sem discard: early-z volta e a copa fecha.
      if (folha.a < 0.35) {
        discard;
      }
      tex = mix(copa, folha.rgb, 0.62);
    }
    let lum = dot(tex, vec3<f32>(0.299, 0.587, 0.114));
    albedo = mix(tex, i.tinta_copa * (0.34 + 1.38 * lum), 0.74);
    albedo *= 0.82 + 0.36 * i.variacao;
    if (dcam < 240.0) {
      let ntex = textureSampleLevel(tex_copa_normal, amost, uv_copa, lod_tex).rgb * 2.0 - vec3<f32>(1.0);
      n = normalize(n + (ntex - vec3<f32>(0.0, 0.0, 1.0)) * 0.38 * perto);
    }
    // Sombra interna: folhagem baixa da copa mais escura.
    albedo *= 0.58 + 0.58 * clamp(i.altura_rel, 0.0, 1.0);
    translucidez = 0.45;
  } else {
    // Madeira dela: casca em escala de tronco, listra ao longo
    // do eixo pela projecao local, normal da casca de perto.
    let desloc = vec2<f32>(i.semente * 5.0, 0.0);
    let uv = uv_local(i.local_m, i.nrm_local, 0.55, desloc);
    let casca = textureSampleLevel(tex_tronco, amost, uv, lod_tex).rgb;
    let lum = dot(casca, vec3<f32>(0.299, 0.587, 0.114));
    albedo = mix(casca, i.tinta_tronco * (0.28 + 1.48 * lum), 0.70);
    if (dcam < 240.0) {
      let ntex = textureSampleLevel(tex_tronco_normal, amost, uv, lod_tex).rgb * 2.0 - vec3<f32>(1.0);
      n = normalize(n + (ntex - vec3<f32>(0.0, 0.0, 1.0)) * 0.50 * perto);
    }
  }
  var col = albedo * luz(n, i.wp, translucidez);
  let fog = 1.0 - exp(-pow(dcam * cam.extra.x, 1.7));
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
  let cor_nevoa = clamp(vec3<f32>(0.58, 0.65, 0.74)
    + vec3<f32>(1.0, 0.88, 0.62) * fase_hg * 0.55, vec3<f32>(0.0), vec3<f32>(0.85));
  col = mix(col, cor_nevoa, clamp(fog, 0.0, 0.92));
  return vec4<f32>(col, 1.0);
}
