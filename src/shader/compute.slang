import common;

struct PushConstants
{
    float deltaTime;
    uint particleCount;
    float interactionRadius;
};

[[vk::push_constant]]
PushConstants params;

[[vk::binding(0, 0)]]
StructuredBuffer<Particle> inputParticles;

[[vk::binding(1, 0)]]
RWStructuredBuffer<Particle> outputParticles;

static const float REPULSION = 1.0;
static const float DAMPING = 0.99;

[shader("compute")]
[numthreads(64, 1, 1)]
void computeMain(uint3 tid: SV_DispatchThreadID)
{
    uint i = tid.x;
    if (i >= params.particleCount)
        return;

    Particle self = inputParticles[i];
    float2 force = float2(0.0, 0.0);

    for (uint j = 0; j < params.particleCount; j++)
    {
        if (j == i)
            continue;
        float2 d = self.position - inputParticles[j].position;
        float dist = length(d);
        if (dist > 0.0 && dist < params.interactionRadius)
        {
            float falloff = 1.0 - dist / params.interactionRadius;
            force += (d / dist) * falloff;
        }
    }

    float2 vel = (self.velocity + force * REPULSION * params.deltaTime) * DAMPING;
    float2 pos = self.position + vel * params.deltaTime;

    if (pos.x < 0.0)
    {
        pos.x = -pos.x;
        vel.x = -vel.x;
    }
    if (pos.x > 1.0)
    {
        pos.x = 2.0 - pos.x;
        vel.x = -vel.x;
    }
    if (pos.y < 0.0)
    {
        pos.y = -pos.y;
        vel.y = -vel.y;
    }
    if (pos.y > 1.0)
    {
        pos.y = 2.0 - pos.y;
        vel.y = -vel.y;
    }

    Particle result;
    result.position = pos;
    result.velocity = vel;
    outputParticles[i] = result;
}
