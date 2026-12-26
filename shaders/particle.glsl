#ifndef PARTICLE_GLSL
#define PARTICLE_GLSL

const uint MAX_PARTICLE_POLES = 4; // must match cpu

struct Particle
{
    vec2 position;
    vec2 velocity;
    float rotation;
    float angularVelocity;
    uint type;
};

#endif
