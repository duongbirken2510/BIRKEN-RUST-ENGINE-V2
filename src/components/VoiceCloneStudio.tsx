import React, { useRef, useState } from 'react';
import type { AudioSettings, VieNeuStatus } from '../live/types';
import {
  convertUploadedAudioFileToWav48k,
  type MicRecordingSession,
  startMicWav48kRecorder,
} from '../audio/wavEncoder48k';
import { soundEngine } from '../audio/soundEngine';

interface VoiceCloneStudioProps {
  audio: AudioSettings;
  vieneu: VieNeuStatus;
  isLiveLocked: boolean;
  onUpdateAudio: (patch: Partial<AudioSettings>) => void;
  onRefreshVieNeu: (next?: VieNeuStatus) => void;
}

const SAMPLE_CLONE_SCRIPT =
  'Xin chào mọi người đã ghé phòng LIVE của mình nha! Thả tim và bình luận để lên sân khấu ngay nhé!';

const EMOTION_OPTIONS = [
  { id: 'auto', label: '✨ Tự nhiên' },
  { id: 'expressive', label: '🔥 Truyền cảm MC' },
  { id: 'vui', label: '🎉 Vui tươi hào hứng' },
  { id: 'gap_gap', label: '⚡ Gấp gáp PK' },
  { id: 'ke_chuyen', label: '🌙 Trầm ấm kể chuyện' },
];

