#version 460
#extension GL_GOOGLE_include_directive : require
#extension GL_EXT_scalar_block_layout : require

#include "../particle.glsl"
#include "../utils/random_color.glsl"
#include "./camera_projection.glsl"

const vec2 QUAD_VERTICES[4] = vec2[](vec2(-1, -1), vec2(1, -1),
                                     vec2(-1, 1), vec2(1, 1));

// must match draw_particles.frag
layout(push_constant, scalar) uniform PushConstants
{
    uint cellCapacity;

    CameraProjection camera;

    float particleRadius;

    uint particleTypeAmount;
    uint particlePoleAmount;
} params;

layout(set = 1, binding = 0, scalar) readonly buffer Particles { Particle particles[]; };
layout(set = 1, binding = 1, scalar) readonly buffer CellPopulations { uint cellPopulations[]; };

layout(location = 0) out vec3 outColor;
layout(location = 1) out vec2 outLocal;
layout(location = 2) flat out vec2 outRotationSinCos;

void main()
{
    uint instanceId = uint(gl_InstanceIndex);
    uint cellIndex = instanceId / params.cellCapacity;
    uint slotInCell = instanceId % params.cellCapacity;

    if (slotInCell >= min(cellPopulations[cellIndex], params.cellCapacity))
    {
        gl_Position = vec4(0.0); // empty slot, degenerate quad
        return;
    }

    Particle particle = particles[instanceId];
    vec2 corner = QUAD_VERTICES[gl_VertexIndex];

    vec2 cornerWorldPosition = particle.position + corner * params.particleRadius;

    gl_Position = vec4(worldToScreen(params.camera, cornerWorldPosition), 0.0, 1.0);
    outColor = randomColor(particle.type, params.particleTypeAmount);
    outLocal = corner;
    outRotationSinCos = vec2(sin(particle.rotation), cos(particle.rotation));
}