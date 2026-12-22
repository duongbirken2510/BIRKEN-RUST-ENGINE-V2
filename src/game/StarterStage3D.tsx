/**
 * Starter 9:16 (1080x1920) 60 FPS Three.js WebGL Interactive Stage.
 * -> Replace this single file (`src/game/StarterStage3D.tsx`) when creating a new Birken commercial game!
 * Includes:
 * - Capped DPR (<= 1.5) & clean Three.js geometry/material disposal on unmount
 * - Interactive 3D Crystal Core + Orbital Voxel Ring reacting to Chat, Follow, Like, and Gift bursts
 * - Mobile 9:16 Safe-Zone HUD (Top Donor Podium, Community Heart-Boost Bar, Live Event Toast, 4-Mode Anti-OCR Pure-Number Gift Ladder)
 */

import React, { useEffect, useRef, useState } from 'react';
import * as THREE from 'three';
import type {
  GameSettings,
  LiveChatEvent,
  LiveGiftEvent,
  LiveSocialEvent,
  LiveStats,
} from '../live/types';
import { SafeAvatar } from '../components/SafeAvatar';

export interface StageFeedItem {
  id: string;
  kind: 'chat' | 'follow' | 'gift' | 'like';
  userId: string;
  nickname: string;
  avatar: string;
  label: string;
  coins?: number;
}

interface StarterStage3DProps {
  settings: GameSettings;
  stats: LiveStats;
  lastChat: LiveChatEvent | null;
  lastGift: LiveGiftEvent | null;
  lastSocial: LiveSocialEvent | null;
}

const PURE_NUMBER_GIFT_TIERS = [
  { label: 'LV.1', coins: 1, pink: true },
  { label: 'LV.2', coins: 5 },
  { label: 'LV.3', coins: 10 },
  { label: 'LV.4', coins: 20 },
  { label: 'LV.5', coins: 30 },
  { label: 'LV.6', coins: 100 },
  { label: 'LV.7', coins: 500 },
  { label: 'MAX', coins: 1000 },
];

const THEME_PALETTES: Record<
  GameSettings['themeId'],
  { bgTop: string; bgBot: string; coreHex: number; ringHex: number; accent: string }
> = {
  cyber_arena: {
    bgTop: '#090d1e',
    bgBot: '#1b1035',
    coreHex: 0xf97316,
    ringHex: 0x38bdf8,
    accent: '#fb923c',
  },
  emerald_palace: {
    bgTop: '#041f1e',
    bgBot: '#09382e',
    coreHex: 0x10b981,
    ringHex: 0xfbbf24,
    accent: '#34d399',
  },
  royal_gold: {
    bgTop: '#1c0f0a',
    bgBot: '#3b170e',
    coreHex: 0xf59e0b,
    ringHex: 0xf43f5e,
    accent: '#fbbf24',
  },
  cozy_xmas: {
    bgTop: '#0d231a',
    bgBot: '#2c0e14',
    coreHex: 0xef4444,
    ringHex: 0x22c55e,
    accent: '#f87171',
  },
};

