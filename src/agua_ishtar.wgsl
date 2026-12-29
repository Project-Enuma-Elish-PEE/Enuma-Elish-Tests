// Superficie de agua da Ishtar no 3D do EET. Textura de cor e mapa de
// normais vem do nucleo Fortran dela, ondas com dispersao e gradiente
// analitico. Otica pelas equacoes de especialista anonimo trazidas
// por Mateus: Fresnel de Schlick F0 = 0,02, Snell n = 1,333,
// Beer-Lambert kappa RGB, brilho do sol Blinn m = 200 e caustica
// aproximada pela divergencia da normal, adaptacao declarada do
// fator de area C. Fluxo por vertice advecta normal e espuma sem
// regenerar textura por quadro. Sombra por vertice multiplica a
// direta. Nada do shader de agua do Enki.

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
  @location(2) fluxo: vec2<f32>,
  @location(3) sombra: f32,
};

struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) wp: vec3<f32>,
  @location(1) depth: f32,
  @location(2) fluxo: vec2<f32>,
  @location(3) sombra: f32,
};

@vertex
fn vs(i: VIn) -> VOut {
  var o: VOut;
  o.clip = cam.view_proj * vec4<f32>(i.pos, 1.0);
  o.wp = i.pos;
  o.depth = i.depth;
  o.fluxo = i.fluxo;
  o.sombra = i.sombra;
  return o;
}

fn fresnel_agua(cos_theta: f32) -> f32 {
  let m = 1.0 - clamp(cos_theta, 0.0, 1.0);
  return 0.02 + 0.98 * pow(m, 5.0);
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
  // Adveccao em duas fases com mistura, estilo flow map: a normal
  // e a espuma andam com a velocidade do fluxo sem salto quando o
  // tempo fecha o ciclo. Lago quase parado ganha deriva de vento,
  // rio corre na direcao da vazao.
  let vel_fluxo = length(i.fluxo);
  let vento = vec2<f32>(0.9, 0.4) * (1.0 - clamp(vel_fluxo / 1.5, 0.0, 1.0));
  let deriva = i.fluxo + vento;
  let ciclo = 16.0;
  let fase = fract(cam.sun.w / ciclo);
  let uv0 = (i.wp.xz - deriva * (fase * ciclo)) / cam.params.y;
  let uv1 = (i.wp.xz - deriva * ((fase - 1.0) * ciclo)) / cam.params.y;
  let uv = uv0;
  let cor_tex = mix(textureSample(tex_cor, amost, uv0).rgb,
                    textureSample(tex_cor, amost, uv1).rgb, fase);
  let n_enc = mix(textureSample(tex_normal, amost, uv0).rgb,
                  textureSample(tex_normal, amost, uv1).rgb, fase);
  let dcam = distance(i.wp, cam.eye.xyz);
  let n_bruta = normalize(n_enc * 2.0 - vec3<f32>(1.0));
  let n = normalize(mix(vec3<f32>(0.0, 1.0, 0.0), n_bruta, exp(-dcam / 1500.0)));
  let v = normalize(cam.eye.xyz - i.wp);
  let d = -v;
  let l = normalize(cam.sun.xyz);
  let ndotv = max(dot(n, v), 0.0);
  let ndotl = max(dot(n, l), 0.0) * clamp(i.sombra, 0.0, 1.0);
  let fres = fresnel_agua(ndotv);

  // Refracao de Snell, e = 1/1,333, e caminho de Beer-Lambert ate
  // o fundo, kappa vermelho maior que verde maior que azul.
  let e = 1.0 / 1.333;
  let c = ndotv;
  let rt = e * d + (e * c - sqrt(max(0.0, 1.0 - e * e * (1.0 - c * c)))) * n;
  let caminho = i.depth / max(abs(rt.y), 0.05);
  let kappa = vec3<f32>(0.35, 0.06, 0.01);
  let absorcao = exp(-kappa * caminho);

  // Caustica aproximada: divergencia da normal por diferencas na
  // textura, C = 1 em superficie plana, adaptacao declarada do
  // fator de area do especialista.
  let du = vec2<f32>(1.0 / 512.0, 0.0);
  let dv = vec2<f32>(0.0, 1.0 / 512.0);
  let nx1 = textureSample(tex_normal, amost, uv + du).r;
  let nx0 = textureSample(tex_normal, amost, uv - du).r;
  let nz1 = textureSample(tex_normal, amost, uv + dv).b;
  let nz0 = textureSample(tex_normal, amost, uv - dv).b;
  let divergencia = (nx1 - nx0) + (nz1 - nz0);
  let caustica = clamp(1.0 - divergencia * 2.5, 0.35, 2.2);

  // Fundo difuso com caustica e absorcao, albedo aproximado pela
  // cor da agua da Ishtar, direta com Tfeixe = V Vobj Tnuvem na
  // sombra por vertice e energia N.s/N.y, correcao do especialista.
  // A caustica aqui e aproximacao por divergencia da normal; a
  // referencia C = A_plana/A_ondulada esta validada no Fortran.
  let energia = ndotl / max(n.y, 0.2);
  let fundo = cor_tex * vec3<f32>(0.30, 0.52, 0.72)
    * (0.35 + 0.65 * clamp(energia, 0.0, 1.5)) * caustica;
  let refr = fundo * absorcao;

  // Reflexo do ceu aproximado, azul de zenite a claro no horizonte.
  let r = d - 2.0 * dot(d, n) * n;
  let ceu = mix(vec3<f32>(0.62, 0.70, 0.80), vec3<f32>(0.16, 0.34, 0.62),
                clamp(r.y, 0.0, 1.0));

  // Brilho do sol, Blinn m = 200 com Fresnel do meio vetor.
  let h = normalize(l + v);
  let ndoth = max(dot(n, h), 0.0);
  let fres_h = 0.02 + 0.98 * pow(1.0 - clamp(dot(l, h), 0.0, 1.0), 5.0);
  let brilho = fres_h * (200.0 + 8.0) / (8.0 * 3.14159265)
    * pow(ndoth, 200.0) * ndotl;

  var col = fres * ceu + (1.0 - fres) * refr
    + vec3<f32>(1.0, 0.92, 0.78) * min(brilho, 2.0) * 0.35;

  // Espuma advectada: brilho da textura andando com o fluxo,
  // mais forte onde a velocidade e maior.
  let vel = length(i.fluxo);
  let espuma = smoothstep(0.72, 0.95, cor_tex.g)
    * clamp(vel / 2.0, 0.0, 1.0) * 0.35;
  col += vec3<f32>(espuma);

  let fog = 1.0 - exp(-pow(dcam * cam.params.x, 1.7));
  col = mix(col, vec3<f32>(0.58, 0.65, 0.74), clamp(fog, 0.0, 0.94));
  let edge = smoothstep(0.0, 1.1, i.depth);
  let alpha = edge * clamp(0.78 + fres * 0.14
    + clamp(i.depth / 26.0, 0.0, 1.0) * 0.12, 0.0, 0.97);
  return vec4<f32>(col, alpha);
}
