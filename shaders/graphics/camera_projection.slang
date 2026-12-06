struct CameraProjection
{
    float2 position;
    float2 worldToClipScale;

    float2 worldToScreen(float2 worldPosition)
    {
        return (worldPosition - position) * worldToClipScale;
    }
}