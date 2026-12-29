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
  // vento: direcao xz normalizada, forca m/s, altura de onda m
  vento: vec4<f32>,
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
  @location(4) crista: f32,
  @location(5) inclinacao: vec2<f32>,
};

fn onda(p: vec2<f32>, dir: vec2<f32>, comp: f32, amp: f32, prof: f32, tempo: f32, deriva: vec2<f32>) -> vec3<f32> {
  // Onda de gravidade com dispersao omega^2 = g k tanh(k h), a
  // mesma relacao do nucleo Fortran. Devolve altura e gradiente.
  let k = 6.2831853 / comp;
  let omega = sqrt(9.81 * k * tanh(k * clamp(prof, 0.2, 40.0)));
  let fase = k * dot(dir, p - deriva * tempo) - omega * tempo;
  let s = sin(fase);
  let c = cos(fase);
  return vec3<f32>(amp * s, amp * k * c * dir.x, amp * k * c * dir.y);
}

@vertex
fn vs(i: VIn) -> VOut {
  var o: VOut;
  // Movimento em TODA a agua: soma de ondas direcionais de vento
  // com dispersao, em lago, rio e mar, atenuada na margem rasa e
  // advectada pelo escoamento. Amplitude cresce com o vento.
  let tempo = cam.sun.w;
  let dir_vento = normalize(cam.vento.xy + vec2<f32>(0.0001, 0.0));
  let forca = cam.vento.z;
  // Hs fisico do vento com pista de 500 m, exagerado para leitura
  // visual e limitado pela altura de onda escolhida na interface.
  let hs = 0.0016 * forca * sqrt(500.0 / 9.81);
  let amp_base = clamp(hs * 6.0, 0.02, max(cam.vento.w, 0.02)) * (0.5 + clamp(forca / 12.0, 0.0, 1.2));
  let margem = smoothstep(0.03, 1.4, i.depth);
  let amp = amp_base * margem;
  let rot = mat2x2<f32>(dir_vento.x, dir_vento.y, -dir_vento.y, dir_vento.x);
  var soma = vec3<f32>(0.0);
  soma += onda(i.pos.xz, rot * normalize(vec2<f32>(1.0, 0.12)), 21.0, amp * 0.42, i.depth, tempo, i.fluxo);
  soma += onda(i.pos.xz, rot * normalize(vec2<f32>(1.0, -0.38)), 10.5, amp * 0.30, i.depth, tempo, i.fluxo);
  soma += onda(i.pos.xz, rot * normalize(vec2<f32>(0.82, 0.57)), 5.2, amp * 0.20, i.depth, tempo, i.fluxo);
  soma += onda(i.pos.xz, rot * normalize(vec2<f32>(0.55, -0.83)), 2.6, amp * 0.12, i.depth, tempo, i.fluxo);
  var pos = i.pos;
  pos.y += soma.x;
  // Deslocamento horizontal tipo Gerstner, crista mais afiada que
  // o vale, sem dobrar a superficie.
  pos.x += dir_vento.x * soma.x * 0.35;
  pos.z += dir_vento.y * soma.x * 0.35;
  o.clip = cam.view_proj * vec4<f32>(pos, 1.0);
  o.wp = pos;
  o.depth = i.depth;
  o.fluxo = i.fluxo;
  o.sombra = i.sombra;
  o.crista = clamp(soma.x / max(amp_base, 0.001), -1.0, 1.0);
  o.inclinacao = soma.yz;
  return o;
}

fn fresnel_agua(cos_theta: f32) -> f32 {
  let m = 1.0 - clamp(cos_theta, 0.0, 1.0);
  return 0.02 + 0.98 * pow(m, 5.0);
}

