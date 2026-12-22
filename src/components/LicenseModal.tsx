import React, { useEffect, useState } from 'react';
import type { LicenseStatusPayload } from '../live/types';

interface LicenseModalProps {
  open: boolean;
  license: LicenseStatusPayload;
  onClose: () => void;
  onLicenseUpdated: (next: LicenseStatusPayload) => void;
}

export const LicenseModal: React.FC<LicenseModalProps> = ({
  open,
  license,
  onClose,
  onLicenseUpdated,
}) => {
  const [phone, setPhone] = useState(license.customerPhone || license.prefillPhone || '');
  const [selectedPlan, setSelectedPlan] = useState('LIFETIME');
  const [refCode, setRefCode] = useState('');
  const [refVerifiedMsg, setRefVerifiedMsg] = useState<string | null>(null);
  const [manualKey, setManualKey] = useState('');
  const [showManualKey, setShowManualKey] = useState(false);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    if (!phone && (license.customerPhone || license.prefillPhone)) {
      setPhone(license.customerPhone || license.prefillPhone);
    }
  }, [license.customerPhone, license.prefillPhone, phone]);

  // 3-second automated SePay VietQR payment polling while modal is open and unactivated
  useEffect(() => {
    if (!open || license.activated || license.edition === 'FREE_0D') return;
    const timer = setInterval(async () => {
      try {
        const r = await fetch('/api/license/check-sepay', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ phone, refCode }),
        });
        const j = await r.json();
        if (j.ok && j.paid && j.license) {
          onLicenseUpdated(j.license);
          setMsg({ ok: true, text: j.message || '🎉 Đã mở khóa Bản Quyền Trọn Đời tự động!' });
        }
      } catch {}
    }, 3500);
    return () => clearInterval(timer);
  }, [open, license.activated, license.edition, phone, refCode, onLicenseUpdated]);

  if (!open) return null;

  const activeOption =
    license.sepayOptions.find((o) => o.planCode === selectedPlan) || license.sepayOptions[0];

  const handleStartTrialOrFree = async () => {
    setBusy(true);
    setMsg(null);
    try {
      const r = await fetch('/api/license/trial', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ phone }),
      });
      const j = await r.json();
      if (!r.ok || !j.ok) {
        setMsg({ ok: false, text: j.error || 'Chưa thể kích hoạt. Vui lòng kiểm tra SĐT Zalo.' });
      } else {
        onLicenseUpdated(j.license);
        setMsg({ ok: true, text: j.message || '🎉 Đã mở khóa thành công!' });
      }
    } catch (e: unknown) {
      setMsg({ ok: false, text: String((e as Error)?.message || e) });
    } finally {
      setBusy(false);
    }
  };

  const handleValidateRef = async () => {
    if (!refCode.trim()) return;
    setRefVerifiedMsg(null);
    try {
      const r = await fetch(`/api/license/validate-ref?code=${encodeURIComponent(refCode.trim())}`);
      const j = await r.json();
      if (j.ok && j.valid !== false) {
        setRefVerifiedMsg(`✅ Đã áp dụng mã CTV ${refCode.toUpperCase()} (-20.000đ cho gói Combo/VIP)!`);
        const rs = await fetch(
          `/api/license/status?phone=${encodeURIComponent(phone)}&ref=${encodeURIComponent(refCode.trim())}`
        );
        if (rs.ok) onLicenseUpdated(await rs.json());
      } else {
        setRefVerifiedMsg(j.error || 'Mã CTV không tồn tại.');
      }
    } catch {}
  };

  const handleActivateManualKey = async () => {
    setBusy(true);
    setMsg(null);
    try {
      const r = await fetch('/api/license/activate-key', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ licenseKey: manualKey, customerPhone: phone }),
      });
      const j = await r.json();
      if (!r.ok || !j.ok) {
        setMsg({ ok: false, text: j.error || 'Mã Key V2 không hợp lệ.' });
      } else {
        onLicenseUpdated(j.license);
        setMsg({ ok: true, text: j.message || '🎉 Đã kích hoạt Key V2 thành công!' });
      }
    } catch (e: unknown) {
      setMsg({ ok: false, text: String((e as Error)?.message || e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-box" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <div>
            <span className="badge-pill rust">🔐 Bảo Mật Ed25519 KEY2 + LEASE2 (Rust Native)</span>
            <h2>
              {license.edition === 'FREE_0D'
                ? '🎁 Kích Hoạt Bản Cộng Đồng Miễn Phí 0đ'
                : `👑 Bản Quyền ${license.appName}`}
            </h2>
          </div>
          <button type="button" className="btn-close" onClick={onClose}>
            ✕
          </button>
        </div>

        <div className="hwid-strip">
          <span>Mã thiết bị phần cứng (RAM-Only HWID):</span>
          <code>{license.hwid}</code>
          <button
            type="button"
            className="btn-secondary sm"
            onClick={() => navigator.clipboard?.writeText(license.hwid)}
          >
            Chép Mã Máy
          </button>
        </div>

        {license.activated ? (
          <div className="activated-hero">
            <div className="act-badge">✅ ĐÃ KÍCH HOẠT BẢN QUYỀN CHÍNH HÃNG</div>
            <h3>{license.planLabel}</h3>
            <p>
              Khách hàng: <strong>{license.customerName}</strong> • Thời hạn:{' '}
              <strong>{license.expiryFormatted}</strong>
            </p>
            <code>{license.licenseKeyMasked}</code>
          </div>
        ) : (
          <p className="muted-note">{license.reason}</p>
        )}

        {/* Mode 1: 12-Hour Zalo Trial or FREE_0D Community Unlock */}
        {!license.activated && (!license.trialUsed || license.edition === 'FREE_0D') && (
          <div className="trial-card">
            <h4>
              {license.edition === 'FREE_0D'
                ? '🚀 Mở khóa Miễn phí Vĩnh viễn (Chỉ nhập SĐT Zalo 1 lần)'
                : '🎁 Chế độ 1: Nhận Key Dùng Thử Miễn Phí 12 Giờ (720 Phút)'}
            </h4>
            <div className="inline-input-row">
              <input
                className="input-text"
                placeholder="Nhập SĐT Zalo 10 số của bạn (VD: 0976xxxxxx)"
                value={phone}
                onChange={(e) => setPhone(e.target.value)}
              />
              <button
                type="button"
                className="btn-primary emerald-grad"
                disabled={busy}
                onClick={handleStartTrialOrFree}
              >
                {busy
                  ? 'Đang ký số Ed25519...'
                  : license.edition === 'FREE_0D'
                    ? 'Mở Khóa 0đ Ngay'
                    : 'Nhận 12h Dùng Thử'}
              </button>
            </div>
          </div>
        )}

        {/* Mode 2: 3-Option VietQR SePay Auto-Unlock (3 Seconds) */}
        {license.edition !== 'FREE_0D' && activeOption && (
          <div className="sepay-section">
            <h4>⚡ Chế độ 2: Mua Đứt Bản Quyền Trọn Đời — Tự Mở Khóa Sau 3 Giây</h4>
            <div className="plan-grid-3">
              {license.sepayOptions.map((opt) => (
                <button
                  key={opt.planCode}
                  type="button"
                  className={`plan-card ${selectedPlan === opt.planCode ? 'selected' : ''}`}
                  onClick={() => setSelectedPlan(opt.planCode)}
                >
                  <span className="plan-tag">{opt.badge}</span>
                  <strong>{opt.label}</strong>
                  <span className="plan-price">{opt.priceFormatted}</span>
                </button>
              ))}
            </div>

            <div className="qr-checkout-grid">
              <img
                src={activeOption.qrImageUrl}
                alt="VietQR SePay Auto Unlock"
                className="vietqr-img"
              />
              <div className="qr-details">
                <div>
                  Ngân hàng: <strong>{license.bankName}</strong> • STK:{' '}
                  <strong>{license.accountNumber}</strong>
                </div>
                <div>
                  Chủ TK: <strong>{license.accountHolder}</strong>
                </div>
                <div>
                  Số tiền: <strong className="orange-txt">{activeOption.priceFormatted}</strong>
                </div>
                <div>
                  Nội dung CK tự động: <code>{activeOption.transferCode}</code>
                </div>

                <div className="inline-input-row" style={{ marginTop: 8 }}>
                  <input
                    className="input-text sm"
                    placeholder="Mã giới thiệu CTV (-20K gói Combo/VIP)"
                    value={refCode}
                    onChange={(e) => setRefCode(e.target.value)}
                  />
                  <button type="button" className="btn-secondary sm" onClick={handleValidateRef}>
                    Áp mã
                  </button>
                </div>
                {refVerifiedMsg && <div className="tiny-note">{refVerifiedMsg}</div>}

                <div style={{ display: 'flex', gap: 8, marginTop: 10, flexWrap: 'wrap' }}>
                  <a
                    href={license.paypalCheckoutUrl}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="btn-secondary sm"
                  >
                    💳 Quốc tế PayPal / Card ($9.99)
                  </a>
                  <button
                    type="button"
                    className="btn-secondary sm"
                    onClick={() => setShowManualKey((v) => !v)}
                  >
                    🔑 Dán Mã Key KEY2 Thủ Công
                  </button>
                </div>
              </div>
            </div>

            {showManualKey && (
              <div className="inline-input-row" style={{ marginTop: 10 }}>
                <input
                  className="input-text"
                  placeholder="Dán mã KEY2.birken-rust-starter.LIFETIME..."
                  value={manualKey}
                  onChange={(e) => setManualKey(e.target.value)}
                />
                <button
                  type="button"
                  className="btn-primary rust-grad"
                  disabled={busy}
                  onClick={handleActivateManualKey}
                >
                  Kích Hoạt Key
                </button>
              </div>
            )}
          </div>
        )}

        {msg && <div className={`alert-banner ${msg.ok ? 'ok' : 'err'}`}>{msg.text}</div>}
      </div>
    </div>
  );
};
