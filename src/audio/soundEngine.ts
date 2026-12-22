/**
 * 5-Layer Anti-Cut WebAudio Voice & Procedural SFX Engine.
 * - Strictly decodes all `/api/tts` audio (`audio/wav` 48kHz VieNeu & `audio/mpeg` Cloud Neural) via
 *   `AudioContext.decodeAudioData` -> `AudioBufferSourceNode` (ZERO `new Audio()` per line!).
 * - Priority queue (`gift` > `follow` > `chat`) with 250ms inter-sentence breath gap and 10s watchdog.
 */

import type { AudioSettings } from '../live/types';

interface QueuedSpeech {
  text: string;
  priority: number;
  voiceOverride?: string;
  emotionOverride?: string;
}

class BirkenSoundEngine {
  private ctx: AudioContext | null = null;
  private queue: QueuedSpeech[] = [];
  private speaking = false;
  private activeSource: AudioBufferSourceNode | null = null;
  private bgmGain: GainNode | null = null;
  private bgmOscs: OscillatorNode[] = [];
  private cfg: AudioSettings = {
    masterMuted: false,
    adminPreviewAudio: false,
    ttsEnabled: true,
    sfxEnabled: true,
    bgmEnabled: true,
    ttsVoice: 'edge-hoaimy',
    ttsEmotion: 'auto',
    ttsSpeed: 1.05,
    ttsVolume: 0.95,
    sfxVolume: 0.75,
    bgmVolume: 0.25,
  };
  private allowedToSpeak = false;

  private ensureContext(): AudioContext | null {
    if (typeof window === 'undefined') return null;
    if (!this.ctx) {
      const AC =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (AC) {
        this.ctx = new AC();
      }
    }
    if (this.ctx && this.ctx.state === 'suspended') {
      void this.ctx.resume().catch(() => {});
    }
    return this.ctx;
  }

  public unlockFromGesture() {
    this.ensureContext();
    this.syncBgm();
  }

  public updateConfig(next: AudioSettings, allowedToSpeak: boolean) {
    this.cfg = next;
    this.allowedToSpeak = allowedToSpeak;
    if (!allowedToSpeak || next.masterMuted || !next.ttsEnabled) {
      this.stopCurrentSpeech();
    }
    this.syncBgm();
  }

  private stopCurrentSpeech() {
    this.queue = [];
    if (this.activeSource) {
      try {
        this.activeSource.stop();
      } catch {}
      this.activeSource = null;
    }
    this.speaking = false;
  }

  private syncBgm() {
    const shouldPlay =
      this.allowedToSpeak && !this.cfg.masterMuted && this.cfg.bgmEnabled && this.cfg.bgmVolume > 0.01;
    if (!shouldPlay) {
      if (this.bgmGain) {
        try {
          this.bgmGain.disconnect();
        } catch {}
        this.bgmGain = null;
      }
      this.bgmOscs.forEach((o) => {
        try {
          o.stop();
        } catch {}
      });
      this.bgmOscs = [];
      return;
    }

    const ctx = this.ensureContext();
    if (!ctx || ctx.state !== 'running') return;

    if (!this.bgmGain) {
      const master = ctx.createGain();
      master.gain.value = this.cfg.bgmVolume * 0.06;
      const filter = ctx.createBiquadFilter();
      filter.type = 'lowpass';
      filter.frequency.value = 420;
      filter.connect(master);
      master.connect(ctx.destination);

      // Warm copyright-free ambient fifth drone (C3 + G3)
      for (const freq of [130.81, 196.0]) {
        const osc = ctx.createOscillator();
        osc.type = 'sine';
        osc.frequency.value = freq;
        osc.connect(filter);
        osc.start();
        this.bgmOscs.push(osc);
      }
      this.bgmGain = master;
    } else {
      this.bgmGain.gain.setTargetAtTime(this.cfg.bgmVolume * 0.06, ctx.currentTime, 0.15);
    }
  }

