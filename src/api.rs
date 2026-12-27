//! Semua alamat `/api`. Pesan galat ditulis untuk dibaca pengguna.
use crate::{
    aktivitas::{Catatan, Langkah, Pelapor, Status},
    data,
    kuota::Layanan,
    layanan::{Aplikasi, Galat, Kebutuhan, Permintaan, Pihak},
    masuk::{Masuk, Tolak},
    rencana::{Asal, Sisa},
    simpan::{self, Album, Gagal, Hasil, Perjalanan, RincianFoto, Setelan, Simpan, TempatSimpan},
};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{delete, get, post, put},
};
use chrono::{DateTime, FixedOffset, Timelike, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{convert::Infallible, sync::Arc, time::Instant};
use tokio::sync::mpsc;

pub struct Server {
    pub app: Aplikasi,
    pub simpan: Simpan,
}

type S = State<Arc<Server>>;

/// Kosong bila login tidak dipakai, yang hanya boleh di localhost.
pub type Penjaga = Option<Arc<Masuk>>;

pub fn galat(status: StatusCode, kode: &str, pesan: &str) -> Response {
    (status, Json(json!({ "kode": kode, "pesan": pesan }))).into_response()
}

fn tak_valid(pesan: &str) -> Response {
    galat(StatusCode::BAD_REQUEST, "tidak_valid", pesan)
}

fn tak_ada() -> Response {
    galat(StatusCode::NOT_FOUND, "tidak_ada", "Perjalanan ini tidak ditemukan. Mungkin sudah dihapus")
}

fn beres() -> Response {
    Json(json!({ "ok": true })).into_response()
}

fn jawab<T: IntoResponse>(s: &Server, hasil: Hasil<T>) -> Response {
    let masalah = match &hasil {
        Err(Gagal::Server(p)) => Some(p.as_str()),
        _ => None,
    };
    s.app.keadaan.catat(Pihak::Simpanan, masalah);
    match hasil {
        Ok(t) => t.into_response(),
        Err(Gagal::Isian(p)) => tak_valid(&p),
        Err(Gagal::Server(p)) => galat(StatusCode::BAD_GATEWAY, "penyimpanan", &p),
    }
}

/// Mengikuti jam HP selama masih zona Indonesia. Selain itu memakai WIB.
fn kini(zona: Option<i32>) -> DateTime<FixedOffset> {
    let zona = zona.filter(|z| [420, 480, 540].contains(z)).unwrap_or(420);
    Utc::now().with_timezone(&FixedOffset::east_opt(zona * 60).expect("zona sudah diperiksa"))
}

fn menit_kini(t: &DateTime<FixedOffset>) -> i32 {
    (t.hour() * 60 + t.minute()) as i32
}

#[derive(Clone, Copy, Deserialize)]
struct Lokasi {
    lat: f64,
    lng: f64,
}

impl Lokasi {
    fn titik(self) -> Option<(f64, f64)> {
        ((-90.0..=90.0).contains(&self.lat) && (-180.0..=180.0).contains(&self.lng)).then_some((self.lat, self.lng))
    }
}

#[derive(Deserialize)]
struct Isian {
    pertanyaan: String,
    lokasi: Option<Lokasi>,
    /// "HH:MM", kosong berarti sekarang.
    jam_mulai: Option<String>,
    #[serde(default)]
    tanpa_gps: bool,
    /// Selisih jam HP dari UTC dalam menit, untuk WIB, WITA, atau WIT.
    zona: Option<i32>,
    #[serde(default)]
    lewati: Vec<String>,
    hari: Option<u32>,
    penginapan: Option<simpan::TitikNama>,
    #[serde(default)]
    hindari_hujan: bool,
}

/// Mengalirkan langkah yang sedang dikerjakan, lalu hasil atau galatnya.
async fn cari(State(s): S, Json(p): Json<Isian>) -> Response {
    if p.pertanyaan.chars().count() > 500 {
        return tak_valid("Pertanyaan terlalu panjang, maksimal 500 karakter");
    }
    if p.lewati.len() > 100 {
        return tak_valid("Terlalu banyak tempat dilewati. Mulai pencarian baru");
    }
    let lokasi = match p.lokasi.map(Lokasi::titik) {
        Some(None) => return tak_valid("Koordinat tidak dikenali"),
        l => l.flatten(),
    };
    let penginapan = match p.penginapan {
        Some(t) if (Lokasi { lat: t.lat, lng: t.lng }).titik().is_none() || t.nama.chars().count() > 200 => {
            return tak_valid("Penginapan tidak dikenali");
        }
        t => t.map(|t| Asal { nama: t.nama, lat: t.lat, lng: t.lng, dari_gps: false }),
    };
    let jam_mulai = match p.jam_mulai.as_deref().filter(|j| !j.is_empty()) {
        None => None,
        Some(j) => match data::menit(j).filter(|m| *m < 1440) {
            Some(m) => Some(m),
            None => return tak_valid("Jam berangkat tidak dikenali"),
        },
    };
    let (kirim, terima) = mpsc::unbounded_channel::<Event>();
    let (kirim_langkah, mut terima_langkah) = mpsc::unbounded_channel::<Vec<Langkah>>();
    let teruskan = kirim.clone();
    let penerus = tokio::spawn(async move {
        while let Some(l) = terima_langkah.recv().await {
            let _ = teruskan.send(peristiwa("langkah", &json!(l)));
        }
    });
    tokio::spawn(async move {
        let sekarang = kini(p.zona);
        let pelapor = Pelapor::baru(kirim_langkah);
        let awal = Instant::now();
        let tersimpan = s.simpan.tempat().await.unwrap_or_else(|e| {
            pelapor.mulai("Membaca tempat tersimpanmu");
            pelapor.masalah(e.pesan());
            s.app.keadaan.catat(Pihak::Simpanan, Some(e.pesan()));
            vec![]
        });
        let permintaan = Permintaan {
            pertanyaan: &p.pertanyaan,
            lokasi,
            tanpa_gps: p.tanpa_gps,
            jam_mulai,
            lewati: p.lewati,
            kini: menit_kini(&sekarang),
            tanggal: sekarang.date_naive(),
            hari: p.hari,
            penginapan,
            hindari_hujan: p.hindari_hujan,
            tersimpan: &tersimpan,
            pelapor: &pelapor,
            asal_tetap: None,
            awalan: String::new(),
        };
        let hasil = s.app.cari(&permintaan).await;
        let langkah = pelapor.semua();
        drop(pelapor);
        let _ = penerus.await;
        let (peristiwa, ringkasan) = match &hasil {
            Ok(h) => {
                let n: usize = h.iter().map(|r| r.perhentian.len() + r.tanpa_titik.len()).sum();
                let ringkasan = match (n, h.len()) {
                    (0, _) => "Tidak ada tempat yang cocok dan masih buka".to_string(),
                    (n, 1) if h[0].pilihan => format!("{n} pilihan ditemukan"),
                    (n, 1) => format!("Rute dengan {n} perhentian"),
                    (n, hari) => format!("Rute {hari} hari dengan {n} perhentian"),
                };
                (peristiwa("hasil", &json!({ "hari": h })), ringkasan)
            }
            Err(e) => (peristiwa("galat", &json!({ "kode": e.kode, "pesan": e.pesan })), e.pesan.clone()),
        };
        // Lokasi yang belum diketahui bukan kegagalan. Aplikasi meminta GPS lalu mencoba lagi.
        if !matches!(&hasil, Err(e) if e.kode == "butuh_lokasi") {
            let judul = match p.pertanyaan.trim() {
                "" => "Mencari rute dari posisimu".to_string(),
                t => format!("Mencari \"{t}\""),
            };
            catat(&s, &sekarang, judul, ringkasan, hasil.is_ok(), awal, langkah);
        }
        let _ = kirim.send(peristiwa);
    });
    let aliran = futures_util::stream::unfold(terima, |mut t| async move { t.recv().await.map(|e| (Ok::<_, Infallible>(e), t)) });
    // Tanda hidup tiap 10 detik, supaya Cloudflare tidak memutus pencarian yang lama.
    Sse::new(aliran).keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(10))).into_response()
}

