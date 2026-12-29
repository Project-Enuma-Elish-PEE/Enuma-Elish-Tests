// Queda dagua da Ishtar no 3D do EET: lamina discreta descendo e
// particulas concentradas no pe, nuvem de respingo e nevoa
// subindo e expandindo, com gota em voo em minoria. Deteccao da borda,
// vazao e equacao da goticula vem do nucleo Fortran da Ishtar:
// p = p0 + v0 t + (0, -g/2, 0) t^2, g = 9,81, morte no impacto
// com o nivel de jusante. Nascimento proporcional a vazao e teto
// de instancias sao decididos na CPU uma vez; por quadro a GPU so
// avalia idade = fract(tempo/vida + semente) vida, sem passo de
// simulacao nem upload. LOD por distancia: goticula some alem de
// 3000 m e encolhe com a distancia, lamina esmaece alem de 4000 m.

struct Cam {
  view_proj: mat4x4<f32>,
  // olho xyz, tempo de animacao em w
  eye: vec4<f32>,
  // direcao do sol xyz, goticulas ligadas em w
  sun: vec4<f32>,
  // nevoa x, direita da camera yzw nao cabe: ver right/up abaixo
  params: vec4<f32>,
  right: vec4<f32>,
  up: vec4<f32>,
};
@group(0) @binding(0) var<uniform> cam: Cam;

struct LaminaIn {
  @location(0) pos: vec3<f32>,
  @location(1) uv: vec2<f32>,
  // vazao normalizada x, altura da queda em metros y
  @location(2) dados: vec2<f32>,
};

struct LaminaOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) wp: vec3<f32>,
  @location(1) uv: vec2<f32>,
  @location(2) dados: vec2<f32>,
};

@vertex
fn vs_lamina(i: LaminaIn) -> LaminaOut {
  var o: LaminaOut;
  o.clip = cam.view_proj * vec4<f32>(i.pos, 1.0);
  o.wp = i.pos;
  o.uv = i.uv;
  o.dados = i.dados;
  return o;
}

