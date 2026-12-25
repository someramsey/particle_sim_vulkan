# Particle Simulator

This is a vulkan based particle simulator running on rust with ash and winit

## Building

To build the project you need the following:

- Cargo (obviously)
- Slang installation (preferably from LunarG Vulkan SDK, discovered with `VULKAN_SDK` env. Otherwise set `SLANG_DIR` to its path directly)

The shaders are compiled automatically by build.rs during cargo build.

Used versions are Cargo 1.89.0 and slangc 2026.17-25-gc7954ebd1. Other versions may also work.
