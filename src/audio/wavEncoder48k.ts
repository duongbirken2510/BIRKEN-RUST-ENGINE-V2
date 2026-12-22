/**
 * Zero-FFmpeg Browser Audio -> 48 kHz 16-bit Mono RIFF WAV Encoder.
 * - Captures 5 seconds of raw microphone PCM via WebAudio OR decodes any uploaded audio file (.wav, .mp3, .m4a, .ogg)
 * - Resamples cleanly to 48,000 Hz Mono 16-bit PCM with a standard 44-byte RIFF `WAVE` header
 * - Enables `VieNeu-TTS-Rust` Zero-Shot Voice Cloning on any customer Windows/macOS machine with ZERO `ffmpeg` installed!
 */

const TARGET_SAMPLE_RATE = 48_000;

export function encodeFloat32ToWav48kMono(samples: Float32Array, inputSampleRate: number): Blob {
  const resampled =
    inputSampleRate === TARGET_SAMPLE_RATE
      ? samples
      : resampleLinear(samples, inputSampleRate, TARGET_SAMPLE_RATE);

  // Normalize peak gently to -1.5 dBFS (0.84) if speech is quiet, preventing clipping
  let peak = 0;
  for (let i = 0; i < resampled.length; i++) {
    const a = Math.abs(resampled[i]);
    if (a > peak) peak = a;
  }
  const gain = peak > 0.03 ? Math.min(2.6, 0.85 / peak) : 1.0;

  const dataByteLen = resampled.length * 2;
  const buffer = new ArrayBuffer(44 + dataByteLen);
  const view = new DataView(buffer);

  writeAscii(view, 0, 'RIFF');
  view.setUint32(4, 36 + dataByteLen, true);
  writeAscii(view, 8, 'WAVE');
  writeAscii(view, 12, 'fmt ');
  view.setUint32(16, 16, true); // PCM fmt chunk size
  view.setUint16(20, 1, true); // AudioFormat = 1 (Linear PCM)
  view.setUint16(22, 1, true); // NumChannels = 1 (Mono)
  view.setUint32(24, TARGET_SAMPLE_RATE, true);
  view.setUint32(28, TARGET_SAMPLE_RATE * 2, true); // ByteRate
  view.setUint16(32, 2, true); // BlockAlign
  view.setUint16(34, 16, true); // BitsPerSample = 16
  writeAscii(view, 36, 'data');
  view.setUint32(40, dataByteLen, true);

  let offset = 44;
  for (let i = 0; i < resampled.length; i++) {
    const s = Math.max(-1, Math.min(1, resampled[i] * gain));
    view.setInt16(offset, s < 0 ? s * 0x8000 : s * 0x7fff, true);
    offset += 2;
  }

  return new Blob([buffer], { type: 'audio/wav' });
}

function resampleLinear(input: Float32Array, fromRate: number, toRate: number): Float32Array {
  if (input.length === 0 || fromRate <= 0) return input;
  const ratio = fromRate / toRate;
  const outLen = Math.max(1, Math.round(input.length / ratio));
  const out = new Float32Array(outLen);
  for (let i = 0; i < outLen; i++) {
    const pos = i * ratio;
    const idx = Math.floor(pos);
    const frac = pos - idx;
    const s0 = input[Math.min(idx, input.length - 1)];
    const s1 = input[Math.min(idx + 1, input.length - 1)];
    out[i] = s0 + (s1 - s0) * frac;
  }
  return out;
}

function writeAscii(view: DataView, offset: number, text: string) {
  for (let i = 0; i < text.length; i++) {
    view.setUint8(offset + i, text.charCodeAt(i));
  }
}

/**
 * Converts ANY browser-decodable audio file (.wav, .mp3, .m4a, .webm) to a clean 4–8s 48kHz 16-bit Mono RIFF WAV Blob.
 */
export async function convertUploadedAudioFileToWav48k(file: File): Promise<Blob> {
  const arrayBuf = await file.arrayBuffer();
  const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
  const ctx = new AudioCtx({ sampleRate: TARGET_SAMPLE_RATE });
  try {
    const decoded = await ctx.decodeAudioData(arrayBuf.slice(0));
    const maxFrames = Math.min(decoded.length, Math.round(decoded.sampleRate * 8.5)); // cap at 8.5s optimal clone window
    const mono = new Float32Array(maxFrames);
    const chCount = decoded.numberOfChannels;
    for (let ch = 0; ch < chCount; ch++) {
      const data = decoded.getChannelData(ch);
      for (let i = 0; i < maxFrames; i++) {
        mono[i] += data[i] / chCount;
      }
    }
    return encodeFloat32ToWav48kMono(mono, decoded.sampleRate);
  } finally {
    void ctx.close().catch(() => {});
  }
}

export interface MicRecordingSession {
  stop: () => Promise<Blob>;
  cancel: () => void;
}

export async function startMicWav48kRecorder(
  onLevelAndElapsed: (rmsPct: number, elapsedSec: number) => void,
  autoStopAfterSec = 5.5
): Promise<MicRecordingSession> {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: {
      channelCount: 1,
      sampleRate: TARGET_SAMPLE_RATE,
      echoCancellation: true,
      noiseSuppression: true,
      autoGainControl: true,
    },
  });

  const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
  const ctx = new AudioCtx({ sampleRate: TARGET_SAMPLE_RATE });
  const source = ctx.createMediaStreamSource(stream);
  const processor = ctx.createScriptProcessor(4096, 1, 1);
  const silentGain = ctx.createGain();
  silentGain.gain.value = 0;

  const chunks: Float32Array[] = [];
  let totalFrames = 0;
  let stopped = false;
  const startedAt = performance.now();

  let resolveAutoStop: ((blob: Blob) => void) | null = null;

  const cleanup = () => {
    if (stopped) return;
    stopped = true;
    try {
      processor.disconnect();
      source.disconnect();
      silentGain.disconnect();
    } catch {}
    stream.getTracks().forEach((t) => t.stop());
    void ctx.close().catch(() => {});
  };

  const finalizeBlob = (): Blob => {
    const merged = new Float32Array(totalFrames);
    let offset = 0;
    for (const c of chunks) {
      merged.set(c, offset);
      offset += c.length;
    }
    return encodeFloat32ToWav48kMono(merged, ctx.sampleRate);
  };

  processor.onaudioprocess = (ev) => {
    if (stopped) return;
    const input = ev.inputBuffer.getChannelData(0);
    const copy = new Float32Array(input.length);
    copy.set(input);
    chunks.push(copy);
    totalFrames += copy.length;

    let sumSq = 0;
    for (let i = 0; i < copy.length; i++) {
      sumSq += copy[i] * copy[i];
    }
    const rms = Math.sqrt(sumSq / Math.max(1, copy.length));
    const pct = Math.min(100, Math.round(Math.pow(rms * 4.2, 0.7) * 100));
    const elapsedSec = (performance.now() - startedAt) / 1000;
    onLevelAndElapsed(pct, elapsedSec);

    if (elapsedSec >= autoStopAfterSec && resolveAutoStop) {
      const cb = resolveAutoStop;
      resolveAutoStop = null;
      cleanup();
      cb(finalizeBlob());
    }
  };

  source.connect(processor);
  processor.connect(silentGain);
  silentGain.connect(ctx.destination);

  return {
    stop: async () => {
      cleanup();
      return finalizeBlob();
    },
    cancel: () => {
      resolveAutoStop = null;
      cleanup();
    },
  };
}
