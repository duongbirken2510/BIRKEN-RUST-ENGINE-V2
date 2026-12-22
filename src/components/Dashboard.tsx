import React, { useState } from 'react';
import type {
  AudioSettings,
  EngineConfig,
  GameSettings,
  LicenseStatusPayload,
  LiveChatEvent,
  LiveGiftEvent,
  LiveSocialEvent,
  LiveStats,
  VieNeuStatus,
} from '../live/types';
import { StarterStage3D } from '../game/StarterStage3D';
import { VoiceCloneStudio } from './VoiceCloneStudio';
import { LicenseModal } from './LicenseModal';
import { soundEngine } from '../audio/soundEngine';

interface DashboardProps {
  port: number;
  stageUrl: string;
  config: EngineConfig;
  settings: GameSettings;
  audio: AudioSettings;
  stats: LiveStats;
  license: LicenseStatusPayload;
  vieneu: VieNeuStatus;
  recentChannels: string[];
  lastChat: LiveChatEvent | null;
  lastGift: LiveGiftEvent | null;
  lastSocial: LiveSocialEvent | null;
  initialOpenLicense?: boolean;
  onSaveSettings: (patch: Partial<GameSettings>) => void;
  onSaveAudio: (patch: Partial<AudioSettings>) => void;
  onLicenseUpdated: (next: LicenseStatusPayload) => void;
  onRefreshVieNeu: (next?: VieNeuStatus) => void;
}

