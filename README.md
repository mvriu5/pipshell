![PipShell — A native PowerShell terminal for Windows](docs/images/pipshell.svg)

# PipShell

PipShell runs Windows PowerShell in independent tabs. Start a build in one tab and work in another. Each tab keeps up to 5,000 lines of scrollback.

The compact prompt shows the end of long paths, such as `C:\…\Desktop\Projects>`. PipShell displays ANSI colors and truecolor. PowerShell and PSReadLine supply command highlighting.

## Run locally

Use Windows 11 or Windows 10 with ConPTY, a current MSVC Rust toolchain, and Visual Studio Build Tools with Desktop development with C++ and the Windows SDK.

```powershell
cargo run --locked
```

## Tabs and shortcuts

At the PowerShell prompt, type the start of a command to see a gray suggestion. Press **Tab** to insert it without running it. With no suggestion, Tab keeps its usual behavior. PipShell matches single-line commands that fit on the current row. It prioritizes the active tab, then frequency and recency, using up to 500 commands. On startup it reads the default Windows PowerShell PSReadLine history. At a blank prompt only commands from the current tab are suggested. Start a command with a space to exclude it from these suggestions.

| Action | Keyboard or mouse |
| --- | --- |
| Open PowerShell | Click **+** or press **Ctrl+T** |
| Switch tabs | **Ctrl+Tab** or **Ctrl+Shift+Tab** to go back |
| Rename a tab | Double-click its name, then **Enter** to save or **Esc** to cancel |
| Swap two tabs | Drag one tab onto the other |
| Close a tab | Click **×** on the tab, middle-click it, or press **Ctrl+W** |
| Copy | Drag to select text, then press **Ctrl+C** |
| Open a web link | Hover over an HTTP or HTTPS address to underline it, then click to open it in your default browser. Drag to select it instead. |
| Interrupt a command | **Ctrl+C** with no selection |
| Paste | **Ctrl+V**. Line breaks can execute commands |
| Scroll through output | Mouse wheel |
| Move the window | Drag an empty part of the tab bar |

Close the **window** with its top-right **×** to keep your layout. On the next launch, PipShell restores the tab names, order, active tab, and working folders. Each tab starts a fresh shell. Processes and previous output do not carry over.

Closing an individual tab ends its shell immediately and removes the tab from the layout. Closing the last tab closes the window.

## Build and test

PipShell uses Rust, GPUI for rendering, ConPTY for console sessions, and a VT100 parser per tab.

```powershell
cargo test --locked
cargo build --release --locked
```

The executable is `target\release\pipshell.exe`.
