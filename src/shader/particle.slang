static const uint MAX_PARTICLE_POLES = 4; // must match cpu

struct Particle
{
    float2 position;
    float2 velocity;
    float rotation;
    float angularVelocity;
    uint type;
};

