float3 hsvToRgb(float3 hsv)
{
    float3 k = abs(frac(hsv.x + float3(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0);
    return hsv.z * lerp(1.0, saturate(k - 1.0), hsv.y);
}

float3 randomColor(uint value, uint typeCount)
{
    float hue = float(value) / float(typeCount);
    return hsvToRgb(float3(hue, 0.55, 0.75));
}
