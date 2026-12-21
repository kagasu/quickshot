# Quickshot

![](https://github.com/user-attachments/assets/5b87ef50-b3dc-4923-8163-96fe1b0adbc5)

Windows tray app for quick screenshots and OCR. Replace SnippingTool.exe

## Features
- No installer
- Small single binary (~1MB)
- Low memory usage (~1MB)
- Lag-free
- Capture a region
- OCR

## Usage

| Shortcut | Action |
| --- | --- |
| `Shift` + `Win` + `S` | Capture a region and copy it to the clipboard (DIB + PNG) |
| `Shift` + `Win` + `T` | OCR a region and copy the recognized text to the clipboard |

Drag to select a region. Right-click or `Esc` to cancel.

## Build

```sh
cargo build --release
```
