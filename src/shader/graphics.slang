import common;

struct PushConstants
{
    float aspectRatio;
    float worldSize;
    uint cellCapacity;
    float particleRadius;
    float2 cameraPosition;
    float cameraZoom;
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
VSOut vertexMain(uint vertexId: SV_VulkanVertexID, uint instanceId: SV_VulkanInstanceID)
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
        return output;
    }

    Particle particle = inputParticles[instanceId];

    float2 worldPosition = particle.position;
    float2 viewPosition = (worldPosition - params.cameraPosition) * params.cameraZoom;
    float2 screenPosition = viewPosition / float2(params.aspectRatio, 1);

    float2 worldOffset = corners[vertexId] * params.particleRadius;
    float2 viewOffset = worldOffset * params.cameraZoom;
    float2 screenOffset = viewOffset / float2(params.aspectRatio, 1);

    output.pos = float4(screenPosition + screenOffset, 0.0, 1.0);
    return output;
}

[shader("fragment")]
float4 fragmentMain(VSOut i) : SV_Target
{
    if (dot(i.local, i.local) > 1.0)
        discard;
    return float4(i.color, 1.0);
}