fn peristiwa(nama: &str, isi: &Value) -> Event {
    Event::default().event(nama).data(isi.to_string())
}

fn catat(s: &Arc<Server>, waktu: &DateTime<FixedOffset>, judul: String, ringkasan: String, sukses: bool, awal: Instant, langkah: Vec<Langkah>) {
    let status = match (sukses, langkah.iter().any(|l| l.masalah)) {
        (false, _) => Status::Gagal,
        (true, true) => Status::Sebagian,
        (true, false) => Status::Berhasil,
    };
    let c = Catatan {
        waktu: waktu.format("%Y-%m-%d %H.%M").to_string(),
        judul,
        ringkasan,
        status,
        detik: awal.elapsed().as_secs(),
        langkah,
    };
    // Mencatat tidak boleh memperlambat jawaban.
    let s = s.clone();
    tokio::spawn(async move {
        if let Err(e) = s.simpan.catat(c).await {
            s.app.keadaan.catat(Pihak::Simpanan, Some(e.pesan()));
        }
    });
}

fn permintaan_singkat<'a>(lokasi: Option<(f64, f64)>, sekarang: &DateTime<FixedOffset>, pelapor: &'a Pelapor) -> Permintaan<'a> {
    Permintaan {
        pertanyaan: "",
        lokasi,
        tanpa_gps: false,
        jam_mulai: None,
        lewati: vec![],
        kini: menit_kini(sekarang),
        tanggal: sekarang.date_naive(),
        hari: None,
        penginapan: None,
        hindari_hujan: false,
        tersimpan: &[],
        pelapor,
        asal_tetap: None,
        awalan: String::new(),
    }
}

