# Playback test material

All fixtures are original synthetic stereo sweeps, generated at 48 kHz with FFmpeg 8.1. They contain no recordings or embedded artwork.

```text
aevalsrc=0.25*sin(2*PI*(150+100*t)*t)|0.25*sin(2*PI*(220+80*t)*t):s=48000:d=3
```

The 3-second files preserve the exact compressed packets from the offline v0.9 baseline. The 24-bit ALAC and 16-bit big-endian AIFF fixtures contain the first 120 ms. Keep the encoded files fixed so a new encoder cannot move a packet boundary or change the priming delay of a regression test.

Run `cargo test --locked --release -p forma-audio --test playback_accuracy`. No FFmpeg installation, network stream or audio output is required to run these tests.