fn hash_q(p: vec2<f32>) -> f32 {
  return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn ruido_q(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash_q(i), hash_q(i + vec2<f32>(1.0, 0.0)), u.x),
             mix(hash_q(i + vec2<f32>(0.0, 1.0)), hash_q(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}
fn fbm_q(p: vec2<f32>) -> f32 {
  return ruido_q(p) * 0.5 + ruido_q(p * 2.17 + 5.3) * 0.32 + ruido_q(p * 4.73 + 9.1) * 0.18;
}

@fragment
fn fs_lamina(i: LaminaOut) -> @location(0) vec4<f32> {
  let tempo = cam.eye.w;
  let altura = max(i.dados.y, 1.0);
  let v_pe = sqrt(2.0 * 9.81 * altura);
  // Agua caindo de verdade: ruido irregular descendo e acelerando
  // para o pe, filetes que nascem e morrem, nada de grade de seno.
  let queda_uv = vec2<f32>(i.uv.x * 5.0, i.uv.y * altura * 0.22 - tempo * (0.9 + v_pe * 0.16));
  let corpo = fbm_q(queda_uv);
  let filete = fbm_q(vec2<f32>(i.uv.x * 13.0 + corpo * 2.4, queda_uv.y * 0.55));
  let espuma = smoothstep(0.42, 0.92, corpo * 0.65 + filete * 0.55);
  // Borda desfazendo com ruido, topo nasce do rio e pe vira espuma.
  let erosao = fbm_q(vec2<f32>(i.uv.x * 7.0, i.uv.y * 3.0 - tempo * 0.7));
  let erosao_fina = fbm_q(vec2<f32>(i.uv.x * 19.0 + 4.7, i.uv.y * 9.0 - tempo * 1.9));
  // Borda dissolvida em faixa larga e comida por duas escalas:
  // nenhum lado reto da lamina sobrevive ate a silhueta.
  let borda = smoothstep(-0.08, 0.46, i.uv.x + (erosao - 0.5) * 0.42 + (erosao_fina - 0.5) * 0.16)
    * smoothstep(1.08, 0.54, i.uv.x + (erosao - 0.5) * 0.42 + (erosao_fina - 0.5) * 0.16);
  let topo = smoothstep(0.0, 0.22, i.uv.y + (erosao - 0.5) * 0.10);
  let pe = smoothstep(0.55, 1.0, i.uv.y);
  let dcam = distance(i.wp, cam.eye.xyz);
  let lod = 1.0 - smoothstep(2500.0, 4000.0, dcam);
  var col = mix(vec3<f32>(0.16, 0.42, 0.72), vec3<f32>(0.72, 0.86, 0.96),
                clamp(espuma * 0.48 + pe * 0.26, 0.0, 1.0));
  let fog = 1.0 - exp(-pow(dcam * cam.params.x, 1.7));
  let mu = dot(normalize(cam.sun.xyz), normalize(i.wp - cam.eye.xyz));
  let g = 0.55;
  let fase_hg = (1.0 - g * g) / pow(max(1.0 + g * g - 2.0 * g * mu, 0.05), 1.5) * 0.055;
  let cor_nevoa = clamp(vec3<f32>(0.58, 0.65, 0.74)
    + vec3<f32>(1.0, 0.88, 0.62) * fase_hg * 0.55, vec3<f32>(0.0), vec3<f32>(0.85));
  col = mix(col, cor_nevoa, clamp(fog, 0.0, 0.92));
  // Lamina integrada, nao PNG solto: alfa baixo, borda comida
  // pelo ruido e pe dissolvendo na nuvem do impacto.
  // Alfa comido pelo ruido do corpo: filete aparece e some,
  // sem retangulo branco repetido de borda a borda.
  let mascara = smoothstep(0.24, 0.78, corpo * 0.55 + filete * 0.45 + (erosao_fina - 0.5) * 0.35);
  let alpha = borda * topo * lod * (1.0 - pe * 0.55) * mascara
    * clamp(0.03 + i.dados.x * 0.09 + espuma * 0.13 + pe * 0.08, 0.0, 0.27);
  if (alpha < 0.004) { discard; }
  return vec4<f32>(col, alpha);
}

struct GoticulaIn {
  @location(0) origem: vec3<f32>,
  @location(1) vel: vec3<f32>,
  // semente, vida em segundos, tamanho em metros, y do impacto
  @location(2) misc: vec4<f32>,
};

struct GoticulaOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) alpha: f32,
  @location(2) dcam: f32,
  @location(3) semente: f32,
  @location(4) nuvem: f32,
};

