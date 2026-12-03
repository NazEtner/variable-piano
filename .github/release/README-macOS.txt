Variable Piano (macOS, universal: Apple silicon and Intel)

Install:
  Copy "Variable Piano.vst3" to  ~/Library/Audio/Plug-Ins/VST3/
  Copy "Variable Piano.clap" to  ~/Library/Audio/Plug-Ins/CLAP/
Then rescan plugins in your DAW.

The plugins are not signed or notarized. If macOS refuses to load them,
remove the quarantine flag in Terminal:
  xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/VST3/"Variable Piano.vst3"
  xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/CLAP/"Variable Piano.clap"

Standalone (no DAW):
  ./variable_piano_standalone   (--help lists all options)

License: GPL-3.0-or-later (see LICENSE.txt).
Source: https://github.com/NazEtner/variable-piano
