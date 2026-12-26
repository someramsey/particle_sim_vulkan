#version 460
#extension GL_GOOGLE_include_directive : require
#extension GL_EXT_scalar_block_layout : require

#include "./camera_projection.glsl"

layout(push_constant, scalar) uniform PushConstants
{
    CameraProjection camera;
    vec2 minCorner;
    vec2 maxCorner;
    vec3 color;
} params;

void main()
{
    vec2 minCorner = params.minCorner;
    vec2 maxCorner = params.maxCorner;

    vec2 corners[4] = vec2[](
        minCorner,
        vec2(maxCorner.x, minCorner.y),
        vec2(minCorner.x, maxCorner.y),
        maxCorner);

    gl_Position = vec4(worldToScreen(params.camera, corners[gl_VertexIndex]), 0.0, 1.0);
}