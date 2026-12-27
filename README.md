# itenary-ai, backend

Server Rust. Tampilannya ada di [itenary-system-fe](https://github.com/AmarMsd/itenary-system-fe), di-clone di sebelah folder ini dengan nama `frontend`.

Memberi tahu ke mana dulu dari posisimu sekarang di Indonesia, lengkap dengan urutan perjalanan dan tempat makan.
Tanpa API key, aplikasi memakai data contoh Jogja dan kata kunci.

## Menjalankan

Butuh Node 20.19+ dan Rust 1.94.1+.

```bash
cd frontend && npm install && npm run build
```

```bash
cd backend && cargo run
```

Buka <http://localhost:8787>. Saat mengubah tampilan, jalankan juga `npm run dev` di `frontend` dan buka alamat yang muncul.

Tes: `cd backend && cargo test`

## Mengisi API key

Salin `.env.example` ke `.env` dan isi, lalu jalankan ulang backend. Terminal akan menulis layanan mana yang aktif. Keduanya bisa diaktifkan terpisah.

| Nama | Dari mana | Biaya |
|---|---|---|
| `ANTHROPIC_API_KEY` | [Claude Console](https://platform.claude.com) | Bayar sesuai pemakaian |
| `GEOAPIFY_API_KEY` | [Geoapify](https://myprojects.geoapify.com) | Gratis 3.000 kredit per hari, tanpa kartu kredit |

Batas harian diatur di `.env` dan dihitung di `.kuota.json`. Satu pertanyaan memakai sekitar 5 sampai 25 kredit Geoapify. Hasilnya disimpan selama backend berjalan, jadi pertanyaan serupa dan tombol Lewati memakai lebih sedikit kredit.

## Login dan hosting

Isi `KATA_SANDI` (minimal 12 karakter) untuk memakai login. Tanpa itu, aplikasi hanya mau dibuka di komputer ini. Sesi berlaku 30 hari, dan mengganti kata sandi mengeluarkan semua perangkat. Setelah 10 percobaan gagal, login ditutup sampai 15 menit.

### Memasang di VPS dengan systemd dan Cloudflare Tunnel

Butuh Node 20.19+, Rust 1.94.1+, dan alat bangun C (`sudo apt install build-essential cmake pkg-config curl`). Ganti `trip.domainmu.com` dengan alamatmu.

1. Clone kedua repo bersebelahan. Nama foldernya harus `backend` dan `frontend`.

   ```bash
   mkdir -p ~/itenary-ai && cd ~/itenary-ai && git clone https://github.com/AmarMsd/itenary-system-be.git backend && git clone https://github.com/AmarMsd/itenary-system-fe.git frontend
   ```

2. Jalankan skrip pemasangan. Yang pertama hanya membuat `/etc/itenary-ai.env`, lalu berhenti.

   ```bash
   ~/itenary-ai/backend/deploy/pasang.sh
   ```

3. Isi `KATA_SANDI` (huruf dan angka saja, minimal 12), `ANTHROPIC_API_KEY`, dan `GEOAPIFY_API_KEY`. File ini hanya bisa dibaca root.

   ```bash
   sudo nano /etc/itenary-ai.env
   ```

4. Jalankan lagi skripnya untuk membangun dan menyalakan layanan.

   ```bash
   ~/itenary-ai/backend/deploy/pasang.sh
   ```

5. Tambahkan alamatnya ke tunnel. Di dasbor Cloudflare, buka tunnel yang dipakai, tambahkan hostname `trip.domainmu.com` dengan layanan `HTTP` ke `localhost:8787`. Bila tunnel diatur lewat `config.yml`, tambahkan ini di atas aturan terakhir, jalankan `cloudflared tunnel route dns NAMA_TUNNEL trip.domainmu.com`, lalu mulai ulang cloudflared.

   ```yaml
   - hostname: trip.domainmu.com
     service: http://localhost:8787
   ```

Untuk memperbarui:

```bash
cd ~/itenary-ai && git -C backend pull && git -C frontend pull && backend/deploy/pasang.sh
```

Log: `journalctl -u itenary-ai -f`. Setelah mengubah `/etc/itenary-ai.env`: `sudo systemctl restart itenary-ai`. Jalankan satu instans saja, karena kuota dan batas percobaan login dihitung per server.

Bila memasang di balik proxy dengan cara lain, isi `PUBLIK=1` supaya login tetap wajib.

### Alternatif: Docker

Isi `.env` seperti `.env.example`, lalu jalankan `docker compose up -d --build` di folder `backend`. Alamat dan pengaturan tunnel-nya sama. Bila cloudflared sendiri berjalan di Docker, sambungkan keduanya ke jaringan Docker yang sama dan pakai `http://itenary-ai:8080`.

## Isi

| Lokasi | Fungsi |
|---|---|
| `data/tempat.json` | 28 tempat contoh. Tambah atau ubah tempat di sini, lalu jalankan ulang backend |
| `src/layanan.rs` | Menggabungkan Claude, Geoapify, dan data contoh |
| `src/claude.rs` | Claude membaca pertanyaan dan mencari tempat viral di web |
| `src/geoapify.rs` | Pencarian tempat, titik dari nama, dan rute |
| `src/jam.rs` | Membaca jam buka format OpenStreetMap |
| `src/masuk.rs` | Login dan sesi |
| `src/kuota.rs` | Batas pemakaian harian |
| `src/tanya.rs` | Cadangan Claude: kata kunci |
| `src/geo.rs` | Cadangan rute: perkiraan jarak dan waktu |
| `src/rencana.rs` | Memilih dan mengurutkan perhentian |

## Batas versi ini

- Urutan perhentian disusun oleh aturan di `rencana.rs`, mengikuti urutan yang disebut pengguna bila memungkinkan. Bila rute asli membuat sebuah tempat keburu tutup, rencana disusun ulang sampai dua kali. Claude hanya membaca pertanyaan dan tidak menerima data tempat maupun koordinat GPS.
- Navigasi dibuka lewat tautan Google Maps, yang gratis dan tanpa API key.
- Geoapify tidak punya rating, dan banyak tempat tidak punya jam buka. Di sekitar Jogja, 28 tempat contoh ikut dipakai untuk melengkapinya.
- Waktu tempuh memakai perkiraan lalu lintas, bukan kemacetan saat ini. Tanpa Geoapify, jarak dihitung dari garis lurus x 1,35.
- Jam mengikuti HP bila zonanya WIB, WITA, atau WIT. Selain itu memakai WIB.
- Di luar Jogja, semua tempat berasal dari Geoapify, jadi lebih banyak yang jam bukanya tidak diketahui.
- `sumber_jam` dan `sumber_titik` bernilai `osm` (OpenStreetMap) atau `perkiraan`. Periksa yang perkiraan sebelum berangkat.
- GPS hanya berfungsi di `localhost` atau HTTPS.
- Gambar peta diambil dari OpenStreetMap, jadi area yang dilihat terkirim ke sana. Bila Geoapify aktif, posisi GPS dikirim ke Geoapify untuk mencari tempat dan rute. Untuk pertanyaan viral, nama kecamatan dan kota dikirim ke Claude, tetapi koordinatnya tidak.

## Kredit

Data peta © kontributor OpenStreetMap (ODbL). Powered by [Geoapify](https://www.geoapify.com/). Desain mengikuti [unslop](https://github.com/heydamir/unslop) oleh Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), CC BY 4.0.
