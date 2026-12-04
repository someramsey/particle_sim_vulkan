import particle;
import utils.random_color;
import utils.math;

static const float2 QUAD_VERTICES[4] = { float2(-1, -1), float2(1, -1),
                                         float2(-1, 1), float2(1, 1) };

static const float3 POLE_COLOR = float3(0.5, 0.5, 0.5);
static const float POLE_RADIUS = 0.1; // in local space

struct PushConstants
{
    uint cellCapacity;

    float2 cameraPosition;
    float2 worldToClipScale;

    float particleRadius;

    uint particleTypeAmount;
    uint particlePoleAmount;
};

struct Varyings
{
    float4 pos : SV_Position;
    float3 color : COLOR0;
    float2 local : TEXCOORD0;
    nointerpolation float2 rotationSinCos : TEXCOORD1;
};

[[vk::push_constant]]
ConstantBuffer<PushConstants, ScalarDataLayout> params;

[[vk::binding(0, 1)]]
StructuredBuffer<Particle, ScalarDataLayout> particles;

[[vk::binding(1, 1)]]
StructuredBuffer<uint, ScalarDataLayout> cellPopulations;

[[vk::binding(2, 0)]]
ConstantBuffer<float2[MAX_PARTICLE_POLES], ScalarDataLayout> poleOffsets;

float2 worldToScreen(float2 worldPosition)
{
    return (worldPosition - params.cameraPosition) * params.worldToClipScale;
}

[shader("vertex")]
Varyings vertexMain(uint vertexId: SV_VulkanVertexID, uint instanceId: SV_VulkanInstanceID)
{
    Varyings output = (Varyings)0;

    uint cellIndex = instanceId / params.cellCapacity;
    uint slotInCell = instanceId % params.cellCapacity;

    if (slotInCell >= min(cellPopulations[cellIndex], params.cellCapacity))
        return output;

    Particle particle = particles[instanceId];

    float2 cornerWorldPosition = particle.position + QUAD_VERTICES[vertexId] * params.particleRadius;

    output.pos = float4(worldToScreen(cornerWorldPosition), 0.0, 1.0);
    output.color = randomColor(particle.type, params.particleTypeAmount);
    output.local = QUAD_VERTICES[vertexId];

    float sine, cosine;
    sincos(particle.rotation, sine, cosine);
    output.rotationSinCos = float2(sine, cosine);

    return output;
}

[shader("fragment")]
float4 fragmentMain(Varyings varyings) : SV_Target
{
    if (dot(varyings.local, varyings.local) > 1.0)
        discard;

    float3 color = varyings.color;
    float sine = varyings.rotationSinCos.x;
    float cosine = varyings.rotationSinCos.y;

    for (uint pole = 0; pole < params.particlePoleAmount; pole++)
    {
        float2 poleLocal = rotateFloat2(poleOffsets[pole], sine, cosine) / params.particleRadius;
        float2 delta = varyings.local - poleLocal;

        if (dot(delta, delta) < POLE_RADIUS * POLE_RADIUS)
        {
            color = color * POLE_COLOR;
            break;
        }
    }

    return float4(color, 1.0);
}
