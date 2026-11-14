struct VSOut {
  float4 pos : SV_Position;
  float3 color : COLOR0;
};

struct ShaderParams {
  float time;
};

[[vk::push_constant]]
ShaderParams params;

VSOut vertexMain(uint vId : SV_VertexID) {
  static const float2 positions[3] = {float2(0.0, -0.5), float2(0.5, 0.5),
                                      float2(-0.5, 0.5)};

  float t1 = sin(params.time) * 0.5 + 0.5;
  float t2 = sin(params.time + 1) * 0.5 + 0.5;
  float t3 = sin(params.time + 2) * 0.5 + 0.5;

  float3 colors[3] = {float3(1 * t1, 0, 0), float3(0, 1 * t2, 0),
                      float3(0, 0, 1 * t3)};

  VSOut output = {float4(positions[vId], 0.0, 1.0), colors[vId]};

  return output;
}

float4 fragmentMain(VSOut i) : SV_Target { return float4(i.color, 1.0); }