@vertex
fn vs_goticula(@builtin(vertex_index) vi: u32, i: GoticulaIn) -> GoticulaOut {
  var o: GoticulaOut;
  let vida = max(i.misc.y, 0.05);
  let frac_idade = fract(cam.eye.w / vida + i.misc.x);
  let idade = frac_idade * vida;
  // Papel pelo tamanho: instancia grande e nuvem do pe, pequena
  // e gota ou respingo. A nuvem nasce no impacto, sobe devagar
  // com arrasto forte, expande e dissolve, sem gravidade
  // puxando de volta, porque e nevoa e nao agua em voo.
  let nuvem = step(0.2, i.misc.z);
  let tau = mix(clamp(i.misc.z * 9.0, 0.22, 1.4), 1.6 + i.misc.x * 1.8, nuvem);
  let e = exp(-idade / tau);
  let k = tau * (1.0 - e);
  var pos = i.origem + i.vel * k;
  pos.y += mix(-9.81 * tau * idade + 9.81 * tau * k,
               i.vel.y * (idade - k) * 0.35, nuvem);
  pos.x += mix(0.35, 0.55, nuvem) * (idade - k);
  pos.z += mix(0.15, 0.30, nuvem) * (idade - k);
  // Deriva lenta e irregular da nuvem, fase por semente, para a
  // massa nao subir como bloco nem repetir o mesmo desenho.
  pos.x += nuvem * sin(idade * (0.35 + i.misc.x * 0.5) + i.misc.x * 39.0) * 0.22 * frac_idade;
  pos.z += nuvem * cos(idade * (0.30 + i.misc.x * 0.45) + i.misc.x * 57.0) * 0.22 * frac_idade;
  let dcam = distance(pos, cam.eye.xyz);
  let viva = step(i.misc.w - 0.05, pos.y) * cam.sun.w;
  let lod = 1.0 - smoothstep(1800.0, 3000.0, dcam);
  // Nuvem expande ao longo da vida e nasce ja grande, para as
  // instancias se fundirem. Gota mantem tamanho.
  let expansao = mix(1.0, 0.75 + 1.5 * frac_idade, nuvem);
  let escala = i.misc.z * expansao * viva * lod * clamp(220.0 / max(dcam, 1.0), 0.35, 1.6);
  var canto = vec2<f32>(-1.0, -1.0);
  if (vi == 1u || vi == 3u) { canto.x = 1.0; }
  if (vi >= 2u && vi <= 4u) { canto.y = 1.0; }
  if (vi == 5u) { canto = vec2<f32>(1.0, -1.0); }
  // Rotacao do quad por semente e tempo lento: sem eixo comum,
  // sem grade de quads alinhados.
  let ang = i.misc.x * 6.2831 + cam.eye.w * mix(0.0, 0.05 + i.misc.x * 0.08, nuvem);
  let ca = cos(ang);
  let sa = sin(ang);
  let girado = vec2<f32>(canto.x * ca - canto.y * sa, canto.x * sa + canto.y * ca);
  let mundo = pos + (cam.right.xyz * girado.x + cam.up.xyz * girado.y) * escala;
  o.clip = cam.view_proj * vec4<f32>(mundo, 1.0);
  o.uv = canto;
  // Envelope da nuvem: nasce, cresce e dissolve em seno, alfa
  // baixo por instancia para somar em massa. Gota decai com
  // exp(-idade/tau_f) como antes. Opacidade varia por semente.
  let envelope = mix(exp(-idade / max(vida * 0.9, 0.2)),
                     pow(sin(3.14159 * frac_idade), 1.35), nuvem);
  o.alpha = viva * lod * smoothstep(0.0, 0.08, frac_idade) * envelope
    * mix(1.0, 0.35 + 0.65 * fract(i.misc.x * 7.31), nuvem);
  o.dcam = dcam;
  o.semente = i.misc.x;
  o.nuvem = nuvem;
  return o;
}

@fragment
fn fs_goticula(i: GoticulaOut) -> @location(0) vec4<f32> {
  // Massa irregular, nao circulo: ruido em tres escalas com fase
  // por semente corroi a gaussiana, entao nenhuma instancia le
  // como bolinha nem repete o desenho da vizinha.
  let fase = vec2<f32>(i.semente * 173.0, i.semente * 291.0);
  let n1 = ruido_q(i.uv * 1.7 + fase);
  let n2 = ruido_q(i.uv * 3.9 - fase * 0.37);
  let n3 = ruido_q(i.uv * 8.3 + fase * 0.11);
  let textura = 0.30 + 0.70 * (n1 * 0.5 + n2 * 0.32 + n3 * 0.18);
  let r2 = dot(i.uv, i.uv);
  // Janela radial que zera antes da borda do quad em qualquer
  // direcao: canto e meio de lado chegam a zero, sem silhueta
  // de retangulo, e o ruido erode o que sobra.
  let janela = pow(clamp(1.0 - r2, 0.0, 1.0), mix(1.6, 2.3, i.nuvem));
  let erosao = smoothstep(0.18, 0.82, textura + (0.55 - sqrt(r2)) * 0.55);
  let macia = janela * erosao * mix(1.0, textura, i.nuvem);
  var col = mix(vec3<f32>(0.50, 0.68, 0.86), vec3<f32>(0.82, 0.90, 0.97), clamp(macia, 0.0, 1.0));
  col = mix(col, vec3<f32>(0.78, 0.86, 0.94), i.nuvem * 0.45);
  let fog = 1.0 - exp(-pow(i.dcam * cam.params.x, 1.7));
  col = mix(col, vec3<f32>(0.58, 0.65, 0.74), clamp(fog, 0.0, 0.92));
  // Alfa por instancia baixo na nuvem: o espetaculo e a soma de
  // muitas massas sobrepostas no pe, nao uma particula sozinha.
  let alfa_final = i.alpha * mix(0.30, 0.10, i.nuvem) * macia;
  if (alfa_final < 0.003) { discard; }
  return vec4<f32>(col, alfa_final);
}
