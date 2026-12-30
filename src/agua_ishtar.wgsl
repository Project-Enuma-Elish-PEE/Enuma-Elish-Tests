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
  // direcao do sol principal xyz, tempo em w
  sun: vec4<f32>,
  // nevoa x, lado do tile y, numero de sois z
  params: vec4<f32>,
  // vento: direcao xz normalizada, forca m/s, altura de onda m
  vento: vec4<f32>,
  // Sois da soma: direcao xyz e intensidade relativa em w,
  // cor rgb em sois_cor. Vk de cada sol vem por vertice.
  sois: array<vec4<f32>, 4>,
  sois_cor: array<vec4<f32>, 4>,
};
@group(0) @binding(0) var<uniform> cam: Cam;
@group(0) @binding(1) var tex_cor: texture_2d<f32>;
@group(0) @binding(2) var tex_normal: texture_2d<f32>;
@group(0) @binding(3) var amost: sampler;

struct VIn {
  @location(0) pos: vec3<f32>,
  @location(1) depth: f32,
  @location(2) fluxo: vec2<f32>,
  @location(3) sombra: vec4<f32>,
};

struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) wp: vec3<f32>,
  @location(1) depth: f32,
  @location(2) fluxo: vec2<f32>,
  @location(3) sombra: vec4<f32>,
  @location(4) crista: f32,
  @location(5) inclinacao: vec2<f32>,
};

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


