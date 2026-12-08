# Koto

A local-first desktop speech-to-text app for **Windows** and **macOS**, built with **Rust** and **Rune**.

> **Status:** Early development — building out the Rune UI shell and feature milestones.

---

## What Koto Is About

- **100% Local & Private:** Audio capture, voice activity detection, transcription, and dictation history all run locally on your machine with zero cloud dependencies.
- **Native Desktop Feel:** Built in Rust with [Rune](https://github.com/anomalyco/rune) for a responsive GPU-rendered UI, native window materials, and low memory overhead.
- **Fast Local Speech Recognition:** Powered by ONNX Runtime (`ort`) with **Parakeet Ultra 0.6B** (plus lightweight model options), downloaded on demand so the repo stays lean.
- **Stay Oriented While Speaking:** Pairs a main Settings & History workspace with a non-activating floating capture pill and live active transcript when dictating into other apps.
- **Clipboard-Safe Injection & Safe Mode:** Restores focus to your origin window to paste cleanly (restoring your clipboard afterward), or locks to Clipboard-Only mode automatically when protected games/anti-cheat processes are running.

## License

[MIT](LICENSE)
