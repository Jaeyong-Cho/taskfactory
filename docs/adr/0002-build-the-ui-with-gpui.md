# Build the UI with GPUI

The app must run on macOS, Linux and Windows and be written entirely in Rust, so we build it on GPUI, the framework behind Zed, with `gpui-kit` for components such as virtualised tables and text inputs. Both are young and their APIs still change, so we pin their versions.

## Considered Options

- **Tauri**: the OS webview makes text input and styling easy, but the UI would be written in TypeScript.
- **egui**: pure Rust and simpler, but it needs a bundled Korean font and feels less native.
