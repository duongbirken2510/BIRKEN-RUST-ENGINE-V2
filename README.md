# 🦀 BIRKEN-RUST-ENGINE-V2 (`Tauri v2 + Rust Axum + VieNeu-TTS-Rust 48kHz + Three.js 60FPS`)

Bộ khung **Next-Gen Commercial TikTok LIVE Game Engine V2** chuẩn thương mại cho hệ sinh thái game tương tác Birken (`99K VND` / `$9.99 USD` / `FREE 0đ`), thay thế hoàn toàn bộ đóng gói Node.js (`runtime/node.exe` ~46 MB + C# Wrapper + Bytenode `.jsc`) bằng **1 file thực thi mã máy Rust LLVM nguyên bản (`~8 MB`)**.

---

## ✨ 5 Đột Phá Cốt Lõi Của Kiến Trúc Rust V2

1. **Bộ Cài Siêu Nhẹ `~8 MB` & Chống Dịch Ngược Cấp Mã Máy LLVM**:
   - Toàn bộ máy chủ `Axum`, bộ giải mã `Protobuf v3` TikTok Webcast, xác thực chữ ký số `Ed25519 KEY2 + LEASE2` và gói giao diện `dist/` (`rust-embed`) được biên dịch thẳng thành mã máy gốc (`opt-level = "s"`, `lto = true`, `strip = true`).
   - Không còn `node.exe`, không còn `node_modules`, không còn lỗi lệch phiên bản V8 hay lộ mã nguồn JS trên ổ cứng.
2. **Hệ Thống Giọng Đọc AI Kép: Tức Thì `0 MB` + `VieNeu-TTS-Rust 48 kHz` & Nhân Bản Giọng Chủ Kênh 5 Giây**:
   - **Tầng 1 (Chạy ngay khi vừa cài):** Rust gọi trực tiếp `Edge Neural TTS (Hoài My / Nam Minh)` $\leftrightarrow$ `Google TTS` dự phòng chéo + lưu đệm vĩnh viễn trên ổ SSD (`0ms`).
   - **Tầng 2 (1 Chạm Offline `48 kHz` dùng chung 30+ game):** Tự tải & kiểm định `SHA-256` gói `vuisme/VieNeu-TTS-Rust v0.2.6` + model `Q8 48kHz` vào `%LOCALAPPDATA%\BirkenShared\VieNeu-Rust` (khóa cứng `--threads 2` để OBS/TikTok LIVE Studio luôn giữ $\ge 80\%$ CPU).
   - **Nhân bản giọng thật 5 giây (Zero-FFmpeg):** Thu âm 5 giây trực tiếp trên Bàn điều khiển (bộ mã hóa `48 kHz 16-bit PCM RIFF WAV` chạy ngay trong trình duyệt, không bắt máy khách cài `ffmpeg`) để AI MC dẫn sóng bằng chính giọng thật của streamer!
3. **Chuẩn Kết Nối TikTok LIVE Chống Lỗi 429 Ba Tầng (`tiktok_webcast.rs`)**:
   - Tầng 1: Tiền kiểm trực tiếp `api-live/user/room/` 28 tham số lấy `roomId` (từ chối ngay kênh chưa LIVE với **0 lượt** tiêu hao hạn mức EulerStream).
   - Tầng 2: Khóa nhịp bấm 4 giây + WebSocket nhị phân `tokio-tungstenite` (`im_enter_room`, `10s hb`, `ack`, giải nén `flate2` gzip, chống nhân đôi quà combo streak và trích xuất đa trường User ID chống gộp nhầm khán giả).
   - Tầng 3: Kho lưu trữ dùng chung `BirkenShared/euler-sign-key.json` và `BirkenShared/recent-tiktok-channels.json`.
4. **Chuẩn Bảo Mật Bản Quyền Vòng 7.2 (`license_v2.rs`)**:
   - Đọc trực tiếp Win32 Registry (`MachineGuid` + `HwProfileGuid`) qua `winreg` ngay trong RAM (0 cửa sổ đen `cmd.exe`, tự xóa mọi file `hw_machine_guid.txt` cũ, tương thích 100% mã HWID với hệ thống game Birken hiện có).
   - Khóa công khai `Ed25519` 44-byte XOR-masked + kiểm định `SHA-256` + tự kiểm thử 3 chiều (Positive / Bit-Flip / Decoy) + đồng hồ đơn điệu `std::time::Instant` chống quay lùi giờ.
   - Hỗ trợ đủ 3 chế độ cấu hình trong `engine.config.json`: `PRO_99K` (`12h TRIAL12H` + 3 gói VietQR SePay `99K / 680K / 999K` + mã CTV `-20K`), `GLOBAL_USD999` (`$9.99` PayPal), và `FREE_0D` (Cộng đồng 0đ).
5. **Tauri v2 Native Desktop Shell + Khay Hệ Thống Bảo Vệ Sóng LIVE + `0% GPU` Eco Saver**:
   - Tự gắn cờ `--disable-features=CalculateNativeWinOcclusion` chống đóng băng WebView2 khi ẩn cửa sổ.
   - Bấm nút `X` khi đang phát LIVE hoặc khi OBS đang mở sân khấu `http://lvh.me:4050/?view=stage` sẽ tự thu gọn xuống **System Tray** thay vì sập luồng phát sóng.

---

## 🚀 Lệnh Phát Triển & Đóng Gói Nhanh

```powershell
# 1. Cài đặt thư viện giao diện (chỉ chạy lần đầu)
npm install

# 2. Chạy bộ kiểm thử mật mã Ed25519 V2, Protobuf v3 & bộ kiểm định WAV 48kHz
npm run test:rust

# 3. Đóng gói trọn bộ giao diện + biên dịch file .EXE mã máy Rust Release
npm run build:exe
```

File thực thi đầu ra nằm tại:
- `src-tauri/target/release/birken-rust-engine-v2.exe`

Xem hướng dẫn nhân bản sang game thương mại mới trong 5 phút tại: [`HOW_TO_CREATE_NEW_GAME.md`](./HOW_TO_CREATE_NEW_GAME.md).
