---
title: Download Rustifly
description: Install Rustifly and keep your library and preferences when updating.
nav_order: 1
---

## Windows

Download the MSI or the portable ZIP from the [latest release](https://github.com/zekovdev/rustifly/releases/latest).
Run the installer or extract the entire ZIP before opening `rustifly.exe`.
See [Start listening](../../README.md#start-listening) for sign-in and playback.

The installed app uses your Windows account. [Settings and files](../_reference/settings-and-files.md)
lists its folders. Keep them when you update. To remove the program, use
**Settings → Apps → Installed apps → Rustifly**.

### Windows ZIP

For a portable build with its own preferences, see [portable copies](../_reference/settings-and-files.md#portable-copies).
The MSI and the portable ZIP use different storage locations.

## Linux

To build locally from an authorized checkout, see the [build instructions](getting-started.md#build-from-source).
Use a matching Rustifly package for your distribution if one is available.

## macOS

Use the Rustifly app bundle for your architecture or build from the project checkout.
Settings and caches are stored under the `me.zekovdev.rustifly` identifier.

## Build from source

From the repository root, run `cargo build --locked --release --bin rustifly`.
