# Local ASR Model Benchmarks & Catalog Selection

This report captures real-world latency, accuracy, disk footprint, and execution-provider compatibility measurements across local ONNX speech recognition candidates for **Koto**.

All models were evaluated using Koto's target inference stack (`ort 2.0.0-rc.15` / ONNX Runtime `1.31.0` with DirectML and CPU execution providers, plus `parakeet-rs 0.4.4` for FastConformer TDT/EOU models).

---

## Reference Test Environment & Clips

* **CPU:** Intel Core i7-12700K (12th Gen)
* **GPU (DirectML):** NVIDIA GeForce RTX 4070 Ti
* **OS:** Windows (`x86_64-pc-windows-msvc`)
* **Protocol:** 1 warmup inference pass per backend, followed by timed transcription across each model's supported clips (temporary model weights deleted immediately after each run).
* **Audio Corpus:** [manifest.json](audio/manifest.json) (6 reproducible 16 kHz mono WAV clips):
  * `en_jfk_clean.wav` — 11.0s clean English speech
  * `en_jfk_noisy.wav` — 11.0s synthetic 12 dB SNR background-noise variant
  * `en_us-1852__row_000300.wav` — 25.68s longer-form English academic speech
  * `es_419-1664__row_000265.wav` — 10.02s Spanish speech
  * `ja_jp-1744__row_000641.wav` — 10.02s Japanese speech
  * `ar_eg-1672__row_000408.wav` — 10.02s Arabic speech

---

## Summary Results

> Speed is reported as **RTFx** (`audio_duration / inference_time`; higher is faster). Accuracy uses **WER** (Word Error Rate) and **CER** (Character Error Rate; preferred for Japanese/Arabic).

| Model | Disk Size | Best Backend | Load (ms) | `en_jfk_clean` (11s) | `en_jfk_noisy` (11s) | `en_us-1852` (25.7s) | `es_419` (10s) | `ja_jp` (10s) | `ar_eg` (10s) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Parakeet Ultra 0.6B (INT8)** | 892.0 MB | DirectML | 2,176 | 130 ms (84.3x) · 0.0% WER | 90 ms (121.6x) · 0.0% WER | 531 ms (48.4x) · 11.9% WER | 504 ms (19.9x) · 0.0% WER | — | — |
| **Parakeet Ultra 0.6B (INT8)** | 892.0 MB | CPU | 1,846 | 292 ms (37.7x) · 0.0% WER | 311 ms (35.4x) · 0.0% WER | 841 ms (30.5x) · 11.9% WER | 284 ms (35.3x) · 0.0% WER | — | — |
| **Parakeet TDT 0.6B v3 (INT8)** | 639.4 MB | DirectML | 2,385 | 178 ms (61.7x) · 0.0% WER | 111 ms (99.0x) · 0.0% WER | 529 ms (48.6x) · 28.6% WER | 400 ms (25.0x) · 10.0% WER | — | — |
| **Parakeet TDT 0.6B v3 (INT8)** | 639.4 MB | CPU | 1,998 | 398 ms (27.6x) · 0.0% WER | 393 ms (28.0x) · 0.0% WER | 982 ms (26.1x) · 14.3% WER | 370 ms (27.1x) · 10.0% WER | — | — |
| **Parakeet Redux (1.58-bit)** | 397.2 MB | CPU *(DML failed)* | 738 | 595 ms (18.5x) · 0.0% WER | 573 ms (19.2x) · 0.0% WER | 1,327 ms (19.4x) · 11.9% WER | 501 ms (20.0x) · 10.0% WER | — | — |
| **Parakeet Realtime 120M** | 460.5 MB | CPU | 648 | 2,107 ms (5.2x) · 0.0% WER | 1,969 ms (5.6x) · 4.5% WER | 4,424 ms (5.8x) · 42.9% WER | — | — | — |
| **Cohere Transcribe 2 Nano (Q4)** | 520.4 MB | CPU | 1,961 | 430 ms (25.6x) · 0.0% WER | 444 ms (24.8x) · 0.0% WER | 1,460 ms (17.6x) · 14.3% WER | 515 ms (19.5x) · 0.0% WER | 398 ms (25.2x) · 18.8% CER | 1,258 ms (8.0x) · *loop* |
| **Cohere Transcribe 2 Nano (Q4)** | 520.4 MB | DirectML | 4,043 | 1,028 ms (10.7x) · 0.0% WER | 1,045 ms (10.5x) · 0.0% WER | 3,010 ms (8.5x) · 14.3% WER | 1,771 ms (5.7x) · 0.0% WER | 1,398 ms (7.2x) · 18.8% CER | 9,226 ms (1.1x) · *loop* |
| **Whisper Large-v3-Turbo (Q4)** | 726.3 MB | DirectML | 2,095 | 754 ms (14.6x) · 0.0% WER | 754 ms (14.6x) · 0.0% WER | 1,057 ms (24.3x) · 11.9% WER | 891 ms (11.2x) · 0.0% WER | 782 ms (12.8x) · 12.5% CER | 1,054 ms (9.5x) · 4.0% CER |
| **Whisper Large-v3-Turbo (Q4)** | 726.3 MB | CPU | 1,998 | 7,437 ms (1.5x) · 0.0% WER | 7,808 ms (1.4x) · 0.0% WER | 8,250 ms (3.1x) · 11.9% WER | 7,689 ms (1.3x) · 0.0% WER | 7,486 ms (1.3x) · 12.5% CER | 7,620 ms (1.3x) · 11.1% WER |
| **Moonshine Base (INT8)** | 63.6 MB | CPU / DirectML | 793 / 1,288 | *empty* *(leading silence)* | *empty* *(leading silence)* | 1,408 ms (18.2x) · 21.4% WER | — | — | — |
| **Moonshine Streaming Small/Med** | 344.8 / 565.8 MB | Failed | — | — | — | — | — | — | — |

