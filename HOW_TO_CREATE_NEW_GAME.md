# 🛠️ Hướng Dẫn Tạo Game Thương Mại Mới Từ `BIRKEN-RUST-ENGINE-V2` Trong 5 Phút

Khung `BIRKEN-RUST-ENGINE-V2` được thiết kế tách biệt 100% giữa **Phần Nhân Hạ Tầng Rust** (`src-tauri/`) và **Phần Luật Chơi / Đồ Họa Sân Khấu 3D** (`src/game/`). Khi làm bất kỳ game TikTok LIVE mới nào, chỉ cần thực hiện đúng **4 bước** sau:

---

## Bước 1: Nhân bản thư mục mẫu

Sao chép thư mục `D:\ANTIGRAVITY PROJECT\BIRKEN-RUST-ENGINE-V2` sang thư mục dự án game mới (ví dụ: `D:\ANTIGRAVITY PROJECT\LIVE-DAU-TRUONG-MOI`).

---

## Bước 2: Đổi thông tin định danh game tại 1 file duy nhất `engine.config.json`

Mở `engine.config.json` ở thư mục gốc và cập nhật:

```json
{
  "appCode": "dau-truong-moi",
  "appName": "Đấu Trường Mới 3D Pro",
  "shortTitle": "Đấu Trường Mới 3D",
  "version": "1.0.0",
  "securityVersion": "1.0.0-rust-v72",
  "hwidPrefix": "DTM3",
  "defaultPort": 4060,
  "edition": "PRO_99K",
  "priceVnd": 99000,
  "priceFormatted": "99.000đ",
  "combo10PriceVnd": 680000,
  "vipAllPriceVnd": 999000,
  "priceUsd": "9.99",
  "vieneuDaemonPort": 18480,
  "vieneuReleaseVersion": "v0.2.6"
}
```

> **Lưu ý bảo mật:** File `engine.config.json` được nhúng cứng vào mã máy `.exe` lúc biên dịch thông qua `include_str!("../../engine.config.json")` trong `src-tauri/src/config.rs`, nên người dùng cuối không thể sửa tay `edition` hay `appCode` trên ổ đĩa!
> - Muốn xuất bản **Thương mại 99K**: đặt `"edition": "PRO_99K"`
> - Muốn xuất bản **Quốc tế $9.99**: đặt `"edition": "GLOBAL_USD999"`
> - Muốn xuất bản **Cộng đồng Miễn phí 0đ**: đặt `"edition": "FREE_0D"`

Đồng bộ thêm `productName`, `version`, `identifier` trong `src-tauri/tauri.conf.json` để khớp tên cửa sổ cài đặt Windows.

---

## Bước 3: Thay thế sân khấu 3D trong `src/game/`

Mở `src/game/StarterStage3D.tsx` (hoặc tạo component game mới của bạn trong `src/game/`) nhận trực tiếp luồng sự kiện thời gian thực đã chuẩn hóa từ nhân Rust:

- `lastChat`: `{ id, userId, nickname, avatar, comment, ts }` (Avatar đã tự động đi qua bộ đệm bất tử `/api/avatar-proxy`)
- `lastGift`: `{ id, userId, nickname, avatar, giftId, giftName, giftIcon, unitCoins, repeatCount, totalCoins, ts }` (Đã tự động khử trùng lặp combo streak!)
- `lastSocial`: `{ userId, nickname, avatar, kind: 'follow' | 'share' | 'like', likeCount, totalLikes, ts }`
- Gọi lời thoại MC bất kỳ lúc nào qua `soundEngine.speak("Câu thoại tiếng Việt...", priority)` — nhân Rust tự động đọc bằng **Giọng Chủ Kênh Nhân Bản 48 kHz (`VieNeu-TTS-Rust`)** hoặc giọng **Edge Neural 0ms** đã chọn!

---

## Bước 4: Biên dịch & Kiểm thử

```powershell
npm run test:rust
npm run build:exe
```

Toàn bộ tính năng **Kết nối TikTok chống 429, Khay hệ thống System Tray, Tiết kiệm 0% GPU khi mở OBS `http://lvh.me:<PORT>/?view=stage`, Bản quyền Ed25519 KEY2 + LEASE2, VietQR SePay 3 giây và Phòng thu Nhân bản giọng 5 giây** sẽ hoạt động hoàn chỉnh ngay lập tức mà không cần viết lại dù chỉ 1 dòng code hạ tầng!
