#version 460
#extension GL_GOOGLE_include_directive : require
#extension GL_EXT_scalar_block_layout : require

#include "../particle.glsl"
#include "../utils/math.glsl"
#include "./camera_projection.glsl"

const float POLE_SHADE = 0.4;
const float POLE_RADIUS = 0.1; // in local space

layout(push_constant, scalar) uniform PushConstants
{
    uint cellCapacity;

    CameraProjection camera;

    float particleRadius;

    uint particleTypeAmount;
    uint particlePoleAmount;
} params;

layout(set = 0, binding = 2, scalar) uniform PoleOffsets {
    vec2 poleOffsets[MAX_PARTICLE_POLES];
};

layout(location = 0) in vec3 inColor;
layout(location = 1) in vec2 inLocal;
layout(location = 2) flat in vec2 inRotationSinCos;

layout(location = 0) out vec4 outFragColor;

void main()
{
    if (dot(inLocal, inLocal) > 1.0)
        discard;

    float sine = inRotationSinCos.x;
    float cosine = inRotationSinCos.y;

    vec2 localWorld = rotateVec2(inLocal * params.particleRadius, -sine, cosine);
    float poleRadius = POLE_RADIUS * params.particleRadius;

    float shade = 1.0;

    for (uint pole = 0; pole < params.particlePoleAmount; pole++)
    {
        vec2 delta = localWorld - poleOffsets[pole];
        float hit = step(dot(delta, delta), poleRadius * poleRadius);
        shade = mix(shade, POLE_SHADE, hit);
    }

    outFragColor = vec4(inColor * shade, 1.0);
}
