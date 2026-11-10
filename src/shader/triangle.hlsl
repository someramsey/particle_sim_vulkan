struct VSOut {
    float4 pos : SV_Position;
    float3 color : COLOR0;
};

VSOut vertexMain(uint vid : SV_VertexID) {
    static const float2 positions[3] = {
        float2( 0.0, -0.5),
        float2( 0.5,  0.5),
        float2(-0.5,  0.5)
    };
    static const float3 colors[3] = {
        float3(1, 0, 0),
        float3(0, 1, 0),
        float3(0, 0, 1)
    };

    VSOut o;
    o.pos = float4(positions[vid], 0.0, 1.0);
    o.color = colors[vid];
    return o;
}

float4 fragmentMain(VSOut i) : SV_Target {
    return float4(i.color, 1.0);
}