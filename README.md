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

### Memasang di VPS dengan Cloudflare Tunnel

Butuh Docker dengan Compose, dan RAM sekitar 2 GB saat membangun (swap boleh). Ganti `trip.domainmu.com` dengan alamatmu.

1. Clone kedua repo bersebelahan. Nama foldernya harus `backend` dan `frontend`.

   ```bash
   mkdir -p ~/itenary-ai && cd ~/itenary-ai && git clone https://github.com/AmarMsd/itenary-system-be.git backend && git clone https://github.com/AmarMsd/itenary-system-fe.git frontend
   ```

2. Isi `KATA_SANDI`, `ANTHROPIC_API_KEY`, dan `GEOAPIFY_API_KEY`. File ini tidak pernah masuk git.

   ```bash
   cd ~/itenary-ai/backend && install -m 600 .env.example .env && nano .env
   ```

3. Bangun dan jalankan.

   ```bash
   docker compose up -d --build
   ```

4. Pastikan jawabannya `ok`.

   ```bash
   curl http://127.0.0.1:8787/api/sehat
   ```

5. Tambahkan alamatnya ke tunnel. Di dasbor Cloudflare, buka tunnel yang dipakai, tambahkan hostname `trip.domainmu.com` dengan layanan `HTTP` ke `localhost:8787`. Bila tunnel diatur lewat `config.yml`, tambahkan ini di atas aturan terakhir, jalankan `cloudflared tunnel route dns NAMA_TUNNEL trip.domainmu.com`, lalu mulai ulang cloudflared.

   ```yaml
   - hostname: trip.domainmu.com
     service: http://localhost:8787
   ```

Bila cloudflared sendiri berjalan di Docker, `localhost` menunjuk ke wadahnya. Sambungkan keduanya ke jaringan Docker yang sama dan pakai `http://itenary-ai:8080`.

Untuk memperbarui:

```bash
cd ~/itenary-ai && git -C backend pull && git -C frontend pull && cd backend && docker compose up -d --build
```

Log: `docker compose logs -f`. Jalankan satu instans saja, karena kuota dan batas percobaan login dihitung per server.

## Isi

| Lokasi | Fungsi |
|---|---|
| `data/tempat.json` | 28 tempat contoh. Tambah atau ubah tempat di sini, lalu jalankan ulang backend |
| `src/layanan.rs` | Menggabungkan Claude, Geoapify, dan data contoh |
| `src/claude.rs` | Claude membaca pertanyaan |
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
- Gambar peta diambil dari OpenStreetMap, jadi area yang dilihat terkirim ke sana. Bila Geoapify aktif, posisi GPS dikirim ke Geoapify untuk mencari tempat dan rute.

## Kredit

Data peta © kontributor OpenStreetMap (ODbL). Powered by [Geoapify](https://www.geoapify.com/). Desain mengikuti [unslop](https://github.com/heydamir/unslop) oleh Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), CC BY 4.0.
