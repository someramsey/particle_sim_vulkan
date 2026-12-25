# Particle Simulator

This is a Vulkan based particle simulator running on Rust with ash and winit.

## Building

To build the project you need the following:

- Cargo (obviously)
- `shaderc`, preferably from the LunarG Vulkan SDK. (It uses the `VULKAN_SDK` or alternatively `SHADERC_LIB_DIR` envs).

The shaders are compiled automatically by `build.rs` during `cargo build` with a Vulkan Target for 1.2

#### Tool Versions

- Cargo 1.89.0
- Vulkan SDK 1.4.363.1 (shaderc 2026.4)

<details>
<summary>Bundled shader tools</summary>

- <sub>spirv-tools v2022.4-1347-gef96ed76 </sub>
- <sub>glslang 11.1.0-1566-ge1b562a8 </sub>

</details>

<sub> _Other versions might also work._ </sub>

_Recommended extension for shaders: [GLSL IntelliSense by Pablo De Groot](https://marketplace.visualstudio.com/items?itemName=pablodegroot.glsl-intellisense)_