  public playSfx(kind: 'chat' | 'follow' | 'gift' | 'like') {
    if (!this.allowedToSpeak || this.cfg.masterMuted || !this.cfg.sfxEnabled) return;
    const ctx = this.ensureContext();
    if (!ctx) return;

    const now = ctx.currentTime;
    const notes =
      kind === 'gift'
        ? [523.25, 659.25, 783.99, 1046.5]
        : kind === 'follow'
          ? [440, 554.37, 659.25]
          : kind === 'like'
            ? [880]
            : [587.33, 783.99];

    notes.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = kind === 'gift' ? 'triangle' : 'sine';
      osc.frequency.setValueAtTime(freq, now + idx * 0.065);
      const peak = (kind === 'like' ? 0.05 : 0.14) * this.cfg.sfxVolume;
      gain.gain.setValueAtTime(0.0001, now + idx * 0.065);
      gain.gain.exponentialRampToValueAtTime(Math.max(0.001, peak), now + idx * 0.065 + 0.015);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + idx * 0.065 + 0.24);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + idx * 0.065);
      osc.stop(now + idx * 0.065 + 0.26);
    });
  }

  public speak(
    text: string,
    priority = 1,
    opts?: { forcePreview?: boolean; voiceOverride?: string; emotionOverride?: string }
  ) {
    const clean = text.trim();
    if (!clean) return;
    if (!opts?.forcePreview && (!this.allowedToSpeak || this.cfg.masterMuted || !this.cfg.ttsEnabled)) {
      return;
    }

    if (this.queue.length >= 6) {
      this.queue.sort((a, b) => b.priority - a.priority);
      this.queue.pop();
    }
    this.queue.push({
      text: clean,
      priority,
      voiceOverride: opts?.voiceOverride,
      emotionOverride: opts?.emotionOverride,
    });
    this.queue.sort((a, b) => b.priority - a.priority);

    if (!this.speaking) {
      void this.drainSpeechQueue(Boolean(opts?.forcePreview));
    }
  }

  private async drainSpeechQueue(forcePreview: boolean) {
    if (this.speaking) return;
    this.speaking = true;

    while (this.queue.length > 0) {
      if (!forcePreview && (!this.allowedToSpeak || this.cfg.masterMuted || !this.cfg.ttsEnabled)) {
        this.queue = [];
        break;
      }
      const next = this.queue.shift()!;
      await this.playOneTtsBuffer(next);
      // 250ms inter-sentence breathing room
      await new Promise((r) => setTimeout(r, 250));
    }

    this.speaking = false;
  }

  private async playOneTtsBuffer(item: QueuedSpeech): Promise<void> {
    const ctx = this.ensureContext();
    if (!ctx) return;

    try {
      const params = new URLSearchParams({
        text: item.text,
        voice: item.voiceOverride || this.cfg.ttsVoice,
        emotion: item.emotionOverride || this.cfg.ttsEmotion,
        speed: String(this.cfg.ttsSpeed),
      });
      const ctrl = new AbortController();
      const timer = setTimeout(() => ctrl.abort(), 9500);
      const resp = await fetch(`/api/tts?${params.toString()}`, { signal: ctrl.signal }).finally(() =>
        clearTimeout(timer)
      );
      if (!resp.ok) return;

      const rawBuf = await resp.arrayBuffer();
      if (rawBuf.byteLength < 128) return;
      const audioBuffer = await ctx.decodeAudioData(rawBuf.slice(0));

      await new Promise<void>((resolve) => {
        const src = ctx.createBufferSource();
        const gain = ctx.createGain();
        gain.gain.value = Math.max(0.05, Math.min(1.2, this.cfg.ttsVolume));
        src.buffer = audioBuffer;
        src.connect(gain);
        gain.connect(ctx.destination);
        this.activeSource = src;

        let settled = false;
        const finish = () => {
          if (settled) return;
          settled = true;
          if (this.activeSource === src) this.activeSource = null;
          resolve();
        };

        const safetyMs = Math.min(10_500, Math.ceil(audioBuffer.duration * 1000) + 1200);
        const watchdog = setTimeout(finish, safetyMs);
        src.onended = () => {
          clearTimeout(watchdog);
          finish();
        };
        src.start(0);
      });
    } catch {
      // Never block subsequent voice lines if network hiccups
    }
  }
}

export const soundEngine = new BirkenSoundEngine();
