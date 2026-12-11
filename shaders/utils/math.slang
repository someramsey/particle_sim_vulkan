static const float PI = 3.14159265358979323846;
static const float TWO_PI = 2.0 * PI;

float2 rotateFloat2(float2 v, float sine, float cosine)
{
    return float2(cosine * v.x - sine * v.y, sine * v.x + cosine * v.y);
}

float cross2D(float2 a, float2 b)
{
    return a.x * b.y - a.y * b.x;
}

float wrapPeriodic(float value, float period)
{
    return value - period * floor(value / period);
}

float2 wrapPeriodic(float2 value, float2 period)
{
    return value - period * floor(value / period);
}

float wrapAngle(float angle)
{
    return wrapPeriodic(angle + PI, TWO_PI) - PI;
}