// Tabela fixa das 64 ondas dos especialistas, sorteada uma vez
// com semente fixa 20261229: lambda em metros de 0,5 a 40,
// amplitude de Pierson-Moskowitz com U = 5 m/s, desvio de
// direcao aceito por cos^8(dtheta/2) e fase uniforme. Variancia
// da tabela 0,017612 m2 contra integral do espectro 0,017772 m2,
// Hs 0,53 m em mar aberto. No desenho a amplitude e escalada
// para o RMS aprovado antes, mundo em metros.
const ONDAS: array<vec4<f32>, 64> = array<vec4<f32>, 64>(
  vec4<f32>(39.5807, 0.013588, 0.5681, 3.4117),
  vec4<f32>(37.5693, 0.019062, 0.1374, 5.3123),
  vec4<f32>(34.2060, 0.025522, 0.5446, 2.1219),
  vec4<f32>(32.0153, 0.028935, -0.2120, 5.4348),
  vec4<f32>(29.3654, 0.033178, 0.1334, 5.6536),
  vec4<f32>(27.5365, 0.027824, -0.2789, 0.7194),
  vec4<f32>(26.8471, 0.030953, 0.3148, 5.1052),
  vec4<f32>(24.8562, 0.040718, -1.1976, 1.7789),
  vec4<f32>(22.9804, 0.042537, 0.2253, 4.2737),
  vec4<f32>(21.3204, 0.039202, -0.1414, 3.6205),
  vec4<f32>(20.3171, 0.041974, -0.5546, 4.1154),
  vec4<f32>(18.6170, 0.050203, -1.0308, 0.2735),
  vec4<f32>(16.7703, 0.039181, -0.2511, 4.8356),
  vec4<f32>(16.4719, 0.040206, -0.0171, 6.1929),
  vec4<f32>(14.8103, 0.041015, -0.3270, 0.6926),
  vec4<f32>(14.2738, 0.034516, 0.7649, 2.0512),
  vec4<f32>(13.3755, 0.038183, 0.8628, 4.4253),
  vec4<f32>(12.4961, 0.038717, -0.0428, 0.8156),
  vec4<f32>(11.5535, 0.041811, 0.4495, 0.0287),
  vec4<f32>(10.3729, 0.036383, -0.6360, 3.2543),
  vec4<f32>(9.7902, 0.029642, 0.3411, 5.4887),
  vec4<f32>(9.2206, 0.031815, -0.3564, 0.3780),
  vec4<f32>(8.4495, 0.029442, -0.5177, 1.1835),
  vec4<f32>(7.9646, 0.023744, -0.0630, 2.1172),
  vec4<f32>(7.6120, 0.023004, -1.4346, 4.3373),
  vec4<f32>(7.1719, 0.023780, 0.5627, 0.4292),
  vec4<f32>(6.7233, 0.023441, -0.2684, 5.6636),
  vec4<f32>(6.2675, 0.023921, 0.6403, 4.1943),
  vec4<f32>(5.7390, 0.023143, 0.5965, 1.6893),
  vec4<f32>(5.2647, 0.020013, -0.4512, 1.6814),
  vec4<f32>(4.9234, 0.017072, -0.5632, 1.1818),
  vec4<f32>(4.6418, 0.018211, -0.4859, 4.5182),
  vec4<f32>(4.2037, 0.014278, 0.4684, 0.0194),
  vec4<f32>(4.1143, 0.012717, 1.2997, 1.3308),
  vec4<f32>(3.8171, 0.016161, 0.6592, 4.6620),
  vec4<f32>(3.4339, 0.014627, 0.3844, 4.0372),
  vec4<f32>(3.1750, 0.010671, 0.4125, 3.9092),
  vec4<f32>(3.0622, 0.010363, -0.6316, 3.8675),
  vec4<f32>(2.8343, 0.011001, -0.2832, 0.3188),
  vec4<f32>(2.6346, 0.009419, 0.9977, 3.6737),
  vec4<f32>(2.4946, 0.010121, -0.3813, 5.0443),
  vec4<f32>(2.2423, 0.009394, -0.1109, 1.6065),
  vec4<f32>(2.0937, 0.006862, 0.0671, 1.9647),
  vec4<f32>(2.0151, 0.006943, -0.6365, 5.2602),
  vec4<f32>(1.8646, 0.007282, -0.4234, 4.3305),
  vec4<f32>(1.7338, 0.006915, 0.5688, 5.8284),
  vec4<f32>(1.5953, 0.005854, 0.2763, 0.7994),
  vec4<f32>(1.5175, 0.004761, 0.6926, 0.5653),
  vec4<f32>(1.4483, 0.005269, -0.1051, 0.8679),
  vec4<f32>(1.3343, 0.005877, 1.0137, 0.5249),
  vec4<f32>(1.1991, 0.005090, -0.2963, 2.1547),
  vec4<f32>(1.1168, 0.004098, 0.8139, 5.4461),
  vec4<f32>(1.0508, 0.003460, -0.4682, 3.6533),
  vec4<f32>(1.0041, 0.003251, -0.8731, 3.1525),
  vec4<f32>(0.9488, 0.003950, -0.5077, 5.2810),
  vec4<f32>(0.8496, 0.003291, 0.2517, 2.2296),
  vec4<f32>(0.8173, 0.002416, -0.1666, 0.7928),
  vec4<f32>(0.7802, 0.003239, 0.1959, 0.0735),
  vec4<f32>(0.6928, 0.002738, -0.2310, 2.8537),
  vec4<f32>(0.6678, 0.002429, -0.8800, 3.4868),
  vec4<f32>(0.6100, 0.002132, 0.8282, 3.3920),
  vec4<f32>(0.5917, 0.001984, 0.6857, 0.9397),
  vec4<f32>(0.5473, 0.002188, -0.2454, 2.0385),
  vec4<f32>(0.5063, 0.002004, -0.4860, 0.0009)
);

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
  let margem = smoothstep(0.05, 2.2, i.depth);
  let amp = amp_base * margem;
  let rot = mat2x2<f32>(dir_vento.x, dir_vento.y, -dir_vento.y, dir_vento.x);
  // 64 ondas com tamanhos, direcoes e fases sorteados: variedade
  // sem aumentar amplitude. Escala preserva o RMS das quatro
  // ondas aprovadas, soma Qi ki Ai = 0,7 por construcao.
  let escala = amp * 3.04;
  let dcam_v = distance(i.pos, cam.eye.xyz);
  let pixel = max(dcam_v * 0.0016, 0.02);
  // Distorcao de dominio quebra o alinhamento das cristas.
  let warp = vec2<f32>(fbm(i.pos.xz / 15.0) - 0.5,
                       fbm(i.pos.xz / 15.0 + 31.0) - 0.5) * 1.5;
  let p = i.pos.xz + warp - i.fluxo * tempo;
  var altura = 0.0;
  var horiz = vec2<f32>(0.0);
  var grad = vec2<f32>(0.0);
  var dobra = 0.0;
  // Rajada igual para toda onda curta: fbm uma vez por vertice,
  // nao uma por onda. Resultado identico, custo de vertice cai.
  let rajada = 0.3 + 1.4 * fbm((p - dir_vento * forca * tempo * 0.5) / 25.0);
  for (var j = 0; j < 64; j++) {
    let o = ONDAS[j];
    let lambda = o.x;
    let k = 6.2831853 / lambda;
    var a = o.y * escala;
    // Rajadas: onda curta cresce e some em areas que andam com
    // metade do vento, lisas e crespas lado a lado.
    if (lambda < 3.0) {
      a *= rajada;
    }
    // Horizonte: onda menor que poucos pixels some, sem listrado.
    a *= smoothstep(2.0, 4.0, lambda / pixel);
    let dir = rot * vec2<f32>(cos(o.z), sin(o.z));
    let omega = sqrt(9.81 * k * tanh(k * clamp(i.depth, 0.2, 40.0)));
    let fase = k * dot(dir, p) - omega * tempo + o.w;
    let sn = sin(fase);
    let cs = cos(fase);
    // qi pela amplitude de referencia: fade de horizonte e
    // margem apagam deslocamento junto, nao cancelam.
    let a_ref = max(o.y * escala, 0.000001);
    let qi = 0.7 / max(k * a_ref * 64.0, 0.000001);
    altura += a * sn;
    horiz += qi * a * dir * cs;
    grad += dir * k * a * cs;
    dobra += qi * k * a * sn;
  }
  var pos = i.pos;
  // Onda integrada a superficie, nunca lamina solta: altura
  // limitada pela profundidade local, deslocamento horizontal
  // curto e margem rasa sem levantar folha de agua.
  let teto = min(amp_base * 0.85, i.depth * 0.30 + 0.015);
  pos.y += clamp(altura, -teto, teto);
  pos.x += horiz.x * 0.35 * margem;
  pos.z += horiz.y * 0.35 * margem;
  let soma = vec3<f32>(altura, grad.x / max(1.0 - dobra, 0.3),
                       grad.y / max(1.0 - dobra, 0.3));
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
  // Detalhe curto por fragmento: as ondas de lambda menor que
  // 3 m da mesma tabela entram na normal com rajada e fade de
  // horizonte, onde a malha de vertices nao alcanca.
  var grad_curto = vec2<f32>(0.0);
  {
    let dir_vento_f = normalize(cam.vento.xy + vec2<f32>(0.0001, 0.0));
    let rot_f = mat2x2<f32>(dir_vento_f.x, dir_vento_f.y, -dir_vento_f.y, dir_vento_f.x);
    let pixel_f = max(dcam * 0.0016, 0.02);
    let warp_f = vec2<f32>(fbm(i.wp.xz / 15.0) - 0.5,
                           fbm(i.wp.xz / 15.0 + 31.0) - 0.5) * 1.5;
    let p_f = i.wp.xz + warp_f - i.fluxo * cam.sun.w;
    let rajada = 0.3 + 1.4 * fbm((p_f - dir_vento_f * cam.vento.z * cam.sun.w * 0.5) / 25.0);
    for (var j = 0; j < 64; j++) {
      let o = ONDAS[j];
      if (o.x < 3.0) {
        let k = 6.2831853 / o.x;
        let a = o.y * rajada * smoothstep(2.0, 4.0, o.x / pixel_f);
        let dir = rot_f * vec2<f32>(cos(o.z), sin(o.z));
        let omega = sqrt(9.81 * k);
        grad_curto += dir * k * a * cos(k * dot(dir, p_f) - omega * cam.sun.w + o.w);
      }
    }
  }
  let n_onda = normalize(vec3<f32>(-i.inclinacao.x - grad_curto.x * 0.55, 1.0,
                                   -i.inclinacao.y - grad_curto.y * 0.55));
  let n_mista = normalize(n_bruta * 0.65 + n_onda * 0.85);
  let n = normalize(mix(vec3<f32>(0.0, 1.0, 0.0), n_mista, exp(-dcam / 2200.0)));
  let v = normalize(cam.eye.xyz - i.wp);
  let d = -v;
  let ndotv = max(dot(n, v), 0.0);
  let fres = fresnel_agua(ndotv);
  // Esol e brilho somados por sol com o Vk de cada um, receita
  // dos amigos: segundo sol atras do morro nao ilumina a agua
  // nem faz brilho atraves dele.
  var energia_rgb = vec3<f32>(0.0);
  var brilho_rgb = vec3<f32>(0.0);
  let n_sois = i32(cam.params.z + 0.5);
  for (var k = 0; k < 4; k++) {
    if (k >= n_sois) { break; }
    let l = normalize(cam.sois[k].xyz);
    let vk = clamp(i.sombra[k], 0.0, 1.0);
    let ndotl_k = max(dot(n, l), 0.0) * vk * cam.sois[k].w;
    energia_rgb += cam.sois_cor[k].rgb * ndotl_k / max(n.y, 0.2);
    let h = normalize(l + v);
    let ndoth = max(dot(n, h), 0.0);
    let fres_h = 0.02 + 0.98 * pow(1.0 - clamp(dot(l, h), 0.0, 1.0), 5.0);
    brilho_rgb += cam.sois_cor[k].rgb * fres_h * (200.0 + 8.0)
      / (8.0 * 3.14159265) * pow(ndoth, 200.0) * ndotl_k;
  }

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

  // Fundo difuso com caustica e absorcao, direta somada por sol
  // com Tfeixe de cada um no Vk por vertice e energia N.s/N.y.
  // A caustica aqui e aproximacao por divergencia da normal; a
  // referencia C = A_plana/A_ondulada esta validada no Fortran.
  let fundo = cor_tex * vec3<f32>(0.30, 0.52, 0.72)
    * (vec3<f32>(0.35) + 0.65 * clamp(energia_rgb, vec3<f32>(0.0), vec3<f32>(1.5))) * caustica;
  let refr = fundo * absorcao;

  // Reflexo do ceu aproximado, azul de zenite a claro no horizonte.
  let r = d - 2.0 * dot(d, n) * n;
  let ceu = mix(vec3<f32>(0.62, 0.70, 0.80), vec3<f32>(0.16, 0.34, 0.62),
                clamp(r.y, 0.0, 1.0));

  var col = fres * ceu + (1.0 - fres) * refr
    + min(brilho_rgb, vec3<f32>(0.8)) * 0.22;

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
  // Espuma dentro da superficie: some com a distancia, nao vira
  // folha branca flutuando sobre a camada da agua.
  let espuma_longe = exp(-dcam / 900.0);
  let espuma = clamp(quebra_margem * 0.65 + espuma_crista * 0.38, 0.0, 1.0)
    * 0.42 * (0.25 + 0.75 * espuma_longe);
  col = mix(col, vec3<f32>(0.90, 0.96, 1.0), espuma);

  // Nevoa do terreno dela, Henyey-Greenstein g = 0,55:
  // olhando para o sol ela acende forte, de costas fica azul.
  let fog = 1.0 - exp(-pow(dcam * cam.params.x, 1.7));
  var fase_hg = 0.0;
  for (var k = 0; k < 4; k++) {
    if (k >= n_sois) { break; }
    let mu = dot(normalize(cam.sois[k].xyz), -v);
    let g = 0.55;
    fase_hg += cam.sois[k].w * (1.0 - g * g)
      / pow(max(1.0 + g * g - 2.0 * g * mu, 0.05), 1.5) * 0.055;
  }
  let cor_nevoa = clamp(vec3<f32>(0.58, 0.65, 0.74)
    + vec3<f32>(1.0, 0.88, 0.62) * fase_hg * 0.55, vec3<f32>(0.0), vec3<f32>(0.85));
  // Ombro de exposicao da agua: primeiro plano nao estoura
  // branco, correcao da foto de Mateus em 2026-12-29.
  col = col / (vec3<f32>(1.0) + col * 0.45) * 1.22;
  col = mix(col, cor_nevoa, clamp(fog, 0.0, 0.92));
  // Transparencia por profundidade, angulo e distancia: margem
  // rasa dissolve no fundo, rasante reflete, longe vira nevoa.
  let edge = smoothstep(0.0, 1.8, i.depth);
  let alpha = edge * clamp(0.62 + fres * 0.30
    + clamp(i.depth / 22.0, 0.0, 1.0) * 0.18, 0.0, 0.97)
    * (0.65 + fog * 0.35);
  return vec4<f32>(col, alpha);
}