fn jawab_galat(e: Galat) -> Response {
    let status = if e.kode == "peta" { StatusCode::BAD_GATEWAY } else { StatusCode::UNPROCESSABLE_ENTITY };
    galat(status, e.kode, &e.pesan)
}

#[derive(Deserialize)]
struct IsianKebutuhan {
    jenis: Kebutuhan,
    lokasi: Lokasi,
    zona: Option<i32>,
}

async fn kebutuhan(State(s): S, Json(p): Json<IsianKebutuhan>) -> Response {
    let Some(t) = p.lokasi.titik() else { return tak_valid("Koordinat tidak dikenali") };
    let (sekarang, awal, pelapor) = (kini(p.zona), Instant::now(), Pelapor::default());
    let hasil = s.app.kebutuhan(p.jenis, &permintaan_singkat(Some(t), &sekarang, &pelapor)).await;
    let ringkasan = hasil.as_ref().map_or_else(|e| e.pesan.clone(), |r| format!("{} ditemukan", r.perhentian.len()));
    catat(&s, &sekarang, format!("Mencari {} terdekat", p.jenis.dalam_kalimat()), ringkasan, hasil.is_ok(), awal, pelapor.semua());
    hasil.map_or_else(jawab_galat, |r| Json(r).into_response())
}

#[derive(Deserialize)]
struct IsianUlang {
    dari: Lokasi,
    sisa: Vec<Sisa>,
    pulang: Option<Lokasi>,
    /// Menit dari sekarang sampai berangkat, misalnya karena masih berkunjung.
    #[serde(default)]
    tunda: i32,
    zona: Option<i32>,
}

async fn susun_ulang(State(s): S, Json(p): Json<IsianUlang>) -> Response {
    let sah = p.sisa.len() <= 20
        && (0..=1440).contains(&p.tunda)
        && p.sisa.iter().all(|x| Lokasi { lat: x.lat, lng: x.lng }.titik().is_some() && (0..=1440).contains(&x.durasi));
    let (Some(dari), true) = (p.dari.titik(), sah) else { return tak_valid("Data perjalanan tidak dikenali") };
    let (sekarang, awal, pelapor) = (kini(p.zona), Instant::now(), Pelapor::default());
    let permintaan = permintaan_singkat(Some(dari), &sekarang, &pelapor);
    let hasil = s.app.susun_ulang(dari, permintaan.kini + p.tunda, &p.sisa, p.pulang.and_then(Lokasi::titik), &permintaan).await;
    if !p.sisa.is_empty() {
        catat(&s, &sekarang, "Menyusun ulang sisa perjalanan".into(), format!("{} perhentian dihitung ulang", p.sisa.len()), true, awal, vec![]);
    }
    Json(hasil).into_response()
}

async fn daftar_tempat(State(s): S) -> Json<Vec<data::Tempat>> {
    Json(s.app.contoh.clone())
}

