import React, { useEffect, useState } from 'react';

interface SafeAvatarProps {
  src?: string;
  name: string;
  size?: number;
  borderColor?: string;
}

const PALETTE = ['#f97316', '#10b981', '#6366f1', '#ec4899', '#eab308', '#06b6d4'];

function pickColor(name: string): string {
  let hash = 0;
  for (let i = 0; i < name.length; i++) {
    hash = (hash * 31 + name.charCodeAt(i)) | 0;
  }
  return PALETTE[Math.abs(hash) % PALETTE.length];
}

export const SafeAvatar: React.FC<SafeAvatarProps> = ({
  src,
  name,
  size = 42,
  borderColor = 'rgba(255,255,255,0.28)',
}) => {
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setFailed(false);
  }, [src]);

  const initial = (name || 'K').trim().replace(/^@+/, '').charAt(0).toUpperCase() || 'K';
  const bg = pickColor(name || 'viewer');

  if (!src || failed) {
    return (
      <div
        style={{
          width: size,
          height: size,
          borderRadius: '50%',
          background: `linear-gradient(135deg, ${bg}, #0f172a)`,
          border: `2px solid ${borderColor}`,
          display: 'inline-flex',
          alignItems: 'center',
          justifyContent: 'center',
          color: '#fff',
          fontWeight: 800,
          fontSize: Math.round(size * 0.44),
          flexShrink: 0,
          userSelect: 'none',
        }}
      >
        {initial}
      </div>
    );
  }

  return (
    <img
      src={src}
      alt={name}
      width={size}
      height={size}
      onError={() => setFailed(true)}
      style={{
        width: size,
        height: size,
        borderRadius: '50%',
        objectFit: 'cover',
        border: `2px solid ${borderColor}`,
        flexShrink: 0,
      }}
    />
  );
};
