// Queda dagua da Ishtar no 3D do EET: lamina com listras de espuma
// descendo e goticulas balisticas por instancia. Deteccao da borda,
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

@fragment
fn fs_lamina(i: LaminaOut) -> @location(0) vec4<f32> {
  let tempo = cam.eye.w;
  let altura = max(i.dados.y, 1.0);
  // Velocidade da lamina ao pe por Torricelli, v = sqrt(2 g H):
  // listra desce mais rapido em queda alta.
  let v_pe = sqrt(2.0 * 9.81 * altura);
  let fase = i.uv.y * altura * 0.45 - tempo * (1.5 + v_pe * 0.45);
  let listra = pow(sin(fase * 6.2831853) * 0.5 + 0.5, 2.0);
  let filete = pow(sin((i.uv.x * 9.0 + sin(fase) * 0.35) * 6.2831853) * 0.5 + 0.5, 3.0);
  let borda = smoothstep(0.0, 0.18, i.uv.x) * smoothstep(1.0, 0.82, i.uv.x);
  let pe = smoothstep(0.72, 1.0, i.uv.y);
  let dcam = distance(i.wp, cam.eye.xyz);
  let lod = 1.0 - smoothstep(2500.0, 4000.0, dcam);
  var col = mix(vec3<f32>(0.35, 0.58, 0.78), vec3<f32>(0.92, 0.97, 1.0),
                clamp(listra * 0.55 + filete * 0.35 + pe * 0.45, 0.0, 1.0));
  let fog = 1.0 - exp(-pow(dcam * cam.params.x, 1.7));
  col = mix(col, vec3<f32>(0.58, 0.65, 0.74), clamp(fog, 0.0, 0.94));
  let alpha = borda * lod * clamp(0.38 + i.dados.x * 0.4 + listra * 0.25 + pe * 0.3, 0.0, 0.92);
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
};

@vertex
fn vs_goticula(@builtin(vertex_index) vi: u32, i: GoticulaIn) -> GoticulaOut {
  var o: GoticulaOut;
  let vida = max(i.misc.y, 0.05);
  let idade = fract(cam.eye.w / vida + i.misc.x) * vida;
  var pos = i.origem + i.vel * idade;
  pos.y -= 0.5 * 9.81 * idade * idade;
  let dcam = distance(pos, cam.eye.xyz);
  // Morte no impacto e LOD: fora da vida util ou longe demais, o
  // quad colapsa e nao custa fragmento.
  let viva = step(i.misc.w - 0.05, pos.y) * cam.sun.w;
  let lod = 1.0 - smoothstep(1800.0, 3000.0, dcam);
  let escala = i.misc.z * viva * lod * clamp(220.0 / max(dcam, 1.0), 0.35, 1.6);
  var canto = vec2<f32>(-1.0, -1.0);
  if (vi == 1u || vi == 3u) { canto.x = 1.0; }
  if (vi >= 2u && vi <= 4u) { canto.y = 1.0; }
  if (vi == 5u) { canto = vec2<f32>(1.0, -1.0); }
  let mundo = pos + (cam.right.xyz * canto.x + cam.up.xyz * canto.y) * escala;
  o.clip = cam.view_proj * vec4<f32>(mundo, 1.0);
  o.uv = canto;
  o.alpha = viva * lod * smoothstep(0.0, 0.08, idade / vida)
    * (1.0 - smoothstep(0.85, 1.0, idade / vida));
  o.dcam = dcam;
  return o;
}

@fragment
fn fs_goticula(i: GoticulaOut) -> @location(0) vec4<f32> {
  let r2 = dot(i.uv, i.uv);
  if (r2 > 1.0) { discard; }
  let brilho = 0.75 + 0.25 * (1.0 - r2);
  var col = vec3<f32>(0.88, 0.95, 1.0) * brilho;
  let fog = 1.0 - exp(-pow(i.dcam * cam.params.x, 1.7));
  col = mix(col, vec3<f32>(0.58, 0.65, 0.74), clamp(fog, 0.0, 0.94));
  return vec4<f32>(col, i.alpha * 0.85 * (1.0 - r2 * 0.4));
}
