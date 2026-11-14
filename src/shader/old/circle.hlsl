struct VertexInfo {
  float4 pos : SV_Position;
  float2 local : TEXCOORD0;
};

struct ShaderParams {
  float time;
  float aspect;
  uint64_t storage_address;
};

struct Particle {
  float2 position;
  float2 velocity;
};

[[vk::push_constant]]
ShaderParams params;
static const float3 color = float3(1, 0, 0);

VertexInfo vertexMain(uint vId : SV_VertexID) {
  static const float2 corners[4] = {float2(-1, -1), float2(1, -1),
                                    float2(-1, 1), float2(1, 1)};
  
    Particle particle = vk::RawBufferLoad<Particle>(
        params.storage_address + 0 * sizeof(Particle)
    );

  float radius = 0.5;
  float2 center = float2(0.0, 0.0);

  float2 local = corners[vId];
  float4 pos = float4(
      center + float2(local.x / params.aspect, local.y) * radius, 0.0, 1.0);

  VertexInfo output;
  output.pos = pos;
  output.local = local;
  return output;
}

float4 fragmentMain(VertexInfo vertexInfo) : SV_Target {
  if (dot(vertexInfo.local, vertexInfo.local) > 1.0)
    discard;

  return float4(color, 1.0);
}