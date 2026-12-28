// Superficie de agua da Ishtar no 3D do EET. Textura de cor e mapa de
// normais vem do nucleo Fortran dela, ondas com dispersao e gradiente
// analitico. Aqui so o sombreamento por pixel: Fresnel de Schlick com
// F0 da agua, especular GGX do sol e alfa por profundidade da
// superficie que a Ishtar decidiu. Nada do shader de agua do Enki.

struct Cam {
  view_proj: mat4x4<f32>,
  eye: vec4<f32>,
  // direcao do sol xyz, tempo em w
  sun: vec4<f32>,
  // nevoa x, lado do tile da textura em metros y
  params: vec4<f32>,
};
@group(0) @binding(0) var<uniform> cam: Cam;
@group(0) @binding(1) var tex_cor: texture_2d<f32>;
@group(0) @binding(2) var tex_normal: texture_2d<f32>;
@group(0) @binding(3) var amost: sampler;

struct VIn {
  @location(0) pos: vec3<f32>,
  @location(1) depth: f32,
};

struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) wp: vec3<f32>,
  @location(1) depth: f32,
};

@vertex
fn vs(i: VIn) -> VOut {
  var o: VOut;
  o.clip = cam.view_proj * vec4<f32>(i.pos, 1.0);
  o.wp = i.pos;
  o.depth = i.depth;
  return o;
}

fn fresnel_schlick(cos_theta: f32, f0: f32) -> f32 {
  let m = 1.0 - clamp(cos_theta, 0.0, 1.0);
  return f0 + (1.0 - f0) * pow(m, 5.0);
}

fn ggx_d(ndoth: f32, alfa: f32) -> f32 {
  let a2 = alfa * alfa;
  let denom = ndoth * ndoth * (a2 - 1.0) + 1.0;
  return a2 / (3.14159265 * denom * denom);
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
  let uv = i.wp.xz / cam.params.y;
  let cor_tex = textureSample(tex_cor, amost, uv).rgb;
  let n_enc = textureSample(tex_normal, amost, uv).rgb;
  // normal da Ishtar codificada com y para cima, atenuada com a
  // distancia para o tile nao virar listra no horizonte
  let dcam = distance(i.wp, cam.eye.xyz);
  let n_bruta = normalize(n_enc * 2.0 - vec3<f32>(1.0));
  let n = normalize(mix(vec3<f32>(0.0, 1.0, 0.0), n_bruta, exp(-dcam / 1500.0)));
  let v = normalize(cam.eye.xyz - i.wp);
  let l = normalize(cam.sun.xyz);
  let ndotv = max(dot(n, v), 0.0);
  let ndotl = max(dot(n, l), 0.0);
  // F0 da agua, n = 1,333: ((n - 1) / (n + 1))^2
  let fres = fresnel_schlick(ndotv, 0.020373);
  let h = normalize(l + v);
  let ndoth = max(dot(n, h), 0.0);
  let espec = ggx_d(ndoth, 0.12)
    * fresnel_schlick(max(dot(h, l), 0.0), 0.020373)
    / max(4.0 * ndotv, 1e-4) * ndotl;
  let profundidade = clamp(i.depth / 26.0, 0.0, 1.0);
  var col = cor_tex * vec3<f32>(0.30, 0.52, 0.72) * (0.55 + 0.45 * ndotl);
  col = mix(col, vec3<f32>(0.16, 0.32, 0.50), fres * 0.55);
  col += vec3<f32>(1.0, 0.92, 0.78) * min(espec, 2.0) * 0.35;
  col = mix(col, col * 0.45, profundidade * 0.45);
  let d = distance(i.wp, cam.eye.xyz);
  let fog = 1.0 - exp(-pow(d * cam.params.x, 1.7));
  col = mix(col, vec3<f32>(0.58, 0.65, 0.74), clamp(fog, 0.0, 0.94));
  let edge = smoothstep(0.0, 1.1, i.depth);
  let alpha = edge * clamp(0.78 + fres * 0.14 + profundidade * 0.12, 0.0, 0.97);
  return vec4<f32>(col, alpha);
}
