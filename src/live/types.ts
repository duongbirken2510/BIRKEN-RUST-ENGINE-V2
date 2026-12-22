export type EditionTier = 'PRO_99K' | 'GLOBAL_USD999' | 'FREE_0D';

export interface EngineConfig {
  appCode: string;
  appName: string;
  shortTitle: string;
  version: string;
  securityVersion: string;
  hwidPrefix: string;
  defaultPort: number;
  edition: EditionTier;
  priceVnd: number;
  priceFormatted: string;
  combo10PriceVnd: number;
  vipAllPriceVnd: number;
  priceUsd: string;
  vieneuDaemonPort: number;
  vieneuReleaseVersion: string;
}

export interface GameSettings {
  stageTitle: string;
  stageSubtitle: string;
  themeId: 'cyber_arena' | 'emerald_palace' | 'royal_gold' | 'cozy_xmas';
  giftBarMode: 'off' | 'auto6s' | 'cycle' | 'on';
  heartBoostTarget: number;
  followSpawnEnabled: boolean;
  mascotEnabled: boolean;
}

export interface AudioSettings {
  masterMuted: boolean;
  adminPreviewAudio: boolean;
  ttsEnabled: boolean;
  sfxEnabled: boolean;
  bgmEnabled: boolean;
  ttsVoice: string;
  ttsEmotion: string;
  ttsSpeed: number;
  ttsVolume: number;
  sfxVolume: number;
  bgmVolume: number;
}

export interface LiveStats {
  isConnected: boolean;
  isConnecting: boolean;
  username: string;
  roomId: string;
  viewerCount: number;
  totalLikes: number;
  totalGifts: number;
  totalChats: number;
  hasSignApiKey: boolean;
  activeStages: number;
  ecoGpuSaver: boolean;
  errorCode?: string;
  error?: string;
}

export interface SepayPlanOption {
  planCode: string;
  shortTag: string;
  label: string;
  amount: number;
  discountedAmount: number;
  priceFormatted: string;
  badge: string;
  transferCode: string;
  qrImageUrl: string;
}

export interface LicenseStatusPayload {
  activated: boolean;
  edition: EditionTier;
  appCode: string;
  appName: string;
  hwid: string;
  planCode: string;
  planLabel: string;
  expiryFormatted: string;
  customerName: string;
  customerPhone: string;
  prefillPhone: string;
  licenseKeyMasked: string;
  trialUsed: boolean;
  trialHours: number;
  minutesRemaining?: number | null;
  expired: boolean;
  revoked: boolean;
  leaseExpired: boolean;
  fakeServerBlocked: boolean;
  upgradeRequired: boolean;
  reason: string;
  bankName: string;
  accountNumber: string;
  accountHolder: string;
  paypalCheckoutUrl: string;
  sepayOptions: SepayPlanOption[];
}

export interface VieNeuVoiceItem {
  id: string;
  name: string;
  region: string;
  gender: string;
  isCloned: boolean;
}

export interface VieNeuStatus {
  state: 'not_installed' | 'installing' | 'ready' | 'running' | 'error';
  progressPct: number;
  message: string;
  sharedDir: string;
  daemonPort: number;
  binaryInstalled: boolean;
  modelInstalled: boolean;
  daemonHealthy: boolean;
  voices: VieNeuVoiceItem[];
}

export interface LiveChatEvent {
  id: string;
  userId: string;
  nickname: string;
  avatar: string;
  comment: string;
  ts: number;
}

export interface LiveGiftEvent {
  id: string;
  userId: string;
  nickname: string;
  avatar: string;
  giftId: number;
  giftName: string;
  giftIcon: string;
  unitCoins: number;
  repeatCount: number;
  totalCoins: number;
  ts: number;
}

export interface LiveSocialEvent {
  userId: string;
  nickname: string;
  avatar: string;
  kind: 'follow' | 'share' | 'like';
  likeCount?: number;
  totalLikes?: number;
  ts: number;
}
