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
StructuredBuffer<Particle> particles;

[[vk::binding(1, 0)]]
StructuredBuffer<uint> cellPopulations;

float2 worldToScreen(float2 worldPosition)
{
    float2 viewPosition = (worldPosition - params.cameraPosition) * params.cameraZoom;
    return viewPosition / float2(params.aspectRatio, 1);
}

struct Varyings
{
    float4 pos : SV_Position;
    float3 color : COLOR0;
    float2 local : TEXCOORD0;
};

[shader("vertex")]
Varyings vertexMain(uint vertexId: SV_VulkanVertexID, uint instanceId: SV_VulkanInstanceID)
{
    static const float2 corners[4] = { float2(-1, -1), float2(1, -1),
                                       float2(-1, 1), float2(1, 1) };

    Varyings output;

    output.color = float3(0.5, 0.3, 0.1);
    output.local = corners[vertexId];

    uint cellIndex = instanceId / params.cellCapacity;
    uint slotInCell = instanceId % params.cellCapacity;

    if (slotInCell >= min(cellPopulations[cellIndex], params.cellCapacity))
    {
        return output;
    }

    Particle particle = particles[instanceId];

    float2 corner_world_position = particles[instanceId].position + corners[vertexId] * params.particleRadius;
    float2 corner_screen_position = worldToScreen(corner_world_position);

    output.pos = float4(corner_screen_position, 0.0, 1.0);

    return output;
}

[shader("fragment")]
float4 fragmentMain(Varyings i) : SV_Target
{
    if (dot(i.local, i.local) > 1.0)
        discard;
    return float4(i.color, 1.0);
}
