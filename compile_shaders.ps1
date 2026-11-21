slangc src/shader/graphics.slang -entry vertexMain -stage vertex -o built_shaders/vert.spv; if ($LASTEXITCODE) { exit 1 }
slangc src/shader/graphics.slang -entry fragmentMain -stage fragment -o built_shaders/frag.spv; if ($LASTEXITCODE) { exit 1 }
slangc src/shader/compute.slang -entry computeMain -stage compute -o built_shaders/comp.spv; if ($LASTEXITCODE) { exit 1 }