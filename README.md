# PipShell

Ein Windows-Terminal in Rust mit GPUI, ConPTY und einem eigenen VT100-Bildschirm pro Tab. PipShell startet Windows PowerShell im Arbeitsverzeichnis des Prozesses. Das Menü neben dem Plus bietet zusätzlich die Eingabeaufforderung an.

## Bedienung

| Aktion | Tastatur oder Maus |
| --- | --- |
| PowerShell öffnen | Plus oder Strg+T |
| CMD öffnen | Pfeil neben Plus oder Strg+Umschalt+T |
| Tabs wechseln | Strg+Tab, rückwärts mit Umschalt |
| Tab schließen | ×, Mittelklick oder Strg+W |
| Kopieren | Mit der Maus markieren und Strg+C drücken |
| Laufenden Befehl abbrechen | Strg+C ohne Auswahl |
| Einfügen | Strg+V |
| Verlauf ansehen | Mausrad, bis zu 5.000 Zeilen pro Tab |
| Fenster verschieben | Freien Bereich der Tab-Leiste ziehen |

Ein mintfarbener Punkt im Hintergrund-Tab zeigt neue Ausgabe an. Beendete Prozesse behalten ihre letzte Ausgabe und zeigen den Exit-Code unten an. Schließen eines laufenden Tabs beendet dessen Shell sofort. Mit dem letzten Tab schließt das Fenster.

PipShell stellt ANSI-Farben einschließlich Truecolor dar. Die Syntaxfarben der Eingabe kommen von der Shell, etwa von PSReadLine. Programme ohne Farbcodes zeigen einfachen Text. Beim Einfügen können Zeilenumbrüche Befehle auslösen.

## Entwicklung

Benötigt werden Windows 11 oder Windows 10 mit ConPTY, eine aktuelle Rust-Toolchain für MSVC, Visual Studio Build Tools mit C++ und Windows SDK.

```powershell
cargo run --locked
cargo test --locked
cargo build --release --locked
```

Der optimierte Build liegt in `target/release/pipshell.exe`. Das Icon wird beim Kompilieren eingebettet.

Der Debug-Build bietet mit `cargo run -- --smoke-test` einen kurzen Fenstertest für die Standard-Prompts von PowerShell und CMD. Er benötigt ein sichtbares Fenster und schließt es nach dem Test.
