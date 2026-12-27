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

## Menyimpan data di Supabase

Tempat tersimpan, perjalanan, biaya, foto, album, cerita, dan riwayat disimpan di Supabase, baik yang di-hosting sendiri maupun di supabase.com.

1. Buka SQL Editor di Supabase, tempel isi [`deploy/supabase.sql`](deploy/supabase.sql), lalu jalankan. Ini membuat enam tabel berawalan `marsneary_` dan bucket privat `marsneary-foto`.
2. Isi `.env` di server:

   | Nama | Isi |
   |---|---|
   | `SUPABASE_URL` | Alamat API Supabase tanpa `/rest/v1`, misalnya `https://supabase.domainmu.com`. Bila satu server, bisa `http://127.0.0.1:8000` |
   | `SUPABASE_SERVICE_ROLE_KEY` | Key `service_role`, bukan `anon` |

3. Jalankan ulang backend. Terminal harus menulis `Data pribadi: Supabase`, tanpa baris "belum bisa dibuka" sesudahnya.

Setiap kali `deploy/supabase.sql` berubah, jalankan lagi isinya di SQL Editor. Data yang sudah ada tidak berubah. Bila belum dijalankan, menu Album menampilkan "Tabel di Supabase belum lengkap", sedangkan menu lain tetap berjalan.

Foto di album menyatu bila nama lokasinya sama dan jaraknya paling jauh 1 km. Nama yang sama di kota lain tetap terpisah.

Key `service_role` melewati semua aturan akses Supabase, jadi hanya boleh ada di `.env` server. Browser tidak pernah menerimanya. RLS aktif tanpa kebijakan, sehingga key `anon` tidak bisa membaca tabelnya. Bila proyek Supabase yang sama punya kebijakan Storage yang berlaku untuk semua bucket, batasi dulu supaya tidak mencakup `marsneary-foto`.

Bila keduanya kosong, data disimpan di folder `pribadi` (bisa diubah dengan `DATA_DIR`). Data di folder itu tidak dipindahkan otomatis saat Supabase diaktifkan. Backup data mengikuti backup Supabase, termasuk file Storage-nya.

## Login dan hosting

Isi `NAMA_PENGGUNA` dan `KATA_SANDI` (minimal 12 karakter) untuk memakai login. Username yang kosong berarti `admin`. Tanpa itu, aplikasi hanya mau dibuka di komputer ini. Sesi berlaku 30 hari, dan mengganti username atau kata sandi mengeluarkan semua perangkat. Setelah 10 percobaan gagal, login ditutup sampai 15 menit.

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

3. Isi `NAMA_PENGGUNA`, `KATA_SANDI` (huruf dan angka saja, minimal 12), `ANTHROPIC_API_KEY`, dan `GEOAPIFY_API_KEY`. File ini hanya bisa dibaca root.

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
| `src/api.rs` | Semua alamat `/api` |
| `src/simpan.rs` | Data pribadi: pemeriksaan, foto, album, dan cerita yang dibagikan |
| `src/supabase.rs` | Menyimpan ke Supabase |
| `src/aktivitas.rs` | Langkah dan riwayat dalam bahasa sehari-hari |
| `src/cuaca.rs` | Ramalan hujan dari Open-Meteo |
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

- Cerita yang dibagikan bisa dibuka siapa pun yang punya tautannya, sampai pembagiannya dihentikan. Titik berangkat, penginapan, dan biaya tidak ikut.
- Untuk cuaca, koordinat yang dibulatkan sekitar 1 km dikirim ke Open-Meteo. Ramalannya tersedia sampai dua minggu ke depan.

## Kredit

Cuaca dari [Open-Meteo](https://open-meteo.com/), CC BY 4.0. Data peta © kontributor OpenStreetMap (ODbL). Powered by [Geoapify](https://www.geoapify.com/). Desain mengikuti [unslop](https://github.com/heydamir/unslop) oleh Damir Sokolovsky ([@heydamir](https://x.com/heydamir)), CC BY 4.0.
