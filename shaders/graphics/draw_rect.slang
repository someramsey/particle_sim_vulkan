import "./camera_projection";

struct PushConstants
{
    CameraProjection camera;
    float2 minCorner;
    float2 maxCorner;
    float3 color;
};

[[vk::push_constant]]
ConstantBuffer<PushConstants, ScalarDataLayout> params;

[shader("vertex")]
float4 vertexMain(uint vertexId: SV_VulkanVertexID) : SV_Position
{
    float2 min = params.minCorner;
    float2 max = params.maxCorner;

    float2 corners[4] = {
        min,
        float2(max.x, min.y),
        float2(min.x, max.y),
        max
    };

    return float4(params.camera.worldToScreen(corners[vertexId]), 0.0, 1.0);
}

[shader("fragment")]
float4 fragmentMain() : SV_Target
{
    return float4(params.color, 1.0);
}