export const StarterStage3D: React.FC<StarterStage3DProps> = ({
  settings,
  stats,
  lastChat,
  lastGift,
  lastSocial,
}) => {
  const mountRef = useRef<HTMLDivElement | null>(null);
  const pulseRef = useRef<number>(0);
  const spinBoostRef = useRef<number>(0);
  const themeRef = useRef(settings.themeId);
  themeRef.current = settings.themeId;

  const [feed, setFeed] = useState<StageFeedItem[]>([]);
  const [topDonors, setTopDonors] = useState<
    Array<{ userId: string; nickname: string; avatar: string; coins: number }>
  >([]);
  const [heroBanner, setHeroBanner] = useState<string | null>(null);
  const [showGiftBar, setShowGiftBar] = useState(settings.giftBarMode === 'on');

  // 4-Mode Anti-OCR Gift Resolution Ladder visibility controller
  useEffect(() => {
    if (settings.giftBarMode === 'off') {
      setShowGiftBar(false);
      return;
    }
    if (settings.giftBarMode === 'on') {
      setShowGiftBar(true);
      return;
    }
    if (settings.giftBarMode === 'cycle') {
      setShowGiftBar(true);
      const iv = setInterval(() => {
        setShowGiftBar((prev) => !prev);
      }, 9000);
      return () => clearInterval(iv);
    }
    setShowGiftBar(false);
  }, [settings.giftBarMode]);

  // React to incoming Chat
  useEffect(() => {
    if (!lastChat) return;
    pulseRef.current = Math.min(1.6, pulseRef.current + 0.35);
    setFeed((prev) =>
      [
        {
          id: lastChat.id,
          kind: 'chat' as const,
          userId: lastChat.userId,
          nickname: lastChat.nickname,
          avatar: lastChat.avatar,
          label: lastChat.comment,
        },
        ...prev,
      ].slice(0, 5)
    );
  }, [lastChat]);

  // React to incoming Follow / Share / Like
  useEffect(() => {
    if (!lastSocial) return;
    if (lastSocial.kind === 'follow') {
      pulseRef.current = 1.3;
      spinBoostRef.current = 2.2;
      setHeroBanner(`🌟 @${lastSocial.nickname} vừa Follow lên sân khấu!`);
      const t = setTimeout(() => setHeroBanner(null), 3200);
      setFeed((prev) =>
        [
          {
            id: `fol_${lastSocial.ts}_${lastSocial.userId}`,
            kind: 'follow' as const,
            userId: lastSocial.userId,
            nickname: lastSocial.nickname,
            avatar: lastSocial.avatar,
            label: '🌟 Đã Follow ủng hộ kênh!',
          },
          ...prev,
        ].slice(0, 5)
      );
      return () => clearTimeout(t);
    } else if (lastSocial.kind === 'like') {
      pulseRef.current = Math.min(1.4, pulseRef.current + 0.22);
    }
  }, [lastSocial]);

  // React to incoming Gift
  useEffect(() => {
    if (!lastGift) return;
    pulseRef.current = 2.0;
    spinBoostRef.current = 4.5;
    setHeroBanner(`👏 @${lastGift.nickname} — Thank you! (+${lastGift.totalCoins})`);
    if (settings.giftBarMode === 'auto6s') {
      setShowGiftBar(true);
    }
    const t = setTimeout(() => {
      setHeroBanner(null);
      if (settings.giftBarMode === 'auto6s') setShowGiftBar(false);
    }, 5500);

    setFeed((prev) =>
      [
        {
          id: lastGift.id,
          kind: 'gift' as const,
          userId: lastGift.userId,
          nickname: lastGift.nickname,
          avatar: lastGift.avatar,
          label: `🎁 ${lastGift.giftName} ×${lastGift.repeatCount}`,
          coins: lastGift.totalCoins,
        },
        ...prev,
      ].slice(0, 5)
    );

    setTopDonors((prev) => {
      const map = new Map(prev.map((d) => [d.userId, { ...d }]));
      const cur = map.get(lastGift.userId);
      if (cur) {
        cur.coins += lastGift.totalCoins;
        cur.nickname = lastGift.nickname;
        if (lastGift.avatar) cur.avatar = lastGift.avatar;
      } else {
        map.set(lastGift.userId, {
          userId: lastGift.userId,
          nickname: lastGift.nickname,
          avatar: lastGift.avatar,
          coins: lastGift.totalCoins,
        });
      }
      return Array.from(map.values())
        .sort((a, b) => b.coins - a.coins)
        .slice(0, 4);
    });

    return () => clearTimeout(t);
  }, [lastGift, settings.giftBarMode]);

  // 60 FPS Three.js WebGL Canvas Loop
  useEffect(() => {
    const container = mountRef.current;
    if (!container) return;

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(45, 9 / 16, 0.1, 100);
    camera.position.set(0, 1.4, 7.6);
    camera.lookAt(0, 0.1, 0);

    const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: 'high-performance' });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 1.5));
    renderer.setSize(container.clientWidth || 540, container.clientHeight || 960);
    container.innerHTML = '';
    container.appendChild(renderer.domElement);

    const ambient = new THREE.AmbientLight(0xffffff, 0.85);
    scene.add(ambient);
    const keyLight = new THREE.DirectionalLight(0xfff5e6, 2.1);
    keyLight.position.set(3, 6, 5);
    scene.add(keyLight);
    const rimLight = new THREE.PointLight(0x38bdf8, 2.6, 18);
    rimLight.position.set(-3, -2, 3);
    scene.add(rimLight);

    const pal = THEME_PALETTES[themeRef.current] || THEME_PALETTES.cyber_arena;

    // Central faceted energy crystal
    const coreGeo = new THREE.OctahedronGeometry(1.22, 1);
    const coreMat = new THREE.MeshStandardMaterial({
      color: pal.coreHex,
      emissive: pal.coreHex,
      emissiveIntensity: 0.38,
      metalness: 0.35,
      roughness: 0.2,
      flatShading: true,
    });
    const coreMesh = new THREE.Mesh(coreGeo, coreMat);
    scene.add(coreMesh);

    // Orbital voxel cubes ring (24 instanced-style lightweight meshes)
    const orbitGroup = new THREE.Group();
    const voxelGeo = new THREE.BoxGeometry(0.24, 0.24, 0.24);
    const voxelMat = new THREE.MeshStandardMaterial({
      color: pal.ringHex,
      emissive: pal.ringHex,
      emissiveIntensity: 0.28,
      metalness: 0.45,
      roughness: 0.25,
    });
    const voxels: THREE.Mesh[] = [];
    for (let i = 0; i < 24; i++) {
      const m = new THREE.Mesh(voxelGeo, voxelMat);
      const angle = (i / 24) * Math.PI * 2;
      m.position.set(Math.cos(angle) * 2.35, Math.sin(angle * 3) * 0.28, Math.sin(angle) * 2.35);
      orbitGroup.add(m);
      voxels.push(m);
    }
    scene.add(orbitGroup);

    // Shockwave halo torus
    const haloGeo = new THREE.TorusGeometry(1.9, 0.035, 12, 64);
    const haloMat = new THREE.MeshBasicMaterial({
      color: 0xfde68a,
      transparent: true,
      opacity: 0.45,
    });
    const haloMesh = new THREE.Mesh(haloGeo, haloMat);
    haloMesh.rotation.x = Math.PI * 0.42;
    scene.add(haloMesh);

    const onResize = () => {
      if (!container) return;
      const w = container.clientWidth || 540;
      const h = container.clientHeight || 960;
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      renderer.setSize(w, h);
    };
    const ro = new ResizeObserver(onResize);
    ro.observe(container);

    let rafId = 0;
    let lastTime = performance.now();

    const animate = (now: number) => {
      rafId = requestAnimationFrame(animate);
      const dt = Math.min(0.05, (now - lastTime) / 1000);
      lastTime = now;

      const curPal = THEME_PALETTES[themeRef.current] || THEME_PALETTES.cyber_arena;
      coreMat.color.setHex(curPal.coreHex);
      coreMat.emissive.setHex(curPal.coreHex);
      voxelMat.color.setHex(curPal.ringHex);
      voxelMat.emissive.setHex(curPal.ringHex);

      pulseRef.current = Math.max(0, pulseRef.current - dt * 1.8);
      spinBoostRef.current = Math.max(0, spinBoostRef.current - dt * 2.4);

      const scale = 1 + pulseRef.current * 0.24 + Math.sin(now * 0.003) * 0.04;
      coreMesh.scale.setScalar(scale);
      coreMesh.rotation.y += dt * (0.9 + spinBoostRef.current);
      coreMesh.rotation.x = Math.sin(now * 0.0015) * 0.22;

      orbitGroup.rotation.y -= dt * (0.55 + spinBoostRef.current * 0.65);
      orbitGroup.rotation.z = Math.sin(now * 0.001) * 0.16;
      voxels.forEach((v, i) => {
        v.rotation.x += dt * 1.6;
        v.rotation.y += dt * 1.2;
        v.position.y = Math.sin(now * 0.003 + i * 0.5) * (0.28 + pulseRef.current * 0.22);
      });

      haloMesh.scale.setScalar(1 + pulseRef.current * 0.35);
      haloMat.opacity = 0.32 + Math.min(0.55, pulseRef.current * 0.35);

      renderer.render(scene, camera);
    };
    rafId = requestAnimationFrame(animate);

    return () => {
      cancelAnimationFrame(rafId);
      ro.disconnect();
      coreGeo.dispose();
      coreMat.dispose();
      voxelGeo.dispose();
      voxelMat.dispose();
      haloGeo.dispose();
      haloMat.dispose();
      renderer.dispose();
    };
  }, []);

  const palette = THEME_PALETTES[settings.themeId] || THEME_PALETTES.cyber_arena;
  const heartProgress = Math.min(
    100,
    Math.round(((stats.totalLikes % Math.max(10, settings.heartBoostTarget)) / Math.max(10, settings.heartBoostTarget)) * 100)
  );

  return (
    <div
      className="stage-9x16-root"
      style={{
        background: `radial-gradient(circle at 50% 38%, rgba(249,115,22,0.22), transparent 58%), linear-gradient(180deg, ${palette.bgTop} 0%, ${palette.bgBot} 100%)`,
      }}
    >
      {/* 60 FPS WebGL Canvas Layer */}
      <div ref={mountRef} className="stage-webgl-canvas" />

      {/* Top Safe-Zone Honor Podium (y >= 9%) */}
      <div className="stage-top-hud">
        <div className="stage-live-chip">
          <span className={`dot ${stats.isConnected ? 'on' : ''}`} />
          <span>{stats.isConnected ? `@${stats.username}` : 'BIRKEN RUST V2 • 60 FPS'}</span>
          {stats.viewerCount > 0 && <strong>👁 {stats.viewerCount}</strong>}
        </div>

        <h1 className="stage-headline" style={{ textShadow: `0 4px 22px ${palette.accent}66` }}>
          {settings.stageTitle}
        </h1>
        <div className="stage-subline">{settings.stageSubtitle}</div>

        {topDonors.length > 0 && (
          <div className="stage-podium-row">
            {topDonors.map((d, idx) => (
              <div key={d.userId} className="podium-chip">
                <span className="rank-crown">{idx === 0 ? '👑' : `#${idx + 1}`}</span>
                <SafeAvatar src={d.avatar} name={d.nickname} size={34} borderColor={palette.accent} />
                <div className="podium-meta">
                  <strong>@{d.nickname}</strong>
                  <span>+{d.coins}</span>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* Center Celebration Banner */}
      {heroBanner && <div className="stage-hero-toast">{heroBanner}</div>}

      {/* Lower Safe-Zone Feed + Heart Boost + Pure-Number Anti-OCR Tier Bar */}
      <div className="stage-bottom-hud">
        <div className="heart-boost-bar">
          <div className="heart-boost-fill" style={{ width: `${heartProgress}%` }} />
          <span>
            💗 Năng Lượng Tim Cộng Đồng: {stats.totalLikes} ({heartProgress}% Boost)
          </span>
        </div>

        {feed.length > 0 && (
          <div className="stage-feed-list">
            {feed.slice(0, 3).map((item) => (
              <div key={item.id} className={`stage-feed-row ${item.kind}`}>
                <SafeAvatar src={item.avatar} name={item.nickname} size={26} />
                <strong>@{item.nickname}</strong>
                <span>{item.label}</span>
              </div>
            ))}
          </div>
        )}

        {showGiftBar && (
          <div className="anti-ocr-tier-row">
            {PURE_NUMBER_GIFT_TIERS.map((t) => (
              <div key={t.label} className={`tier-card ${t.pink ? 'pink' : ''}`}>
                <span className="tier-top">{t.label}</span>
                <strong className="tier-num">{t.coins}</strong>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
