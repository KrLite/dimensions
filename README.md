<img src="docs/obsidian.png" width="112" alt="">

# Dimensions

**Work in Progress (WIP)** — Features and platform support are still evolving.

Dimensions is a desktop launcher and workspace for Minecraft: Java Edition. It brings instances, worlds, and servers into one library so you can switch between playing, building modpacks, and testing mods.

## Features

- Create isolated instances with a choice of Minecraft versions and mod loaders, or start from a modpack.
- Manage mods, check dependencies before launch, and inspect logs when something goes wrong.
- Browse worlds across instances, back up saves, and join servers with a preferred instance and account.
- Run multiple clients side by side to test multiplayer behavior.

## Technology

Flutter and Prism UI power the desktop interface. A Rust core handles installation, accounts, game sessions, and save management. The two communicate through `flutter_rust_bridge`.

## License

Dimensions is licensed under the [GNU General Public License v3.0](LICENSE). Third-party assets remain subject to their respective licenses.
