#ifndef CAMERA_PROJECTION_GLSL
#define CAMERA_PROJECTION_GLSL

struct CameraProjection
{
    vec2 position;
    vec2 worldToClipScale;
};

vec2 worldToScreen(CameraProjection camera, vec2 worldPosition)
{
    return (worldPosition - camera.position) * camera.worldToClipScale;
}

#endif