async fn konfigurasi(State(s): S, Extension(wajib): Extension<Penjaga>) -> Json<Value> {
    Json(json!({ "claude": s.app.claude.is_some(), "geoapify": s.app.geoapify.is_some(), "login": wajib.is_some() }))
}

async fn simpanan(State(s): S) -> Response {
    jawab(&s, s.simpan.semua().await.map(Json))
}

async fn simpan_tempat(State(s): S, Json(t): Json<TempatSimpan>) -> Response {
    jawab(&s, s.simpan.simpan_tempat(t).await.map(|_| beres()))
}

#[derive(Deserialize)]
struct IdTempat {
    id: String,
}

async fn hapus_tempat(State(s): S, Json(t): Json<IdTempat>) -> Response {
    jawab(&s, s.simpan.hapus_tempat(&t.id).await.map(|_| beres()))
}

async fn atur(State(s): S, Json(t): Json<Setelan>) -> Response {
    jawab(&s, s.simpan.atur(t).await.map(|_| beres()))
}

async fn tambah_perjalanan(State(s): S, Json(p): Json<Perjalanan>) -> Response {
    jawab(&s, s.simpan.tambah_perjalanan(p).await.map(Json))
}

async fn ganti_perjalanan(State(s): S, Path(id): Path<String>, Json(p): Json<Perjalanan>) -> Response {
    jawab(&s, s.simpan.ganti_perjalanan(&id, p).await.map(|p| p.map_or_else(tak_ada, |p| Json(p).into_response())))
}

async fn hapus_perjalanan(State(s): S, Path(id): Path<String>) -> Response {
    jawab(&s, s.simpan.hapus_perjalanan(&id).await.map(|_| beres()))
}

async fn bagikan(State(s): S, Path(id): Path<String>) -> Response {
    jawab(&s, s.simpan.atur_bagikan(&id, true).await.map(|k| k.map_or_else(tak_ada, |k| Json(json!({ "bagikan": k })).into_response())))
}

async fn batal_bagikan(State(s): S, Path(id): Path<String>) -> Response {
    jawab(&s, s.simpan.atur_bagikan(&id, false).await.map(|k| k.map_or_else(tak_ada, |_| beres())))
}

async fn tambah_foto(State(s): S, Path(id): Path<String>, isi: Bytes) -> Response {
    jawab(&s, s.simpan.tambah_foto(&id, isi.to_vec()).await.map(|f| f.map_or_else(tak_ada, |f| Json(json!({ "id": f })).into_response())))
}

async fn hapus_foto(State(s): S, Path((id, foto)): Path<(String, String)>) -> Response {
    jawab(&s, s.simpan.hapus_foto(&id, &foto).await.map(|_| beres()))
}

async fn album(State(s): S) -> Response {
    jawab(&s, s.simpan.album().await.map(Json))
}

fn album_atau_hilang(a: Option<Album>) -> Response {
    a.map_or_else(|| galat(StatusCode::NOT_FOUND, "tidak_ada", "Foto atau lokasi ini sudah tidak ada. Muat ulang album"), |a| Json(a).into_response())
}

/// Badannya foto. Tempat dan tanggalnya ada di header, supaya tidak tercatat di alamat.
async fn tambah_album(State(s): S, kepala: HeaderMap, isi: Bytes) -> Response {
    let rincian = kepala.get("x-rincian").and_then(|v| v.to_str().ok()).and_then(|v| serde_json::from_str::<RincianFoto>(v).ok());
    let Some(r) = rincian else { return tak_valid("Lokasi atau tanggal foto tidak dikenali") };
    jawab(&s, s.simpan.tambah_album(isi.to_vec(), r).await.map(Json))
}

async fn pindah_album(State(s): S, Path(id): Path<String>, Json(r): Json<RincianFoto>) -> Response {
    jawab(&s, s.simpan.pindah_album(&id, r).await.map(album_atau_hilang))
}

async fn hapus_album(State(s): S, Path(id): Path<String>) -> Response {
    jawab(&s, s.simpan.hapus_album(&id).await.map(Json))
}

#[derive(Deserialize)]
struct NamaLokasi {
    nama: String,
}

async fn ganti_lokasi(State(s): S, Path(id): Path<String>, Json(n): Json<NamaLokasi>) -> Response {
    jawab(&s, s.simpan.ganti_lokasi(&id, &n.nama).await.map(album_atau_hilang))
}

