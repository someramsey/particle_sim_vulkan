#ifndef RANDOM_COLOR_GLSL
#define RANDOM_COLOR_GLSL

vec3 hsvToRgb(vec3 hsv)
{
    vec3 k = abs(fract(hsv.x + vec3(1.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0);
    return hsv.z * mix(vec3(1.0), clamp(k - 1.0, 0.0, 1.0), hsv.y);
}

vec3 randomColor(uint value, uint typeCount)
{
    float hue = float(value) / float(typeCount);
    return hsvToRgb(vec3(hue, 0.55, 0.75));
}

#endif
