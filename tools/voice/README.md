# Voice lines

`make.py` makes the spoken messages of ScMon and ScCoPilot (`crates/sc-voice/assets`). The speech comes from
[Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M) (Apache License 2.0; voices `af_bella` and `am_michael`),
run on this computer with [kokoro-onnx](https://github.com/thewh1teagle/kokoro-onnx) (MIT). The rest (doubling, metal room,
the synthetic tone of the alien ships, the alert tones) is computed by the script: no recordings, nothing from the game.

    pip install kokoro-onnx scipy numpy
    python make.py --model kokoro-v1.0.onnx --voices voices-v1.0.bin --out ../../crates/sc-voice/assets

The two model files are in the kokoro-onnx release `model-files-v1.0`. A new line goes into `LINES` here and into
`Message` in `crates/scmon-model/src/messages.rs`. `--only pull_up terrain` makes just those lines again.
