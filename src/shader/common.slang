struct Particle
{
    float2 position;
    float2 velocity;
};

struct PushConstants
{
    float time;
    float aspect;
    float deltaTime;
    uint particleCount;
    float interactionRadius;
};

[[vk::push_constant]]
PushConstants params;
