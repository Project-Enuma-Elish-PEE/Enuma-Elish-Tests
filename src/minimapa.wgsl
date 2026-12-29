// Overlay inferior do EET: minimapa e bussola rasterizados na CPU
// em minimapa.rs e mostrados como quad na area inferior da janela.
// Sem profundidade: HUD sempre por cima do 3D, alfa da textura manda.

struct Retangulo {
  // x0, y0, x1, y1 em NDC, y0 embaixo
  ndc: vec4<f32>,
};
@group(0) @binding(0) var<uniform> ret: Retangulo;
@group(0) @binding(1) var textura: texture_2d<f32>;
@group(0) @binding(2) var amost: sampler;

struct VOut {
  @builtin(position) clip: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
  var canto = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
  );
  let c = canto[i];
  var o: VOut;
  o.clip = vec4<f32>(mix(ret.ndc.x, ret.ndc.z, c.x), mix(ret.ndc.y, ret.ndc.w, c.y), 0.0, 1.0);
  o.uv = vec2<f32>(c.x, 1.0 - c.y);
  return o;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
  return textureSample(textura, amost, i.uv);
}