export const VoiceCloneStudio: React.FC<VoiceCloneStudioProps> = ({
  audio,
  vieneu,
  isLiveLocked,
  onUpdateAudio,
  onRefreshVieNeu,
}) => {
  const [cloneName, setCloneName] = useState('Giọng Chủ Kênh LIVE');
  const [transcript, setTranscript] = useState(SAMPLE_CLONE_SCRIPT);
  const [recording, setRecording] = useState(false);
  const [micLevel, setMicLevel] = useState(0);
  const [elapsedSec, setElapsedSec] = useState(0);
  const [cloningBusy, setCloningBusy] = useState(false);
  const [feedback, setFeedback] = useState<{ ok: boolean; msg: string } | null>(null);
  const [recordedBlob, setRecordedBlob] = useState<Blob | null>(null);
  const recSessionRef = useRef<MicRecordingSession | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const isVieNeuReady = vieneu.binaryInstalled && vieneu.modelInstalled;

  const handleInstallVieNeu = async () => {
    setFeedback(null);
    try {
      const r = await fetch('/api/tts/vieneu/install', { method: 'POST' });
      const j = await r.json();
      if (!r.ok || !j.ok) {
        setFeedback({ ok: false, msg: j.error || 'Không thể bắt đầu tải gói VieNeu-TTS-Rust.' });
      } else {
        onRefreshVieNeu();
      }
    } catch (e: unknown) {
      setFeedback({ ok: false, msg: String((e as Error)?.message || e) });
    }
  };

  const handleToggleRecord = async () => {
    setFeedback(null);
    if (recording && recSessionRef.current) {
      const blob = await recSessionRef.current.stop();
      recSessionRef.current = null;
      setRecording(false);
      setRecordedBlob(blob);
      setFeedback({
        ok: true,
        msg: `Đã thu xong mẫu giọng 48kHz (${(blob.size / 1024).toFixed(0)} KB WAV). Bấm "🧬 Nhân Bản Giọng Ngay" bên dưới!`,
      });
      return;
    }

    try {
      setRecordedBlob(null);
      setElapsedSec(0);
      setMicLevel(0);
      const session = await startMicWav48kRecorder((lvl, sec) => {
        setMicLevel(lvl);
        setElapsedSec(sec);
        if (sec >= 5.4 && recSessionRef.current) {
          const s = recSessionRef.current;
          recSessionRef.current = null;
          void s.stop().then((blob) => {
            setRecording(false);
            setRecordedBlob(blob);
            setFeedback({
              ok: true,
              msg: `Đã thu đủ 5.5 giây chuẩn 48kHz PCM WAV (${(blob.size / 1024).toFixed(0)} KB). Bấm "🧬 Nhân Bản Giọng Ngay"!`,
            });
          });
        }
      }, 5.6);
      recSessionRef.current = session;
      setRecording(true);
    } catch {
      setFeedback({
        ok: false,
        msg: 'Không thể mở Microphone. Vui lòng cấp quyền Mic hoặc bấm "📂 Tải File Ghi Âm (.wav/.mp3/.m4a)".',
      });
    }
  };

  const handleFilePicked = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    setFeedback(null);
    try {
      const wav48k = await convertUploadedAudioFileToWav48k(file);
      setRecordedBlob(wav48k);
      setFeedback({
        ok: true,
        msg: `Đã chuẩn hóa "${file.name}" sang chuẩn 48kHz 16-bit Mono WAV (${(wav48k.size / 1024).toFixed(0)} KB, không cần FFmpeg). Sẵn sàng nhân bản!`,
      });
    } catch {
      setFeedback({
        ok: false,
        msg: 'Không thể đọc file âm thanh này. Hãy chọn file .wav, .mp3 hoặc .m4a rõ tiếng (4–6 giây).',
      });
    }
  };

  const handleSubmitClone = async () => {
    if (!recordedBlob) {
      setFeedback({ ok: false, msg: 'Vui lòng bấm Thu Âm 5 Giây hoặc tải file mẫu giọng lên trước!' });
      return;
    }
    setCloningBusy(true);
    setFeedback(null);
    try {
      const fd = new FormData();
      fd.append('name', cloneName.trim() || 'Giọng Chủ Kênh LIVE');
      fd.append('transcript', transcript.trim());
      fd.append('audio', recordedBlob, 'host_voice_48k.wav');

      const r = await fetch('/api/tts/vieneu/clone', {
        method: 'POST',
        body: fd,
      });
      const j = await r.json();
      if (!r.ok || !j.ok) {
        setFeedback({ ok: false, msg: j.error || 'Nhân bản giọng chưa thành công.' });
      } else {
        setFeedback({ ok: true, msg: j.result?.message || '🎉 Đã nhân bản giọng thành công!' });
        if (j.vieneu) onRefreshVieNeu(j.vieneu);
        if (j.result?.voiceId) {
          const newVoiceKey = `vieneu:${j.result.voiceId}`;
          onUpdateAudio({ ttsVoice: newVoiceKey });
          soundEngine.unlockFromGesture();
          soundEngine.speak(
            'Xin chào cả nhà! Đây là giọng dẫn chương trình vừa được nhân bản bốn mươi tám ki lô héc siêu nét!',
            10,
            { forcePreview: true, voiceOverride: newVoiceKey }
          );
        }
      }
    } catch (e: unknown) {
      setFeedback({ ok: false, msg: String((e as Error)?.message || e) });
    } finally {
      setCloningBusy(false);
    }
  };

  const handleDeleteClonedVoice = async (voiceId: string) => {
    try {
      const r = await fetch(`/api/tts/vieneu/voices/${encodeURIComponent(voiceId)}`, {
        method: 'DELETE',
      });
      const j = await r.json();
      if (j.ok && j.vieneu) {
        onRefreshVieNeu(j.vieneu);
        if (audio.ttsVoice === `vieneu:${voiceId}`) {
          onUpdateAudio({ ttsVoice: 'vieneu:Binh' });
        }
      }
    } catch {}
  };

  return (
    <div className="panel-stack">
      {/* 1. Shared VieNeu-TTS-Rust 48kHz Pack Status & 1-Click Installer */}
      <div className="card highlight-rust">
        <div className="card-head">
          <div>
            <span className="badge-pill rust">🦀 VieNeu-TTS-Rust v0.2.6 • 48 kHz Offline</span>
            <h3>Bộ Giọng Việt Nam 3 Miền &amp; Nhân Bản Giọng Dùng Chung</h3>
          </div>
          <span
            className={`status-dot-badge ${
              vieneu.daemonHealthy ? 'live' : isVieNeuReady ? 'ready' : 'idle'
            }`}
          >
            {vieneu.daemonHealthy
              ? '🟢 Daemon 48kHz Đang Chạy'
              : isVieNeuReady
                ? '🔵 Đã Cài Sẵn (Tự Bật)'
                : '⚪ Chế Độ Cloud Nhẹ (0 MB)'}
          </span>
        </div>

        <p className="muted-note">{vieneu.message}</p>
        <div className="meta-strip">
          <span>📁 Kho dùng chung 30+ game: <code>{vieneu.sharedDir}</code></span>
          <span>🛡️ Khóa 2 luồng CPU (OBS giữ &ge;80% hiệu năng)</span>
        </div>

        {vieneu.state === 'installing' && (
          <div className="progress-wrap">
            <div className="progress-bar" style={{ width: `${Math.max(4, vieneu.progressPct)}%` }} />
            <span>{vieneu.progressPct}%</span>
          </div>
        )}

        {!isVieNeuReady && vieneu.state !== 'installing' && (
          <button
            type="button"
            className="btn-primary rust-grad"
            disabled={isLiveLocked}
            onClick={handleInstallVieNeu}
          >
            ⚡ Cài Đặt 1 Chạm Gói Giọng Offline 48kHz &amp; Nhân Bản Giọng (~198 MB • SHA-256)
          </button>
        )}
      </div>

      {/* 2. Active MC Voice & Emotion Selector */}
      <div className="card">
        <div className="card-head">
          <h3>🔊 Chọn Giọng AI MC Dẫn Sóng &amp; Ngữ Điệu Cảm Xúc</h3>
          <button
            type="button"
            className="btn-secondary sm"
            onClick={() => {
              soundEngine.unlockFromGesture();
              soundEngine.speak(
                'Chào mừng anh em đã vào phòng livestream! Thả tim và bình luận thật cháy cùng mình nhé!',
                10,
                { forcePreview: true }
              );
            }}
          >
            🔊 Nghe Thử Ngay
          </button>
        </div>

        <label className="field-label">Nguồn giọng đọc MC (Tự động dự phòng Cloud nếu chưa tải gói Offline)</label>
        <select
          className="input-select"
          value={audio.ttsVoice}
          onChange={(e) => onUpdateAudio({ ttsVoice: e.target.value })}
        >
          <optgroup label="⚡ Giọng Cloud Tức Thì (0 MB tải thêm • Cache ổ cứng 0ms)">
            <option value="edge-hoaimy">⚡ Nữ Hoài My Neural (Miền Bắc • Rõ nét tức thì)</option>
            <option value="edge-namminh">⚡ Nam Minh Neural (Miền Bắc • Trầm ấm tức thì)</option>
            <option value="google-vi">🌐 Google Tiếng Việt Chuẩn (Siêu nhẹ dự phòng)</option>
          </optgroup>
          <optgroup label="🦀 Giọng VieNeu-TTS-Rust 48kHz Offline &amp; Giọng Chủ Kênh Nhân Bản">
            {vieneu.voices.map((v) => (
              <option key={v.id} value={`vieneu:${v.id}`}>
                {v.isCloned ? v.name : `🦀 [48kHz ${v.region}] ${v.name}`}
              </option>
            ))}
          </optgroup>
        </select>

        <div className="emotion-row">
          {EMOTION_OPTIONS.map((emo) => (
            <button
              key={emo.id}
              type="button"
              className={`chip-btn ${audio.ttsEmotion === emo.id ? 'active' : ''}`}
              onClick={() => onUpdateAudio({ ttsEmotion: emo.id })}
            >
              {emo.label}
            </button>
          ))}
        </div>

        <div className="slider-grid">
          <div>
            <label className="field-label">Tốc độ đọc MC: {audio.ttsSpeed.toFixed(2)}x</label>
            <input
              type="range"
              min={0.8}
              max={1.35}
              step={0.05}
              value={audio.ttsSpeed}
              onChange={(e) => onUpdateAudio({ ttsSpeed: parseFloat(e.target.value) })}
            />
          </div>
          <div>
            <label className="field-label">Âm lượng giọng MC: {Math.round(audio.ttsVolume * 100)}%</label>
            <input
              type="range"
              min={0.1}
              max={1.1}
              step={0.05}
              value={audio.ttsVolume}
              onChange={(e) => onUpdateAudio({ ttsVolume: parseFloat(e.target.value) })}
            />
          </div>
        </div>
      </div>

      {/* 3. 5-Second Host Voice Cloning Studio (Zero-FFmpeg 48kHz PCM WAV) */}
      <div className="card clone-studio-card">
        <div className="card-head">
          <div>
            <span className="badge-pill emerald">🧬 Zero-Shot Voice Cloning • 5 Giây</span>
            <h3>Phòng Thu Nhân Bản Giọng Thật Chủ Kênh (48kHz WAV)</h3>
          </div>
        </div>

        <div className="script-prompt-box">
          <div className="script-tag">📜 Câu mẫu gợi ý đọc to, rõ chữ trong 5 giây (nơi yên tĩnh):</div>
          <textarea
            className="input-textarea"
            rows={2}
            value={transcript}
            onChange={(e) => setTranscript(e.target.value)}
          />
        </div>

        <div className="form-row-2">
          <div>
            <label className="field-label">Tên hiển thị của giọng nhân bản</label>
            <input
              className="input-text"
              value={cloneName}
              onChange={(e) => setCloneName(e.target.value)}
              placeholder="VD: Giọng Anh Dương Chủ Kênh"
            />
          </div>
          <div className="clone-actions-col">
            <button
              type="button"
              className={`btn-record ${recording ? 'recording' : ''}`}
              disabled={isLiveLocked || cloningBusy}
              onClick={handleToggleRecord}
            >
              {recording
                ? `⏹️ Dừng Thu (${elapsedSec.toFixed(1)}s / 5.5s)`
                : '🎙️ Bấm Thu Âm Mic 5 Giây'}
            </button>
            <button
              type="button"
              className="btn-secondary"
              disabled={isLiveLocked || recording || cloningBusy}
              onClick={() => fileInputRef.current?.click()}
            >
              📂 Tải File (.wav/.mp3/.m4a)
            </button>
            <input
              ref={fileInputRef}
              type="file"
              accept="audio/*"
              style={{ display: 'none' }}
              onChange={handleFilePicked}
            />
          </div>
        </div>

        {recording && (
          <div className="meter-box">
            <span>Độ lớn Mic: {micLevel}%</span>
            <div className="meter-track">
              <div className="meter-fill" style={{ width: `${micLevel}%` }} />
            </div>
          </div>
        )}

        <button
          type="button"
          className="btn-primary emerald-grad"
          disabled={!isVieNeuReady || !recordedBlob || cloningBusy || isLiveLocked}
          onClick={handleSubmitClone}
        >
          {cloningBusy
            ? '🧬 Đang trích xuất đặc trưng giọng SECS & lưu vào BirkenShared...'
            : !isVieNeuReady
              ? '⬆️ Hãy bấm Cài đặt gói VieNeu Offline ở khung trên trước khi Nhân bản'
              : '🧬 Nhân Bản Giọng Ngay & Đặt Làm Giọng MC Chính'}
        </button>

        {feedback && (
          <div className={`alert-banner ${feedback.ok ? 'ok' : 'err'}`}>{feedback.msg}</div>
        )}

        {vieneu.voices.some((v) => v.isCloned) && (
          <div className="cloned-list">
            <div className="field-label">Danh sách giọng chủ kênh đã nhân bản (dùng chung mọi game):</div>
            {vieneu.voices
              .filter((v) => v.isCloned)
              .map((v) => (
                <div key={v.id} className="cloned-item">
                  <span>{v.name}</span>
                  <div style={{ display: 'flex', gap: 6 }}>
                    <button
                      type="button"
                      className="btn-secondary sm"
                      onClick={() => {
                        onUpdateAudio({ ttsVoice: `vieneu:${v.id}` });
                        soundEngine.unlockFromGesture();
                        soundEngine.speak(
                          'Cảm ơn bạn đã thả tim và ủng hộ kênh livestream của mình nhé!',
                          10,
                          { forcePreview: true, voiceOverride: `vieneu:${v.id}` }
                        );
                      }}
                    >
                      🔊 Thử giọng
                    </button>
                    <button
                      type="button"
                      className="btn-danger-ghost sm"
                      onClick={() => handleDeleteClonedVoice(v.id)}
                    >
                      Xóa
                    </button>
                  </div>
                </div>
              ))}
          </div>
        )}
      </div>
    </div>
  );
};
