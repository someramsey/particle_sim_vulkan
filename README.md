# Particle Simulator (WIP)

This is a Vulkan based particle simulator written in Rust and GLSL.

A particle has a core and several interaction poles around it, which are meant to represent the valence slots of an atom. You can define several particle types and configure the interaction between every single pole of every single type. 

https://github.com/user-attachments/assets/b386a603-24c6-4ff3-95de-ec65dedd647f

## Building

To build the project you need the following:

- Cargo (obviously)
- `shaderc`, preferably from the LunarG Vulkan SDK. (It uses the `VULKAN_SDK` or alternatively `SHADERC_LIB_DIR` envs).

The shaders are compiled automatically by `build.rs`.

#### Tool Versions

- Cargo 1.89.0
- Vulkan SDK 1.4.363.1 (shaderc 2026.4)

<details>
<summary>Bundled shader tools</summary>

- <sub>spirv-tools v2022.4-1347-gef96ed76</sub>
- <sub>glslang 11.1.0-1566-ge1b562a8</sub>

</details>

<sub>_Other versions might also work._</sub>

_Recommended extension for shaders: [GLSL IntelliSense by Pablo De Groot](https://marketplace.visualstudio.com/items?itemName=pablodegroot.glsl-intellisense)_


## Controls

The app starts with an empty world so you need to generate a new one from the top menu. You can also save the current state there and load it again.

Right click to pan <br>
Scroll to zoom

**Shortcuts:** <br>
1-9: tools <br>
Space: pause/resume <br>
B: Step one frame

## Simulation details

The rendering is separate from the physics and each step uses a fixed deltatime, so you can watch a huge world even if a single step takes several second.

To handle the physics, I wrote a custom spatial grid. It divides the world into cells, with a fixed number of particle slots.

There are two particle buffers. Each step reads from one and writes every particle into its cell in the other, and on the next step they are swapped. If a particle is trying enter a cell that is full, then it is forced back into its previous cell.



### References for learning

- https://m.youtube.com/watch?v=DC9FBRQKNck&pp=0gcJCWcCo7VqN5tD
- https://www.howtovulkan.com/
