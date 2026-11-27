import common;

struct PushConstants
{
    float aspect;
    float worldSize;
    float particleRadius;
    uint cellCapacity;
};

[[vk::push_constant]]
PushConstants params;

[[vk::binding(0, 0)]]
StructuredBuffer<Particle> inputParticles;
[[vk::binding(1, 0)]]
StructuredBuffer<uint> inputCounts;

struct VSOut
{
    float4 pos : SV_Position;
    float3 color : COLOR0;
    float2 local : TEXCOORD0;
};

[shader("vertex")]
VSOut vertexMain(uint vertexId: SV_VertexID, uint instanceId: SV_InstanceID)
{
    static const float2 corners[4] = { float2(-1, -1), float2(1, -1),
                                       float2(-1, 1), float2(1, 1) };

    VSOut output;

    output.color = float3(0.5, 0.3, 0.1);
    output.local = corners[vertexId];

    uint cellIndex = instanceId / params.cellCapacity;
    uint slotInCell = instanceId % params.cellCapacity;

    if (slotInCell >= min(inputCounts[cellIndex], params.cellCapacity))
    {
        output.pos = float4(2.0, 2.0, 2.0, 1.0);
        return output;
    }

    Particle particle = inputParticles[instanceId];

    float2 center = particle.position / params.worldSize * 2.0 - 1.0;
    float radiusNdc = params.particleRadius / params.worldSize * 2.0;
    float2 offset = float2(output.local.x / params.aspect, output.local.y) * radiusNdc;

    output.pos = float4(center + offset, 0.0, 1.0);
    return output;
}

[shader("fragment")]
float4 fragmentMain(VSOut i) : SV_Target
{
    if (dot(i.local, i.local) > 1.0)
        discard;
    return float4(i.color, 1.0);
}
