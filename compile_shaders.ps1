slangc src/shader/graphics.slang -entry vertexMain -stage vertex -o built_shaders/vert.spv; if ($LASTEXITCODE) { exit 1 }
slangc src/shader/graphics.slang -entry fragmentMain -stage fragment -o built_shaders/frag.spv; if ($LASTEXITCODE) { exit 1 }

slangc src/shader/compute.slang -entry main -stage compute -o built_shaders/comp.spv; if ($LASTEXITCODE) { exit 1 }


slangc src/shader/debug.slang -entry vertexMain -stage vertex -o built_shaders/debug_vert.spv; if ($LASTEXITCODE) { exit 1 }
slangc src/shader/debug.slang -entry fragmentMain -stage fragment -o built_shaders/debug_frag.spv; if ($LASTEXITCODE) { exit 1 }