async fn nama_lokasi(State(s): S, Json(l): Json<Lokasi>) -> Response {
    let Some(t) = l.titik() else { return tak_valid("Koordinat tidak dikenali") };
    let (sekarang, pelapor) = (kini(None), Pelapor::default());
    let nama = s.app.nama_lokasi(t, &permintaan_singkat(Some(t), &sekarang, &pelapor)).await;
    Json(json!({ "nama": nama })).into_response()
}

fn kirim_foto(s: &Server, hasil: Hasil<Option<Vec<u8>>>) -> Response {
    let kirim = |b: Option<Vec<u8>>| {
        b.map_or_else(
            || galat(StatusCode::NOT_FOUND, "tidak_ada", "Foto tidak ditemukan"),
            |b| ([(header::CONTENT_TYPE, "image/jpeg")], b).into_response(),
        )
    };
    jawab(s, hasil.map(kirim))
}

async fn foto(State(s): S, Path(id): Path<String>) -> Response {
    kirim_foto(&s, s.simpan.foto(&id).await)
}

/// Pengunjung cerita tidak perlu tahu cara penyimpanannya diatur.
fn untuk_umum<T>(hasil: Hasil<T>) -> Hasil<T> {
    hasil.map_err(|_| Gagal::Server("Cerita ini belum bisa dibuka. Coba lagi sebentar lagi".into()))
}

async fn cerita(State(s): S, Path(kode): Path<String>) -> Response {
    let pesan = "Cerita ini tidak ada atau sudah tidak dibagikan";
    let kirim = |c: Option<simpan::Cerita>| c.map_or_else(|| galat(StatusCode::NOT_FOUND, "tidak_ada", pesan), |c| Json(c).into_response());
    jawab(&s, untuk_umum(s.simpan.cerita(&kode).await).map(kirim))
}

async fn foto_cerita(State(s): S, Path((kode, foto)): Path<(String, String)>) -> Response {
    kirim_foto(&s, untuk_umum(s.simpan.foto_cerita(&kode, &foto).await))
}

/// Keadaan layanan, jatah hari ini, dan riwayat dalam bahasa sehari-hari.
async fn aktivitas(State(s): S) -> Json<Value> {
    let riwayat = s.simpan.riwayat().await;
    s.app.keadaan.catat(Pihak::Simpanan, riwayat.as_ref().err().map(Gagal::pesan));
    let hari_ini = kini(None).date_naive().to_string();
    let layanan = |pihak, aktif: bool, nama: &str, guna: &str, tanpa: &str| {
        let galat = s.app.keadaan.galat(pihak);
        let (keadaan, pesan) = match (aktif, galat) {
            (false, _) => ("mati", tanpa.to_string()),
            (true, Some(g)) => ("gangguan", g),
            (true, None) => ("normal", guna.to_string()),
        };
        json!({ "nama": nama, "keadaan": keadaan, "pesan": pesan })
    };
    let jatah = |l, nama: &str, guna: &str| {
        let (terpakai, batas) = s.app.kuota.lihat(l, &hari_ini);
        json!({ "nama": nama, "terpakai": terpakai, "batas": batas, "guna": guna })
    };
    Json(json!({
        "layanan": [
            layanan(Pihak::Claude, s.app.claude.is_some(), "Asisten pintar", "Memahami pertanyaan dan mencari tempat viral", "Belum diaktifkan. Pertanyaan dibaca dari kata kuncinya"),
            layanan(Pihak::Peta, s.app.geoapify.is_some(), "Peta dan rute", "Mencari tempat dan menghitung waktu di jalan", "Belum diaktifkan. Hanya tersedia data contoh Jogja"),
            layanan(Pihak::Cuaca, true, "Cuaca", "Memeriksa hujan di tiap perhentian", ""),
            layanan(Pihak::Simpanan, true, "Penyimpanan", "Menyimpan tempat, perjalanan, foto, dan riwayatmu", ""),
        ],
        "jatah": [
            jatah(Layanan::Claude, "Asisten pintar", "1 untuk pertanyaan biasa, 6 untuk pertanyaan viral"),
            jatah(Layanan::Geoapify, "Peta dan rute", "Sekitar 5 sampai 25 untuk satu pencarian"),
        ],
        "riwayat": riwayat.unwrap_or_default(),
    }))
}

