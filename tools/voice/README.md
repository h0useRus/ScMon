# Voice lines

`make.py` makes the spoken messages of ScMon and ScCoPilot (`crates/sc-voice/assets`). The speech comes from
[Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M) (Apache License 2.0; voices `af_bella` and `am_michael`),
run on this computer with [kokoro-onnx](https://github.com/thewh1teagle/kokoro-onnx) (MIT). The rest (doubling, metal room,
the synthetic tone of the alien ships, the alert tones) is computed by the script: no recordings, nothing from the game.

    pip install kokoro-onnx scipy numpy
    python make.py --model kokoro-v1.0.onnx --voices voices-v1.0.bin --out ../../crates/sc-voice/assets

The two model files are in the kokoro-onnx release `model-files-v1.0`. `--only pull_up terrain`
makes just those lines again.

## A new message

Only ScMon has to know it: ScCoPilot, also an older one, shows it with the text and style it comes with, and asks ScMon
for its recording.

1. `crates/scmon-model/src/messages.rs`: the variant of `Message`, its place in `ALL` (most urgent first) and in `GROUPS`;
   the compiler asks for the name and the text. The style, a threshold and how it is said where they are not the usual.
2. `crates/scmon/src/messages.rs`: when it is in force (`Finder::find`, or `News` for something that happened).
3. `LINES` in `make.py`, run it with `--only`, and add the name to `clips` in `crates/sc-voice/src/lib.rs`.
   One said on foot has the human voice alone, without tones: `HUMAN` there, `clip!(human ..)` here.
4. `message-<name>` in `lang/scmon`, what the settings say about it, in every language.

The tests find a step that was left out, except the first two. Fields of `ActiveMessage` are only added, never renamed or
taken away: the apps in use read them.