export const Dashboard: React.FC<DashboardProps> = ({
  port,
  stageUrl,
  config,
  settings,
  audio,
  stats,
  license,
  vieneu,
  recentChannels,
  lastChat,
  lastGift,
  lastSocial,
  initialOpenLicense = false,
  onSaveSettings,
  onSaveAudio,
  onLicenseUpdated,
  onRefreshVieNeu,
}) => {
  const [activeTab, setActiveTab] = useState<'live' | 'voice' | 'system'>('live');
  const [usernameInput, setUsernameInput] = useState(stats.username || '');
  const [showSignKeyBox, setShowSignKeyBox] = useState(false);
  const [signKeyInput, setSignKeyInput] = useState('');
  const [copiedObs, setCopiedObs] = useState(false);
  const [licenseModalOpen, setLicenseModalOpen] = useState(initialOpenLicense);
  const [forceLocalPreview, setForceLocalPreview] = useState(false);
  const [liveAlert, setLiveAlert] = useState<string | null>(null);
  const [otaMessage, setOtaMessage] = useState<string | null>(null);

  const isLiveLocked = stats.isConnected || stats.isConnecting;
  const isEcoActive = stats.ecoGpuSaver && !forceLocalPreview;

  const handleCopyStageUrl = () => {
    navigator.clipboard?.writeText(stageUrl);
    setCopiedObs(true);
    setTimeout(() => setCopiedObs(false), 2000);
  };

  const handleConnectLive = async (targetUser?: string) => {
    soundEngine.unlockFromGesture();
    setLiveAlert(null);
    const clean = (targetUser ?? usernameInput).trim();
    if (!clean) {
      setLiveAlert('Vui lòng nhập @username kênh TikTok đang bật phát LIVE.');
      return;
    }
    try {
      const r = await fetch('/api/live/connect', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: clean }),
      });
      const j = await r.json();
      if (r.status === 402) {
        setLicenseModalOpen(true);
        setLiveAlert(j.error || 'Vui lòng mở khóa bản quyền hoặc Dùng thử 12h trước.');
        return;
      }
      if (!r.ok || !j.ok) {
        setLiveAlert(j.error || 'Không thể kết nối phòng LIVE.');
      }
    } catch (e: unknown) {
      setLiveAlert(String((e as Error)?.message || e));
    }
  };

  const handleDisconnectLive = async () => {
    setLiveAlert(null);
    await fetch('/api/live/disconnect', { method: 'POST' }).catch(() => {});
  };

  const handleSaveSignKey = async (clear = false) => {
    const val = clear ? '' : signKeyInput.trim();
    const r = await fetch('/api/tiktok/sign-key', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ signApiKey: val }),
    });
    const j = await r.json();
    if (j.ok) {
      setSignKeyInput('');
      setLiveAlert(
        val
          ? '✅ Đã lưu Khóa EulerStream vào BirkenShared (tự động dùng chung mọi game Birken)!'
          : 'Đã gỡ Khóa EulerStream tùy chỉnh.'
      );
    }
  };

  const triggerSim = async (kind: 'chat' | 'follow' | 'like' | 'gift', coins = 20) => {
    soundEngine.unlockFromGesture();
    const r = await fetch('/api/sim/event', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        kind,
        nickname: kind === 'gift' ? 'Đại Gia Rust' : 'Fan Cứng 48kHz',
        comment: 'Giọng MC VieNeu Rust 48kHz nghe mượt thật sự!',
        coins,
      }),
    });
    if (r.status === 409) {
      const j = await r.json();
      setLiveAlert(j.error);
    }
  };

  const handleCheckOta = async () => {
    setOtaMessage('Đang kiểm tra bản cập nhật mới từ Birken Release Hub...');
    try {
      const r = await fetch('/api/update/check');
      const j = await r.json();
      if (j.hasUpdate) {
        setOtaMessage(`🚀 Đã có bản mới v${j.latestVersion}! Hãy tải bản cập nhật để nâng cấp.`);
      } else {
        setOtaMessage(`✅ Bạn đang chạy phiên bản mới nhất (v${j.currentVersion} • Native Rust).`);
      }
    } catch {
      setOtaMessage('Không thể kiểm tra máy chủ cập nhật lúc này.');
    }
  };

  return (
    <div className="app-shell-100vh" onClick={() => soundEngine.unlockFromGesture()}>
      {/* Top Desktop Command Header */}
      <header className="shell-topbar">
        <div className="brand-left">
          <img src="/assets/app-icon.png" alt="icon" className="brand-icon" />
          <div>
            <div className="brand-title-row">
              <strong>{config.appName}</strong>
              <span className="badge-pill rust">v{config.version} • Tauri v2 + Rust</span>
              <span className={`badge-pill ${vieneu.daemonHealthy ? 'emerald' : 'slate'}`}>
                {audio.ttsVoice.startsWith('vieneu:')
                  ? `🎙️ VieNeu 48kHz (${audio.ttsVoice.replace('vieneu:', '')})`
                  : '⚡ Edge/Cloud TTS 0ms'}
              </span>
            </div>
            <div className="brand-sub">
              Loopback <code>127.0.0.1:{port}</code> • Sân khấu OBS:{' '}
              <code>{stageUrl}</code>
            </div>
          </div>
        </div>

        <div className="topbar-actions">
          {/* 3-Layer Audio Handover Controls */}
          <button
            type="button"
            className={`btn-audio-pill ${audio.adminPreviewAudio ? 'active' : ''}`}
            title="Nghe thử âm thanh ngay trên cửa sổ Admin (Tự tắt mặc định để không dội tiếng kép với OBS)"
            onClick={() => onSaveAudio({ adminPreviewAudio: !audio.adminPreviewAudio })}
          >
            {audio.adminPreviewAudio ? '🔊 Loa Admin: BẬT' : '🔇 Loa Admin: TẮT (Chống Vang OBS)'}
          </button>

          <button
            type="button"
            className={`btn-audio-pill ${!audio.masterMuted ? 'stage-on' : ''}`}
            title="Bật/Tắt toàn bộ âm thanh phát ra trên Sân khấu OBS / TikTok LIVE Studio"
            onClick={() => onSaveAudio({ masterMuted: !audio.masterMuted })}
          >
            {!audio.masterMuted ? '🔊 Âm Sân Khấu OBS: BẬT' : '🔇 Âm Sân Khấu OBS: TẮT'}
          </button>

          <button type="button" className="btn-primary rust-grad sm" onClick={handleCopyStageUrl}>
            {copiedObs ? '✅ Đã Chép Link OBS!' : '📋 Chép Link OBS / LIVE Studio'}
          </button>

          <button
            type="button"
            className={`btn-license-pill ${license.activated ? 'ok' : 'warn'}`}
            onClick={() => setLicenseModalOpen(true)}
          >
            {license.activated ? `👑 ${license.planCode}` : '🔓 Kích Hoạt / Dùng Thử 12h'}
          </button>

          <a href="/huong-dan" target="_blank" rel="noopener noreferrer" className="btn-secondary sm">
            📖 Hướng Dẫn
          </a>
        </div>
      </header>

      {/* Main 2-Column Fixed Cockpit */}
      <main className="shell-body">
        {/* Left Column: 9:16 Live Preview with Automatic 0% GPU Eco Saver */}
        <aside className="preview-dock">
          <div className="preview-frame-9x16">
            {isEcoActive ? (
              <div className="eco-saver-placeholder">
                <div className="eco-icon">⚡ 0% GPU ECO SAVER</div>
                <h3>Đã Bàn Giao 100% Đồ Họa &amp; Âm Thanh Sang OBS!</h3>
                <p>
                  Đang có <strong>{stats.activeStages}</strong> sân khấu <code>lvh.me:{port}</code> hoạt động.
                  Khung xem trước tại Admin đã tự động nghỉ dựng hình WebGL để dành trọn 100% GPU/CPU cho
                  TikTok LIVE Studio phát 60 FPS mượt nhất.
                </p>
                <button
                  type="button"
                  className="btn-secondary sm"
                  onClick={() => setForceLocalPreview(true)}
                >
                  👁 Xem Tạm Sân Khấu Trên Admin
                </button>
              </div>
            ) : (
              <StarterStage3D
                settings={settings}
                stats={stats}
                lastChat={lastChat}
                lastGift={lastGift}
                lastSocial={lastSocial}
              />
            )}
          </div>
          {stats.ecoGpuSaver && forceLocalPreview && (
            <button
              type="button"
              className="btn-secondary sm"
              style={{ marginTop: 8, width: '100%' }}
              onClick={() => setForceLocalPreview(false)}
            >
              ⚡ Bật Lại Tiết Kiệm 0% GPU Cho OBS
            </button>
          )}
        </aside>

        {/* Right Column: Scrollable Control Tabs */}
        <section className="control-pane">
          <nav className="tab-bar">
            <button
              type="button"
              className={`tab-item ${activeTab === 'live' ? 'active' : ''}`}
              onClick={() => setActiveTab('live')}
            >
              🔴 Kết Nối LIVE &amp; Sân Khấu
            </button>
            <button
              type="button"
              className={`tab-item ${activeTab === 'voice' ? 'active' : ''}`}
              onClick={() => setActiveTab('voice')}
            >
              🎙️ VieNeu Rust 48kHz &amp; Nhân Bản Giọng 5s
            </button>
            <button
              type="button"
              className={`tab-item ${activeTab === 'system' ? 'active' : ''}`}
              onClick={() => setActiveTab('system')}
            >
              👑 Bản Quyền V2 &amp; Hệ Thống Rust
            </button>
          </nav>

          <div className="tab-scroll-area">
            {activeTab === 'live' && (
              <div className="panel-stack">
                {/* TikTok LIVE Connection Card (3-Layer Anti-429) */}
                <div className="card">
                  <div className="card-head">
                    <div>
                      <span className="badge-pill emerald">🛡️ Chuẩn Chống Lỗi 429 Ba Tầng • Protobuf v3 Rust</span>
                      <h3>Kết Nối Phòng TikTok LIVE Trực Tiếp</h3>
                    </div>
                    <span className={`status-dot-badge ${stats.isConnected ? 'live' : 'idle'}`}>
                      {stats.isConnected
                        ? `🟢 ĐANG LIVE @${stats.username} (${stats.viewerCount} mắt)`
                        : stats.isConnecting
                          ? '🟡 Đang nối WebSocket...'
                          : '⚪ Chưa kết nối'}
                    </span>
                  </div>

                  <div className="inline-input-row">
                    <input
                      className="input-text"
                      placeholder="Nhập @username kênh đang phát LIVE (VD: duongbirken)"
                      value={usernameInput}
                      disabled={isLiveLocked}
                      onChange={(e) => setUsernameInput(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' && !isLiveLocked) void handleConnectLive();
                      }}
                    />
                    {stats.isConnected || stats.isConnecting ? (
                      <button type="button" className="btn-danger" onClick={handleDisconnectLive}>
                        ⏹️ Ngắt Kết Nối
                      </button>
                    ) : (
                      <button
                        type="button"
                        className="btn-primary rust-grad"
                        onClick={() => handleConnectLive()}
                      >
                        🔴 Kết Nối Phòng LIVE
                      </button>
                    )}
                  </div>

                  {recentChannels.length > 0 && (
                    <div className="recent-chips-row">
                      <span className="tiny-note">Kênh đã LIVE:</span>
                      {recentChannels.map((ch) => (
                        <button
                          key={ch}
                          type="button"
                          className="chip-btn sm"
                          disabled={isLiveLocked}
                          onClick={() => {
                            setUsernameInput(ch);
                            void handleConnectLive(ch);
                          }}
                        >
                          @{ch}
                        </button>
                      ))}
                    </div>
                  )}

                  {(stats.error || liveAlert) && (
                    <div className="alert-banner err">{stats.error || liveAlert}</div>
                  )}

                  <div className="sign-key-toggle-row">
                    <button
                      type="button"
                      className="btn-link"
                      onClick={() => setShowSignKeyBox((v) => !v)}
                    >
                      🔑 Khóa Vượt 429 / VPN EulerStream (Miễn phí 0đ){' '}
                      {stats.hasSignApiKey ? '• ✅ Đã gắn khóa dùng chung' : '• Tùy chọn'}
                    </button>
                  </div>

                  {showSignKeyBox && (
                    <div className="sign-key-drawer">
                      <p className="tiny-note">
                        Nếu mạng bật 1.1.1.1/VPN hoặc kết nối nhiều lần/giờ chạm mã 429: đăng ký tài khoản
                        miễn phí tại <code>eulerstream.com</code> lấy API Key dán vào đây (tự lưu dùng chung
                        cho mọi game Birken).
                      </p>
                      <div className="inline-input-row">
                        <input
                          type="password"
                          className="input-text sm"
                          placeholder="Dán EulerStream API Key..."
                          value={signKeyInput}
                          onChange={(e) => setSignKeyInput(e.target.value)}
                        />
                        <button
                          type="button"
                          className="btn-secondary sm"
                          onClick={() => handleSaveSignKey(false)}
                        >
                          Lưu Khóa
                        </button>
                        {stats.hasSignApiKey && (
                          <button
                            type="button"
                            className="btn-danger-ghost sm"
                            onClick={() => handleSaveSignKey(true)}
                          >
                            Gỡ Khóa
                          </button>
                        )}
                      </div>
                    </div>
                  )}
                </div>

                {/* Offline Simulation Test Bar (Auto-Locked HTTP 409 when LIVE) */}
                <div className="card">
                  <div className="card-head">
                    <h3>🧪 Bàn Thử Nghiệm Sân Khấu &amp; Giọng MC (Tự khóa khi lên sóng thật)</h3>
                    {isLiveLocked && <span className="badge-pill rust">🔒 Đã khóa chống giả mạo LIVE</span>}
                  </div>
                  <div className="sim-btn-grid">
                    <button
                      type="button"
                      className="btn-secondary"
                      disabled={isLiveLocked}
                      onClick={() => triggerSim('chat')}
                    >
                      💬 Giả Lập Bình Luận
                    </button>
                    <button
                      type="button"
                      className="btn-secondary"
                      disabled={isLiveLocked}
                      onClick={() => triggerSim('follow')}
                    >
                      🌟 Giả Lập Follow
                    </button>
                    <button
                      type="button"
                      className="btn-secondary"
                      disabled={isLiveLocked}
                      onClick={() => triggerSim('like')}
                    >
                      💗 Bơm +25 Tim
                    </button>
                    <button
                      type="button"
                      className="btn-primary emerald-grad"
                      disabled={isLiveLocked}
                      onClick={() => triggerSim('gift', 100)}
                    >
                      🎁 Bắn Quà +100
                    </button>
                  </div>
                </div>

                {/* Stage Appearance & TikTok Policy Anti-OCR Shield */}
                <div className="card">
                  <h3>🎨 Giao Diện Sân Khấu 3D &amp; Khiên An Toàn Sóng TikTok</h3>
                  <div className="form-row-2">
                    <div>
                      <label className="field-label">Tiêu đề sân khấu chính</label>
                      <input
                        className="input-text"
                        value={settings.stageTitle}
                        onChange={(e) => onSaveSettings({ stageTitle: e.target.value })}
                      />
                    </div>
                    <div>
                      <label className="field-label">Phong cách ánh sáng 3D</label>
                      <select
                        className="input-select"
                        value={settings.themeId}
                        onChange={(e) =>
                          onSaveSettings({ themeId: e.target.value as GameSettings['themeId'] })
                        }
                      >
                        <option value="cyber_arena">⚡ Đấu Trường Neon Rust</option>
                        <option value="emerald_palace">🌿 Cung Điện Ngọc Lục Bảo</option>
                        <option value="royal_gold">👑 Hoàng Gia Ánh Kim</option>
                        <option value="cozy_xmas">🎄 Giáng Sinh Ấm Áp</option>
                      </select>
                    </div>
                  </div>

                  <div style={{ marginTop: 12 }}>
                    <label className="field-label">
                      🛡️ Khiên An Toàn Bảng Mốc Số Trơn Dưới Đáy (Tránh quét OCR thương mại trên LIVE)
                    </label>
                    <div className="emotion-row">
                      {[
                        { id: 'off', label: '🛡️ Ẩn hoàn toàn (An toàn nhất)' },
                        { id: 'auto6s', label: '✨ Chỉ hiện 6s khi có quà (Khuyên dùng)' },
                        { id: 'cycle', label: '🔄 Luân phiên 9s ẩn/hiện' },
                        { id: 'on', label: '📌 Luôn hiển thị số trơn' },
                      ].map((m) => (
                        <button
                          key={m.id}
                          type="button"
                          className={`chip-btn ${settings.giftBarMode === m.id ? 'active' : ''}`}
                          onClick={() =>
                            onSaveSettings({
                              giftBarMode: m.id as GameSettings['giftBarMode'],
                            })
                          }
                        >
                          {m.label}
                        </button>
                      ))}
                    </div>
                  </div>
                </div>
              </div>
            )}

            {activeTab === 'voice' && (
              <VoiceCloneStudio
                audio={audio}
                vieneu={vieneu}
                isLiveLocked={isLiveLocked}
                onUpdateAudio={onSaveAudio}
                onRefreshVieNeu={onRefreshVieNeu}
              />
            )}

            {activeTab === 'system' && (
              <div className="panel-stack">
                <div className="card highlight-rust">
                  <div className="card-head">
                    <div>
                      <span className="badge-pill rust">🦀 Native Rust Architecture V2</span>
                      <h3>Trạng Thái Bản Quyền &amp; Kiến Trúc Bảo Mật Vòng 7.2</h3>
                    </div>
                    <button
                      type="button"
                      className="btn-primary rust-grad sm"
                      onClick={() => setLicenseModalOpen(true)}
                    >
                      👑 Mở Trung Tâm Bản Quyền
                    </button>
                  </div>

                  <div className="spec-grid">
                    <div className="spec-item">
                      <span>Mã Phần Cứng (WinReg RAM-Only)</span>
                      <strong>{license.hwid}</strong>
                    </div>
                    <div className="spec-item">
                      <span>Gói Cấp Phép Hiện Tại</span>
                      <strong>{license.activated ? license.planLabel : 'Chưa kích hoạt'}</strong>
                    </div>
                    <div className="spec-item">
                      <span>Nhân Máy Chủ &amp; Dịch Ngược</span>
                      <strong>Rust Native LLVM (.exe ~8MB • 0 Node.js)</strong>
                    </div>
                    <div className="spec-item">
                      <span>Động Cơ Giọng Đọc AI</span>
                      <strong>Edge/Google 0ms + VieNeu-TTS-Rust 48kHz</strong>
                    </div>
                  </div>

                  <div style={{ display: 'flex', gap: 10, marginTop: 14, alignItems: 'center' }}>
                    <button type="button" className="btn-secondary" onClick={handleCheckOta}>
                      🔄 Kiểm Tra Bản Cập Nhật OTA Mới
                    </button>
                    {otaMessage && <span className="tiny-note">{otaMessage}</span>}
                  </div>
                </div>
              </div>
            )}
          </div>
        </section>
      </main>

      <LicenseModal
        open={licenseModalOpen}
        license={license}
        onClose={() => setLicenseModalOpen(false)}
        onLicenseUpdated={onLicenseUpdated}
      />
    </div>
  );
};
