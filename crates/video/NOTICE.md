# Sources

- [wcap](https://github.com/mmozeiko/wcap) by Mārtiņš Možeiko, commit aa25ccb, public domain (Unlicense): the way windows
  are captured, H.264 and AAC are written with Media Foundation, and the sound of one application is recorded
  (`src/capture.rs`, `src/encoder.rs`, `src/sound.rs`).
- [displayrecorder](https://github.com/robmikh/displayrecorder) by Robert Mikhayelyan, commit 8c93e54, MIT, below: scaling
  and colour conversion on the graphics chip (`src/gpu.rs`).
- [OBS Studio](https://github.com/obsproject/obs-studio), GPL-2.0: no code. Its behaviour was the model for the steady
  frame rate, the file that survives a crash and the quality settings.

## displayrecorder

MIT License

Copyright (c) 2021 Robert Mikhayelyan

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