async fn kosongkan_aktivitas(State(s): S) -> Response {
    jawab(&s, s.simpan.kosongkan_riwayat().await.map(|_| beres()))
}

#[derive(Deserialize)]
struct IsianMasuk {
    nama: String,
    sandi: String,
}

async fn masuk(State(s): S, Extension(penjaga): Extension<Penjaga>, Json(p): Json<IsianMasuk>) -> Response {
    let Some(m) = penjaga else { return StatusCode::NO_CONTENT.into_response() };
    let salah = || galat(StatusCode::UNAUTHORIZED, "sandi_salah", "Username atau kata sandi salah");
    if p.sandi.len() > 1000 || p.nama.len() > 200 {
        return salah();
    }
    let awal = Instant::now();
    let hasil = tokio::task::spawn_blocking(move || m.coba(&p.nama, &p.sandi)).await;
    // Yang ditolak karena terlalu sering tidak dicatat, supaya tidak memenuhi riwayat.
    let tulis = |judul: &str, ringkasan: &str, ok| catat(&s, &kini(None), judul.into(), ringkasan.into(), ok, awal, vec![]);
    match hasil {
        Ok(Ok(cookie)) => {
            tulis("Masuk ke aplikasi", "Berhasil masuk", true);
            ([(header::SET_COOKIE, cookie)], Json(json!({ "ok": true }))).into_response()
        }
        Ok(Err(Tolak::Salah)) => {
            tulis("Percobaan masuk ditolak", "Username atau kata sandi salah. Bila ini bukan kamu, pastikan kata sandimu kuat", false);
            salah()
        }
        Ok(Err(Tolak::TerlaluSering)) => {
            galat(StatusCode::TOO_MANY_REQUESTS, "terlalu_sering", "Terlalu banyak percobaan. Coba lagi 15 menit lagi")
        }
        Err(_) => galat(StatusCode::INTERNAL_SERVER_ERROR, "server", "Tidak bisa memeriksa kata sandi"),
    }
}

async fn keluar(Extension(penjaga): Extension<Penjaga>) -> Response {
    match penjaga {
        Some(m) => ([(header::SET_COOKIE, m.keluar())], beres()).into_response(),
        None => beres(),
    }
}

/// Yang di bawah `wajib` hanya untuk pengguna yang sudah masuk.
pub fn wajib() -> Router<Arc<Server>> {
    Router::new()
        .route("/api/konfigurasi", get(konfigurasi))
        .route("/api/tempat", get(daftar_tempat))
        .route("/api/cari", post(cari))
        .route("/api/kebutuhan", post(kebutuhan))
        .route("/api/susun-ulang", post(susun_ulang))
        .route("/api/simpanan", get(simpanan))
        .route("/api/simpanan/tempat", put(simpan_tempat))
        .route("/api/simpanan/tempat/hapus", post(hapus_tempat))
        .route("/api/setelan", put(atur))
        .route("/api/perjalanan", post(tambah_perjalanan))
        .route("/api/perjalanan/{id}", put(ganti_perjalanan).delete(hapus_perjalanan))
        .route("/api/perjalanan/{id}/bagikan", post(bagikan).delete(batal_bagikan))
        .route("/api/perjalanan/{id}/foto", post(tambah_foto).layer(DefaultBodyLimit::max(simpan::MAKS_UKURAN_FOTO + 1024)))
        .route("/api/perjalanan/{id}/foto/{foto}", delete(hapus_foto))
        .route("/api/foto/{id}", get(foto))
        .route("/api/album", get(album).post(tambah_album).layer(DefaultBodyLimit::max(simpan::MAKS_UKURAN_FOTO + 1024)))
        .route("/api/album/{id}", put(pindah_album).delete(hapus_album))
        .route("/api/lokasi/{id}", put(ganti_lokasi))
        .route("/api/nama-lokasi", post(nama_lokasi))
        .route("/api/aktivitas", get(aktivitas).delete(kosongkan_aktivitas))
}

pub fn bebas() -> Router<Arc<Server>> {
    Router::new()
        .route("/api/masuk", post(masuk))
        .route("/api/keluar", post(keluar))
        .route("/api/sehat", get(|| async { "ok" }))
        .route("/api/cerita/{kode}", get(cerita))
        .route("/api/cerita/{kode}/foto/{foto}", get(foto_cerita))
}
