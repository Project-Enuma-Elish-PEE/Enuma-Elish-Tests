// Passe de ceu proprio do EET com a base verdadeira da camera,
// correcao da deformacao ao olhar para cima relatada por Mateus
// em 2026-12-29. Desenha so onde a profundidade ainda e 1.
//
// Ceu dinamico em HD, correcao seguinte de Mateus: panorama
// sempre 1024x512 com mipmaps, dois panoramas misturados suave
// no shader ao longo da transicao, sem salto seco entre
// geracoes, e veu de nuvem animado por quadro com vento entre
// uma geracao e outra. Cores fortes do panorama intactas, veu
// branco e azul vivo por cima, apresentacao declarada.

struct Cam {
  fwd: vec4<f32>,
  right: vec4<f32>,
  up: vec4<f32>,
  // tan(fov/2), aspecto, nevoa horizonte, mistura transicao
  params: vec4<f32>,
  // tempo real, vento x, vento z, forca do veu
  extra: vec4<f32>,
};
@group(0) @binding(0) var<uniform> cam: Cam;
@group(0) @binding(1) var ceu_atual: texture_2d<f32>;
@group(0) @binding(2) var ceu_smp: sampler;
@group(0) @binding(3) var ceu_novo: texture_2d<f32>;

struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) ndc: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
  var p = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>(3.0, -1.0),
    vec2<f32>(-1.0, 3.0),
  );
  var o: VOut;
  o.clip = vec4<f32>(p[i], 1.0, 1.0);
  o.ndc = p[i];
  return o;
}

fn hash(p: vec2<f32>) -> f32 {
  let q = fract(p * vec2<f32>(123.34, 456.21));
  let r = q + dot(q, q + 45.32);
  return fract(r.x * r.y);
}

fn ruido(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  return mix(
    mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), u.x),
    mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), u.x),
    u.y,
  );
}

fn fbm(p: vec2<f32>) -> f32 {
  var soma = 0.0;
  var amp = 0.55;
  var q = p;
  for (var k = 0; k < 4; k++) {
    soma += amp * ruido(q);
    q = q * 2.13 + vec2<f32>(17.3, 9.1);
    amp *= 0.5;
  }
  return soma;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
  let fwd = normalize(cam.fwd.xyz);
  let right = normalize(cam.right.xyz);
  let up = normalize(cam.up.xyz);
  let dir = normalize(fwd
    + right * (i.ndc.x * cam.params.x * cam.params.y)
    + up * (i.ndc.y * cam.params.x));
  let u = atan2(dir.z, dir.x) / (2.0 * 3.14159265) + 0.5;
  let v = acos(clamp(dir.y, -1.0, 1.0)) / 3.14159265;
  let uv = vec2<f32>(u, v);
  // Fora da transicao amostra so o panorama vigente. A
  // mistura e uniforme, entao o ramo nao quebra derivada.
  let mistura = clamp(cam.params.w, 0.0, 1.0);
  var col: vec3<f32>;
  if (mistura <= 0.0) {
    col = textureSample(ceu_atual, ceu_smp, uv).rgb;
  } else if (mistura >= 1.0) {
    col = textureSample(ceu_novo, ceu_smp, uv).rgb;
  } else {
    col = mix(textureSample(ceu_atual, ceu_smp, uv).rgb,
              textureSample(ceu_novo, ceu_smp, uv).rgb, mistura);
  }
  // Veu de nuvem andando continuo entre geracoes: projecao no
  // plano da camada, deriva pelo vento e tempo real, forma
  // mudando com fbm em duas escalas. Alfa baixo, cor forte.
  let plano = dir.xz / (abs(dir.y) + 0.38);
  let deriva = cam.extra.yz * cam.extra.x * 0.016;
  let forma = fbm(plano * 1.35 - deriva + fbm(plano * 0.7 - deriva * 0.6) * 1.4);
  let acima = smoothstep(-0.03, 0.20, dir.y);
  let alfa = smoothstep(0.58, 0.92, forma) * 0.12 * acima * cam.extra.w;
  let veu = mix(vec3<f32>(0.42, 0.58, 0.94), vec3<f32>(0.88, 0.90, 0.92), forma);
  col = mix(col, veu, alfa);
  // Cor forte declarada da apresentacao: saturacao sobe sem
  // inventar fenomeno, para ceu nublado nao virar parede
  // cinza uniforme, foto de Mateus em 2026-12-29.
  let luma = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
  col = clamp(mix(vec3<f32>(luma), col, 1.30), vec3<f32>(0.0), vec3<f32>(1.0));
  // Nevoa de horizonte leve e azul viva, panorama intacto.
  let hz = 1.0 - smoothstep(-0.02, 0.22, dir.y);
  col = mix(col, vec3<f32>(0.34, 0.57, 0.94), hz * cam.params.z);
  // Sem frag_depth: o clip ja nasce em z igual a 1 e o
  // teste Equal so pinta onde nao ha geometria. Escrever
  // profundidade desligava o early-z sem mudar o quadro.
  return vec4<f32>(col, 1.0);
}
