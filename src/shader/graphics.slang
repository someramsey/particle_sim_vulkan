import common;

struct PushConstants
{
    float aspect;
};

[[vk::push_constant]]
PushConstants params;

[[vk::binding(1, 0)]]
StructuredBuffer<Particle> drawParticles;

struct VSOut
{
    float4 pos : SV_Position;
    float3 color : COLOR0;
    float2 local : TEXCOORD0;
};

[shader("vertex")]
VSOut vertexMain(uint vId: SV_VertexID, uint iId: SV_InstanceID)
{
    static const float2 corners[4] = { float2(-1, -1), float2(1, -1),
                                       float2(-1, 1), float2(1, 1) };
    static const float CIRCLE_RADIUS = 0.01;

    float2 local = corners[vId];
    Particle p = drawParticles[iId];

    float2 center = p.position * 2.0 - 1.0;
    float2 offset = float2(local.x / params.aspect, local.y) * CIRCLE_RADIUS;

    VSOut output;
    output.pos = float4(center + offset, 0.0, 1.0);
    output.color = float3(0.5, 0.3, 0.1);
    output.local = local;
    return output;
}

[shader("fragment")]
float4 fragmentMain(VSOut i) : SV_Target
{
    if (dot(i.local, i.local) > 1.0)
        discard;
    return float4(i.color, 1.0);
}
