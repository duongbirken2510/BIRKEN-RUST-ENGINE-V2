import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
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
} from './live/types';
import { StarterStage3D } from './game/StarterStage3D';
import { Dashboard } from './components/Dashboard';
import { soundEngine } from './audio/soundEngine';

const DEFAULT_SETTINGS: GameSettings = {
  stageTitle: 'ĐẤU TRƯỜNG TƯƠNG TÁC 3D',
  stageSubtitle: 'Thả Tim • Bình Luận • Follow Lên Sân Khấu!',
  themeId: 'cyber_arena',
  giftBarMode: 'auto6s',
  heartBoostTarget: 100,
  followSpawnEnabled: true,
  mascotEnabled: true,
};

const DEFAULT_AUDIO: AudioSettings = {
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

const DEFAULT_STATS: LiveStats = {
  isConnected: false,
  isConnecting: false,
  username: '',
  roomId: '',
  viewerCount: 0,
  totalLikes: 0,
  totalGifts: 0,
  totalChats: 0,
  hasSignApiKey: false,
  activeStages: 0,
  ecoGpuSaver: false,
};

export const App: React.FC = () => {
  const isStageView = useMemo(() => {
    const q = new URLSearchParams(window.location.search);
    return q.get('view') === 'stage';
  }, []);

  const isActivateRoute = useMemo(() => window.location.pathname === '/activate', []);

  const stageInstanceId = useMemo(
    () => (isStageView ? `stg_${Date.now()}_${Math.random().toString(36).slice(2, 7)}` : ''),
    [isStageView]
  );

  const [port, setPort] = useState<number>(4050);
  const [stageUrl, setStageUrl] = useState<string>('http://lvh.me:4050/?view=stage');
  const [config, setConfig] = useState<EngineConfig>({
    appCode: 'birken-rust-starter',
    appName: 'Birken Rust LIVE Engine V2',
    shortTitle: 'Rust LIVE Engine V2',
    version: '2.0.0',
    securityVersion: '2.0.0-rust-v72',
    hwidPrefix: 'BRK2',
    defaultPort: 4050,
    edition: 'PRO_99K',
    priceVnd: 99000,
    priceFormatted: '99.000đ',
    combo10PriceVnd: 680000,
    vipAllPriceVnd: 999000,
    priceUsd: '9.99',
    vieneuDaemonPort: 18480,
    vieneuReleaseVersion: 'v0.2.6',
  });
  const [settings, setSettings] = useState<GameSettings>(DEFAULT_SETTINGS);
  const [audio, setAudio] = useState<AudioSettings>(DEFAULT_AUDIO);
  const [stats, setStats] = useState<LiveStats>(DEFAULT_STATS);
  const [license, setLicense] = useState<LicenseStatusPayload | null>(null);
  const [vieneu, setVieNeu] = useState<VieNeuStatus>({
    state: 'not_installed',
    progressPct: 0,
    message: 'Đang kiểm tra trạng thái VieNeu-TTS-Rust...',
    sharedDir: '%LOCALAPPDATA%\\BirkenShared\\VieNeu-Rust',
    daemonPort: 18480,
    binaryInstalled: false,
    modelInstalled: false,
    daemonHealthy: false,
    voices: [],
  });
  const [recentChannels, setRecentChannels] = useState<string[]>([]);
  const [ownerStageId, setOwnerStageId] = useState<string>('');

  const [lastChat, setLastChat] = useState<LiveChatEvent | null>(null);
  const [lastGift, setLastGift] = useState<LiveGiftEvent | null>(null);
  const [lastSocial, setLastSocial] = useState<LiveSocialEvent | null>(null);

  // 3-Layer Audio Handover Ownership:
  // - External Stage (`?view=stage`): plays ONLY if it is the oldest active `ownerStageId`
  // - Admin Dashboard: muted by default (`adminPreviewAudio: false`), OR plays when user toggles `Loa Admin: BẬT` while no external stage owns audio
  const allowedToSpeak = useMemo(() => {
    if (isStageView) {
      return !ownerStageId || ownerStageId === stageInstanceId;
    }
    return audio.adminPreviewAudio;
  }, [isStageView, ownerStageId, stageInstanceId, audio.adminPreviewAudio]);

  const allowedRef = useRef(allowedToSpeak);
  allowedRef.current = allowedToSpeak;

  useEffect(() => {
    soundEngine.updateConfig(audio, allowedToSpeak);
  }, [audio, allowedToSpeak]);

  // Initial state hydration
  useEffect(() => {
    fetch('/api/state')
      .then((r) => r.json())
      .then((j) => {
        if (!j.ok) return;
        if (j.port) setPort(j.port);
        if (j.stageUrl) setStageUrl(j.stageUrl);
        if (j.config) setConfig(j.config);
        if (j.settings) setSettings(j.settings);
        if (j.audio) setAudio(j.audio);
        if (j.stats) setStats(j.stats);
        if (j.license) setLicense(j.license);
        if (j.vieneu) setVieNeu(j.vieneu);
        if (Array.isArray(j.recentChannels)) setRecentChannels(j.recentChannels);
      })
      .catch(() => {});
  }, []);

  // SSE Realtime Stream
  useEffect(() => {
    const url = isStageView
      ? `/api/events?stage=${encodeURIComponent(stageInstanceId)}`
      : '/api/events';
    const es = new EventSource(url);

    es.addEventListener('settings', (ev) => {
      try {
        setSettings(JSON.parse((ev as MessageEvent).data));
      } catch {}
    });
    es.addEventListener('audio', (ev) => {
      try {
        setAudio(JSON.parse((ev as MessageEvent).data));
      } catch {}
    });
    es.addEventListener('stats', (ev) => {
      try {
        setStats(JSON.parse((ev as MessageEvent).data));
      } catch {}
    });
    es.addEventListener('license', (ev) => {
      try {
        setLicense(JSON.parse((ev as MessageEvent).data));
      } catch {}
    });
    es.addEventListener('vieneuStatus', (ev) => {
      try {
        setVieNeu(JSON.parse((ev as MessageEvent).data));
      } catch {}
    });
    es.addEventListener('vieneuProgress', (ev) => {
      try {
        const p = JSON.parse((ev as MessageEvent).data);
        setVieNeu((prev) => ({
          ...prev,
          state: 'installing',
          progressPct: p.progressPct ?? prev.progressPct,
          message: p.message ?? prev.message,
        }));
      } catch {}
    });
    es.addEventListener('recentChannels', (ev) => {
      try {
        setRecentChannels(JSON.parse((ev as MessageEvent).data));
      } catch {}
    });
    es.addEventListener('speaker', (ev) => {
      try {
        const sp = JSON.parse((ev as MessageEvent).data);
        setOwnerStageId(sp.ownerStageId || '');
      } catch {}
    });

    es.addEventListener('chat', (ev) => {
      try {
        const chat: LiveChatEvent = JSON.parse((ev as MessageEvent).data);
        setLastChat(chat);
        soundEngine.playSfx('chat');
        if (allowedRef.current) {
          soundEngine.speak(`${chat.nickname} nói: ${chat.comment}`, 1);
        }
      } catch {}
    });

    es.addEventListener('follow', (ev) => {
      try {
        const fol: LiveSocialEvent = JSON.parse((ev as MessageEvent).data);
        setLastSocial(fol);
        soundEngine.playSfx('follow');
        if (allowedRef.current) {
          soundEngine.speak(`Cảm ơn ${fol.nickname} đã follow ủng hộ kênh nhé!`, 2);
        }
      } catch {}
    });

    es.addEventListener('like', (ev) => {
      try {
        const lk: LiveSocialEvent = JSON.parse((ev as MessageEvent).data);
        setLastSocial(lk);
        soundEngine.playSfx('like');
      } catch {}
    });

    es.addEventListener('gift', (ev) => {
      try {
        const gf: LiveGiftEvent = JSON.parse((ev as MessageEvent).data);
        setLastGift(gf);
        soundEngine.playSfx('gift');
        if (allowedRef.current) {
          soundEngine.speak(`Cảm ơn ${gf.nickname} đã gửi ${gf.giftName} thật tuyệt vời!`, 5);
        }
      } catch {}
    });

    if (isStageView) {
      soundEngine.unlockFromGesture();
    }

    return () => {
      es.close();
    };
  }, [isStageView, stageInstanceId]);

  const handleSaveSettings = useCallback((patch: Partial<GameSettings>) => {
    setSettings((prev) => {
      const next = { ...prev, ...patch };
      void fetch('/api/settings', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(next),
      });
      return next;
    });
  }, []);

  const handleSaveAudio = useCallback((patch: Partial<AudioSettings>) => {
    setAudio((prev) => {
      const next = { ...prev, ...patch };
      void fetch('/api/audio', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(next),
      });
      return next;
    });
  }, []);

  const handleRefreshVieNeu = useCallback((next?: VieNeuStatus) => {
    if (next) {
      setVieNeu(next);
      return;
    }
    fetch('/api/tts/vieneu/status')
      .then((r) => r.json())
      .then((j) => setVieNeu(j))
      .catch(() => {});
  }, []);

  // Standalone 1080x1920 9:16 Stage Mode for OBS / TikTok LIVE Studio
  if (isStageView) {
    return (
      <div className="standalone-stage-viewport" onClick={() => soundEngine.unlockFromGesture()}>
        <StarterStage3D
          settings={settings}
          stats={stats}
          lastChat={lastChat}
          lastGift={lastGift}
          lastSocial={lastSocial}
        />
      </div>
    );
  }

  if (!license) {
    return (
      <div className="boot-loading">
        <span>🦀 Đang khởi tạo nhân Birken Rust LIVE Engine V2...</span>
      </div>
    );
  }

  return (
    <Dashboard
      port={port}
      stageUrl={stageUrl}
      config={config}
      settings={settings}
      audio={audio}
      stats={stats}
      license={license}
      vieneu={vieneu}
      recentChannels={recentChannels}
      lastChat={lastChat}
      lastGift={lastGift}
      lastSocial={lastSocial}
      initialOpenLicense={isActivateRoute}
      onSaveSettings={handleSaveSettings}
      onSaveAudio={handleSaveAudio}
      onLicenseUpdated={setLicense}
      onRefreshVieNeu={handleRefreshVieNeu}
    />
  );
};
