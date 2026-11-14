# dxc -spirv "-fspv-target-env=vulkan1.3" -T vs_6_0 -E vertexMain ./src/shader/circle.hlsl -Fo built_shaders/vert.spv
# dxc -spirv "-fspv-target-env=vulkan1.3" -T ps_6_0 -E fragmentMain ./src/shader/circle.hlsl -Fo built_shaders/frag.spv

slangc src/shader/graphics.slang -entry vertexMain   -stage vertex   -o built_shaders/vert.spv
slangc src/shader/graphics.slang -entry fragmentMain -stage fragment -o built_shaders/frag.spv
slangc src/shader/compute.slang -entry computeMain  -stage compute  -o built_shaders/comp.spv