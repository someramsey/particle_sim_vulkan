static const uint MAX_PARTICLE_POLES = 4; // must match cpu
// particle poles can't be moved to a specialization constant because fuckass slang doesnt let you use specialization constants to define ConstantBuffers

struct Particle
{
    float2 position;
    float2 velocity;
    float rotation;
    float angularVelocity;
    uint type;
};

