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

layout(location = 0) out vec4 outFragColor;

void main()
{
    outFragColor = vec4(params.color, 1.0);
}
