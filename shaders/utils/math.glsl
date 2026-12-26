#ifndef MATH_GLSL
#define MATH_GLSL

const float PI = 3.14159265358979323846;
const float TWO_PI = 2.0 * PI;

vec2 rotateVec2(vec2 v, float sine, float cosine)
{
    return vec2(cosine * v.x - sine * v.y, sine * v.x + cosine * v.y);
}

float cross2D(vec2 a, vec2 b)
{
    return a.x * b.y - a.y * b.x;
}

float wrapPeriodic(float value, float period)
{
    return value - period * floor(value / period);
}

vec2 wrapPeriodic(vec2 value, vec2 period)
{
    return value - period * floor(value / period);
}

float wrapAngle(float angle)
{
    return wrapPeriodic(angle + PI, TWO_PI) - PI;
}

#endif
