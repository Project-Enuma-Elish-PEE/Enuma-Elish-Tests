// Passe de ceu proprio do EET, correcao da deformacao ao olhar
// para cima relatada por Mateus em 2026-12-29. O sky.wgsl do
// Enki recebe up mundial no uniform e monta right a partir dele,
// entao com pitch alto a base do ceu desencontra da camera e o
// panorama estica, pior perto do zenite. Aqui a direcao sai da
// base verdadeira da camera: right horizontal, up da camera
// perpendicular ao fwd, campo de visao e aspecto do quadro.
// Desenha so onde a profundidade ainda e 1, fundo sem terreno,
// por cima do ceu dela sem alterar o repo do Enki. Panorama
// equiretangular na mesma convencao: u = atan2(z, x)/2pi + 0,5,
// v = acos(y)/pi. Polo ja misturado na geracao da Ishtar.

struct Cam {
  fwd: vec4<f32>,
  right: vec4<f32>,
  up: vec4<f32>,
  // tan(fov/2), aspecto, nevoa horizonte, reservado
  params: vec4<f32>,
};
@group(0) @binding(0) var<uniform> cam: Cam;
@group(0) @binding(1) var ceu_tex: texture_2d<f32>;
@group(0) @binding(2) var ceu_smp: sampler;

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

struct FOut {
  @location(0) cor: vec4<f32>,
  @builtin(frag_depth) profundidade: f32,
};

@fragment
fn fs(i: VOut) -> FOut {
  let fwd = normalize(cam.fwd.xyz);
  let right = normalize(cam.right.xyz);
  let up = normalize(cam.up.xyz);
  let dir = normalize(fwd
    + right * (i.ndc.x * cam.params.x * cam.params.y)
    + up * (i.ndc.y * cam.params.x));
  let u = atan2(dir.z, dir.x) / (2.0 * 3.14159265) + 0.5;
  let v = acos(clamp(dir.y, -1.0, 1.0)) / 3.14159265;
  var col = textureSample(ceu_tex, ceu_smp, vec2<f32>(u, v)).rgb;
  // Nevoa de horizonte leve, cores fortes do panorama intactas.
  let hz = 1.0 - smoothstep(-0.02, 0.22, dir.y);
  col = mix(col, vec3<f32>(0.62, 0.70, 0.82), hz * cam.params.z);
  var o: FOut;
  o.cor = vec4<f32>(col, 1.0);
  o.profundidade = 1.0;
  return o;
}
