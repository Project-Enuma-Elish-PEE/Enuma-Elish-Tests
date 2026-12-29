// Quad generico do HUD do EET: minimapa superior esquerdo e
// bussola inferior central, rasterizados na CPU em minimapa.rs
// com textura de densidade tripla e desenhados em dois quads
// com este mesmo shader. Sem profundidade: HUD sempre por cima
// do 3D, alfa da textura manda.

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