fn hash_ruido(p: vec2<f32>) -> f32 {
  let h = sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453;
  return fract(h);
}
fn ruido(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash_ruido(i), hash_ruido(i + vec2<f32>(1.0, 0.0)), u.x),
             mix(hash_ruido(i + vec2<f32>(0.0, 1.0)), hash_ruido(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}
fn fbm(p: vec2<f32>) -> f32 {
  return ruido(p) * 0.55 + ruido(p * 2.13 + 7.7) * 0.30 + ruido(p * 4.41 + 3.1) * 0.15;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
  // Adveccao em duas fases com mistura, estilo flow map: a normal
  // e a espuma andam com a velocidade do fluxo sem salto quando o
  // tempo fecha o ciclo. Lago quase parado ganha deriva de vento,
  // rio corre na direcao da vazao.
  let vel_fluxo = length(i.fluxo);
  let vento = cam.vento.xy * (0.25 + cam.vento.z * 0.14) * (1.0 - clamp(vel_fluxo / 2.5, 0.0, 1.0));
  let deriva = i.fluxo + vento;
  // Normais arrastadas em duas fases, formula dos especialistas:
  // f1 = frac(t/T), f2 = frac(t/T + 0,5), w1 = 1 - |2 f1 - 1|.
  let ciclo = 14.0;
  let f1 = fract(cam.sun.w / ciclo);
  let f2 = fract(cam.sun.w / ciclo + 0.5);
  let w1 = 1.0 - abs(2.0 * f1 - 1.0);
  let uv0 = (i.wp.xz - deriva * (ciclo * f1)) / cam.params.y;
  let uv1 = (i.wp.xz - deriva * (ciclo * f2)) / cam.params.y;
  let uv = uv0;
  let cor_tex = textureSample(tex_cor, amost, uv0).rgb * w1
    + textureSample(tex_cor, amost, uv1).rgb * (1.0 - w1);
  let n_enc = textureSample(tex_normal, amost, uv0).rgb * w1
    + textureSample(tex_normal, amost, uv1).rgb * (1.0 - w1);
  let dcam = distance(i.wp, cam.eye.xyz);
  let n_bruta = normalize(n_enc * 2.0 - vec3<f32>(1.0));
  // Normal da onda animada somada a da textura: reflexo e brilho
  // respondem ao tempo em toda a superficie.
  let n_onda = normalize(vec3<f32>(-i.inclinacao.x, 1.0, -i.inclinacao.y));
  let n_mista = normalize(n_bruta * 0.65 + n_onda * 0.85);
  let n = normalize(mix(vec3<f32>(0.0, 1.0, 0.0), n_mista, exp(-dcam / 2200.0)));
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

  // Espuma irregular: crista da onda, quebra na margem rasa e
  // ruido advectado pelo vento mais escoamento. Sem listra, sem
  // grade, sem seno periodico visivel.
  let vel = length(i.fluxo);
  let p_espuma = (i.wp.xz - deriva * cam.sun.w * 1.6) * 0.55;
  let n_espuma = fbm(p_espuma);
  let quebra_margem = (1.0 - smoothstep(0.05, 0.9, i.depth))
    * smoothstep(0.45, 0.85, n_espuma + i.crista * 0.25);
  let espuma_crista = smoothstep(0.55, 0.95, i.crista + (n_espuma - 0.5) * 0.7)
    * clamp(0.25 + cam.vento.z / 14.0 + vel / 3.0, 0.0, 1.0);
  let espuma = clamp(quebra_margem * 0.8 + espuma_crista * 0.55, 0.0, 1.0) * 0.55;
  col = mix(col, vec3<f32>(0.93, 0.97, 1.0), espuma);

  let fog = 1.0 - exp(-pow(dcam * cam.params.x, 1.7));
  col = mix(col, vec3<f32>(0.58, 0.65, 0.74), clamp(fog, 0.0, 0.94));
  let edge = smoothstep(0.0, 1.1, i.depth);
  let alpha = edge * clamp(0.78 + fres * 0.14
    + clamp(i.depth / 26.0, 0.0, 1.0) * 0.12, 0.0, 0.97);
  return vec4<f32>(col, alpha);
}
