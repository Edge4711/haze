Haze for macOS (Apple Silicon and Intel, macOS 11 or newer)

1. Unzip, drag Haze.app into Applications.
2. The app is not notarized: the first time, open it, then go to
   System Settings > Privacy & Security and press "Open Anyway".
3. In PC mode macOS asks once for microphone access: allow it, or the
   guitar input stays silent (it is the audio interface's input, not a mic).

Install the BOSS KATANA driver for your amp (MkII or Gen 3) first (the one Tone Studio uses).
Close BOSS Tone Studio while Haze runs: only one program can talk to the amp.
The library lives in ~/Library/Application Support/katana-studio.
The command line works too: Haze.app/Contents/MacOS/haze list
