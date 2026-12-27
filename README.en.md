# MdOku

[Türkçe](README.md)

A simple, fast Markdown reader for Windows. One `.exe` under 1 MB. No embedded browser, no CPU use while idle, and it never goes online by itself.

![MdOku in light theme](docs/acik.png)

## Usage

Drop a `.md` file on the window, or click the window to pick one. Everything else is in the right-click menu.

| Action | Shortcut |
|---|---|
| Open | `Ctrl+O` |
| Find, next, previous | `Ctrl+F`, `F3`, `Shift+F3` |
| Contents | `Ctrl+B` |
| Edit in Notepad | `Ctrl+E` |
| Print / PDF | `Ctrl+P` |
| Zoom | `Ctrl` + mouse wheel, `Ctrl+0` |
| Back from a link | `Alt+Left` |

- The view refreshes when another program changes the file.
- Files open where you stopped reading.
- Theme, font and text width are under **View** in the right-click menu.
- The interface is in Turkish or English, following your Windows language.

PDF from the command line: `MdOku.exe --pdf output.pdf document.md`

## Privacy

- Remote images are not downloaded; they appear as links.
- A link in a document cannot run a program. Local files other than Markdown are only shown in their folder.
- Settings and the recent files list stay on this computer in `%LOCALAPPDATA%\MdOku`. You can clear the list from the right-click menu.

## Limits

SVG images, math and Mermaid diagrams are not rendered. The app is unsigned, so Windows may show a warning the first time you open it.

## Building

You need [Rust](https://rustup.rs) and the Visual Studio C++ tools.

```powershell
cargo build --release
```

If the folder path is very long the linker may fail with error `1104`; move the project to a shorter path.

## License

[MIT](LICENSE)

Licenses of bundled libraries: [THIRD-PARTY.md](THIRD-PARTY.md)
