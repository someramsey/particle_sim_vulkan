import "./particle";

struct PushConstants
{
    float4 color;
    float2 points[4];
};

[[vk::push_constant]]
PushConstants params;

struct VSOut
{
    float4 pos : SV_Position;
};

[shader("vertex")]
VSOut vertexMain(uint vertexId: SV_VertexID, uint instanceId: SV_InstanceID)
{
    VSOut output;
    output.pos = float4(params.points[vertexId], 0.0, 1.0);
    return output;
}

[shader("fragment")]
float4 fragmentMain(VSOut i) : SV_Target
{
    return params.color;
}