---

## Key Engineering Findings

1. **Autoregressive decoders vs. FastConformer-TDT behave completely differently on GPU vs. CPU:**
   * **Parakeet Ultra 0.6B** runs ~30–38x real-time on CPU and **48–121x real-time** on DirectML, with 0.0% WER on clean/noisy JFK and Spanish.
   * **Cohere Transcribe 2 Nano (Q4)** is **2.5x–3x faster on CPU (17.6–25.6x RT)** than on DirectML (5.7–10.7x RT). Its 450M `MatMulNBits` graph runs cleanly without `GroupQueryAttention` or `If` nodes, but per-token KV-cache decoding over DirectML pays CPU↔GPU sync overhead every token step.
   * **Whisper Large-v3-Turbo (Q4)** shows the exact opposite pattern: its heavy 32-layer encoder always processes a fixed 30s Mel window, making **DirectML ~10x faster than CPU** (754–1,057 ms vs. 7.4–8.2s). On CPU-only laptops, Whisper Turbo runs near 1.3x real-time and will feel sluggish compared to Parakeet or Cohere Nano.

2. **Model-specific quality & reliability findings:**
   * **Parakeet Ultra vs. TDT v3:** Ultra (`892 MB`) noticeably outperformed TDT v3 (`639 MB`) on Spanish (`0.0%` vs. `10.0%` WER) and longer-form English (`11.9%` vs. `14.3%–28.6%` WER) while running just as fast. There is little reason to keep TDT v3 in a streamlined catalog once Ultra is available.
   * **Cohere Transcribe 2 Nano (`clean` mode) caveat:** Achieved `0.0%` WER on clean/noisy English and Spanish and strong Japanese (`18.8%` CER), while `en_us-1852` dropped the trailing citation `"oravec 2002"` and greedy Q4 decoding hit a repetition loop on the Arabic sample (`ar_eg`). Evaluating `q4f16` / `<|verbatim|>` / repetition penalties is recommended before making Cohere Nano the sole non-English default for Arabic.
   * **Whisper Large-v3-Turbo (Q4):** Handled every single language cleanly (`0.0%` EN/ES, `12.5%` JA CER, `4.0%` AR CER), confirming it as the strongest sub-1 GB "covers all bases" fallback when a GPU is present. Note that `begin_suppress_tokens` (`50257`, which equals `eos_token_id`) must only be masked on decoding step 0 or the decoder loops endlessly after finishing the utterance.
   * **Parakeet Redux (Wildcard, `397.2 MB`):** Failed on DirectML (`node_Reshape_5083` error `8007023E`) but ran smoothly on CPU at **~19x real-time** with `11.9%` WER on the 25s clip (even capturing `"2002"`). Strong CPU-only candidate for European languages if an `ort` session forces CPU for Redux.
   * **Moonshine status:** Community `Mazino0/moonshine-streaming-*-onnx` exports failed both on DirectML (`node_view` reshape) and CPU (`Missing Input: present_cross_value_*_orig`), indicating an upstream export issue. Official `onnx-community/moonshine-base-ONNX` (`63.6 MB`) ran at ~18x RT on `en_us-1852` (`21.4%` WER), but emitted empty output on `en_jfk_clean`/`noisy` due to leading silence when fed without VAD trimming.
   * **Parakeet Realtime 120M:** Reliable native streaming at ~5.5x RT on CPU (and 2.4x RT on DirectML — CPU is faster here too because of 160 ms chunk syncs), though accuracy trails the 0.6B models on longer 25s utterances (`42.9%` WER).

---

## Resulting Catalog & Onboarding Direction for Koto

1. **Keep `Parakeet Ultra 0.6B (INT8)`** for European languages + noisy mics + fastest desktop execution (great on both DirectML and CPU).
2. **Add `Cohere Transcribe 2 Nano (Q4)`** (defaulting its execution provider to **CPU** on Windows/macOS unless GPU batching helps!) for 14 major global languages + native `clean` dictation mode, after verifying Arabic/long-tail edge cases (`verbatim` / repetition guard).
3. **Add `Whisper Large-v3-Turbo (Q4)`** as the **99-language fallback** in onboarding (preferring DirectML/CoreML when available so it stays sub-second instead of 7–8s on CPU).
4. **Low-end / Streaming slots:**
   * Keep **`Parakeet Realtime 120M`** (defaulting to **CPU**, which is >2x faster than DirectML for 160 ms streaming chunks!) for lightweight English live captions.
   * For CPU-only / ultra-low-RAM machines, **`Parakeet Redux` (CPU-only, ~397 MB)** or VAD-trimmed **`Moonshine Base` (~63.6 MB)** are viable options depending on whether 25-language coverage or minimal download size matters more.
5. **Keep `Custom Local ONNX`** for power users who want >1 GB models from supported families (`Cohere Transcribe 2 (2B)`, `Nemotron 0.6B FP32/INT8`, etc.).
