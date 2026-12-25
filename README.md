# SnipFix

Win+Shift+S stops copying, no program can use the clipboard, and only ending **Snipping Tool** in Task Manager helps? That is what this fixes.

The Snipping Tool on Windows 11 sometimes opens the clipboard and never closes it. While it holds on, nothing else can copy, and clearing the history with Win+V does not help. SnipFix watches for that: once the Snipping Tool has held the clipboard for 3 seconds, it

1. ends the Snipping Tool (Win+Shift+S starts it again),
2. plays a sound,
3. puts your screenshot back into the clipboard, if the Snipping Tool had already saved it.

It uses about 1 MB of memory of its own, needs no administrator rights and does not go online.

## Install

Download `SnipFix.zip` from the [latest release](https://github.com/Nanda070/snip-fix/releases/latest), unpack it where it can stay, open PowerShell in that folder and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

It runs at once and at every sign-in. To remove it, add `-Remove` to the same command.

**Recommended:** let the Snipping Tool save screenshots by itself (its settings, "Automatically save original screenshots"), or run `autosave.ps1`, which switches the same thing on. It gives SnipFix a file to bring back.

## Good to know

- If the Snipping Tool hangs before it has saved the picture, the screenshot is lost. You hear the sound and Ctrl+V does not paste it: take it again.
- Marks you were drawing on a screenshot at that moment are lost.
- `SnipFix.log`, beside the program, says what it did. `SnipFix.dmp` is a record of the last hang for a debugger. It can hold pieces of the Snipping Tool's memory, so do not post it publicly.
- I do not know yet why the Snipping Tool hangs. This is a workaround, not a fix in Microsoft's program, which is not open source.
- Seen with Snipping Tool 11.2610.26.0.

## Build

`cargo build --release` ([Rust](https://rustup.rs) 1.88 or newer, no dependencies). `install.ps1` expects `SnipFix.exe` beside it.

MIT
