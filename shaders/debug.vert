#version 460

layout(push_constant) uniform PushConstants
{
    vec4 color;
    vec2 points[4];
} params;

void main()
{
    gl_Position = vec4(params.points[gl_VertexIndex], 0.0, 1.0);
}
