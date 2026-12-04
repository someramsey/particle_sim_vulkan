import particle;
import random_color;

struct PushConstants
{
    uint cellCapacity;

    float2 cameraPosition;
    float2 worldToClipScale;

    float particleRadius;
    uint particleTypeAmount;
};

[[vk::push_constant]]
ConstantBuffer<PushConstants, ScalarDataLayout> params;

[[vk::binding(0, 0)]]
StructuredBuffer<Particle, ScalarDataLayout> particles;

[[vk::binding(1, 0)]]
StructuredBuffer<uint, ScalarDataLayout> cellPopulations;

float2 worldToScreen(float2 worldPosition)
{
    return (worldPosition - params.cameraPosition) * params.worldToClipScale;
}

struct Varyings
{
    float4 pos : SV_Position;
    float3 color : COLOR0;
    float2 local : TEXCOORD0;
};

static const float2 QUAD_VERTICES[4] = { float2(-1, -1), float2(1, -1),
                                         float2(-1, 1), float2(1, 1) };

[shader("vertex")]
Varyings vertexMain(uint vertexId: SV_VulkanVertexID, uint instanceId: SV_VulkanInstanceID)
{
    Varyings output;

    uint cellIndex = instanceId / params.cellCapacity;
    uint slotInCell = instanceId % params.cellCapacity;

    if (slotInCell >= min(cellPopulations[cellIndex], params.cellCapacity))
    {
        return output;
    }

    Particle particle = particles[instanceId];

    float2 corner_world_position = particles[instanceId].position + QUAD_VERTICES[vertexId] * params.particleRadius;
    float2 corner_screen_position = worldToScreen(corner_world_position);

    output.pos = float4(corner_screen_position, 0.0, 1.0);
    output.color = randomColor(particle.type, params.particleTypeAmount);
    output.local = QUAD_VERTICES[vertexId];

    return output;
}

[shader("fragment")]
float4 fragmentMain(Varyings i) : SV_Target
{
    if (dot(i.local, i.local) > 1.0)
        discard;
    return float4(i.color, 1.0);
}
