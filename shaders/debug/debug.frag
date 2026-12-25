#version 460

layout(push_constant) uniform PushConstants
{
    vec4 color;
    vec2 points[4];
} params;

layout(location = 0) out vec4 outFragColor;

void main()
{
    outFragColor = params.color;
}
