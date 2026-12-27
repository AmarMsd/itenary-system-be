mod claude;
mod data;
mod geo;
mod geoapify;
mod jam;
mod kuota;
mod layanan;
mod masuk;
mod rencana;
mod tanya;
#[cfg(test)]
mod uji;

use axum::{
    Extension, Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::{FixedOffset, Timelike, Utc};
use layanan::{Aplikasi, Permintaan};
use serde::Deserialize;
use serde_json::{Value, json};
use masuk::{Masuk, Tolak};
use std::sync::Arc;
use tower_http::services::ServeDir;

const FOLDER: &str = env!("CARGO_MANIFEST_DIR");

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
}

#[derive(Deserialize)]
struct Lokasi {
    lat: f64,
    lng: f64,
}

fn galat(status: StatusCode, kode: &str, pesan: &str) -> Response {
    (status, Json(json!({ "kode": kode, "pesan": pesan }))).into_response()
}

async fn rekomendasi(State(app): State<Arc<Aplikasi>>, Json(p): Json<Isian>) -> Response {
    let tak_valid = |pesan| galat(StatusCode::BAD_REQUEST, "tidak_valid", pesan);
    if p.pertanyaan.chars().count() > 500 {
        return tak_valid("Pertanyaan terlalu panjang, maksimal 500 karakter");
    }
    if p.lewati.len() > 30 {
        return tak_valid("Terlalu banyak tempat dilewati. Mulai pencarian baru");
    }
    if let Some(l) = &p.lokasi
        && (!(-90.0..=90.0).contains(&l.lat) || !(-180.0..=180.0).contains(&l.lng))
    {
        return tak_valid("Koordinat tidak dikenali");
    }
    let jam_mulai = match p.jam_mulai.as_deref().filter(|j| !j.is_empty()) {
        None => None,
        Some(j) => match data::menit(j).filter(|m| *m < 1440) {
            Some(m) => Some(m),
            None => return tak_valid("Jam berangkat tidak dikenali"),
        },
    };
    // Mengikuti jam HP selama masih zona Indonesia. Selain itu memakai WIB.
    let zona = p.zona.filter(|z| [420, 480, 540].contains(z)).unwrap_or(420);
    let kini = Utc::now().with_timezone(&FixedOffset::east_opt(zona * 60).unwrap());
    let hasil = app
        .rekomendasi(&Permintaan {
            pertanyaan: &p.pertanyaan,
            lokasi: p.lokasi.map(|l| (l.lat, l.lng)),
            tanpa_gps: p.tanpa_gps,
            jam_mulai,
            lewati: &p.lewati,
            kini: (kini.hour() * 60 + kini.minute()) as i32,
            tanggal: kini.date_naive(),
        })
        .await;
    match hasil {
        Ok(r) => Json(r).into_response(),
        Err(e) if e.kode == "peta" => galat(StatusCode::BAD_GATEWAY, e.kode, &e.pesan),
        Err(e) => galat(StatusCode::UNPROCESSABLE_ENTITY, e.kode, &e.pesan),
    }
}

async fn daftar_tempat(State(app): State<Arc<Aplikasi>>) -> Json<Vec<data::Tempat>> {
    Json(app.contoh.clone())
}

async fn konfigurasi(State(app): State<Arc<Aplikasi>>, Extension(wajib): Extension<Penjaga>) -> Json<Value> {
    Json(json!({ "claude": app.claude.is_some(), "geoapify": app.geoapify.is_some(), "login": wajib.is_some() }))
}

/// Kosong bila login tidak dipakai, yang hanya boleh di localhost.
type Penjaga = Option<Arc<Masuk>>;

#[derive(Deserialize)]
struct IsianMasuk {
    sandi: String,
}

async fn masuk(Extension(penjaga): Extension<Penjaga>, Json(p): Json<IsianMasuk>) -> Response {
    let Some(m) = penjaga else { return StatusCode::NO_CONTENT.into_response() };
    if p.sandi.len() > 1000 {
        return galat(StatusCode::UNAUTHORIZED, "sandi_salah", "Kata sandi salah");
    }
    match tokio::task::spawn_blocking(move || m.coba(&p.sandi)).await {
        Ok(Ok(cookie)) => ([(header::SET_COOKIE, cookie)], Json(json!({ "ok": true }))).into_response(),
        Ok(Err(Tolak::Salah)) => galat(StatusCode::UNAUTHORIZED, "sandi_salah", "Kata sandi salah"),
        Ok(Err(Tolak::TerlaluSering)) => {
            galat(StatusCode::TOO_MANY_REQUESTS, "terlalu_sering", "Terlalu banyak percobaan. Coba lagi 15 menit lagi")
        }
        Err(_) => galat(StatusCode::INTERNAL_SERVER_ERROR, "server", "Tidak bisa memeriksa kata sandi"),
    }
}

async fn keluar(Extension(penjaga): Extension<Penjaga>) -> Response {
    let isi = Json(json!({ "ok": true }));
    match penjaga {
        Some(m) => ([(header::SET_COOKIE, m.keluar())], isi).into_response(),
        None => isi.into_response(),
    }
}

async fn wajib_masuk(Extension(penjaga): Extension<Penjaga>, kepala: HeaderMap, req: Request, lanjut: Next) -> Response {
    let sah = |m: &Arc<Masuk>| kepala.get_all(header::COOKIE).iter().filter_map(|c| c.to_str().ok()).any(|c| m.sah(c));
    if penjaga.as_ref().is_none_or(sah) {
        lanjut.run(req).await
    } else {
        galat(StatusCode::UNAUTHORIZED, "belum_masuk", "Masuk dulu untuk melanjutkan")
    }
}

async fn kepala_aman(req: Request, lanjut: Next) -> Response {
    let jalur = req.uri().path().to_string();
    let mut res = lanjut.run(req).await;
    let simpan = if jalur.starts_with("/api/") {
        "no-store"
    } else if jalur.starts_with("/assets/") && res.status().is_success() {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    for (nama, isi) in [
        (header::CACHE_CONTROL, simpan),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'self'; img-src 'self' data: https://tile.openstreetmap.org; style-src 'self' 'unsafe-inline'; \
             object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // OpenStreetMap mewajibkan alamat asal saat memuat gambar peta.
        (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
        (header::STRICT_TRANSPORT_SECURITY, "max-age=31536000"),
    ] {
        res.headers_mut().insert(nama, HeaderValue::from_static(isi));
    }
    res
}

fn isi_env(nama: &str) -> Option<String> {
    std::env::var(nama).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn siapkan() -> Result<Aplikasi, String> {
    let batas = |nama: &str, bawaan: u32| match isi_env(nama) {
        None => Ok(bawaan),
        Some(v) => v.parse().map_err(|_| format!("{nama} harus berupa angka")),
    };
    let kuota = kuota::Kuota::baru(
        Some(isi_env("BERKAS_KUOTA").map_or(format!("{FOLDER}/.kuota.json").into(), Into::into)),
        batas("BATAS_CLAUDE_HARIAN", 50)?,
        batas("BATAS_KREDIT_GEOAPIFY_HARIAN", 1000)?,
    );
    let claude = isi_env("ANTHROPIC_API_KEY").map(|k| claude::Claude::baru(&k, isi_env("UJI_CLAUDE_URL"))).transpose()?;
    let geoapify = isi_env("GEOAPIFY_API_KEY").map(|k| geoapify::Geoapify::baru(k, isi_env("UJI_GEOAPIFY_URL"))).transpose()?;
    println!("Claude: {}", if claude.is_some() { "aktif" } else { "belum ada key, memakai kata kunci" });
    println!("Geoapify: {}", if geoapify.is_some() { "aktif" } else { "belum ada key, memakai data contoh" });
    Ok(Aplikasi { contoh: data::muat(), claude, geoapify, kuota, ingatan: Default::default() })
}

fn berhenti(pesan: String) -> ! {
    eprintln!("{pesan}");
    std::process::exit(1)
}

#[tokio::main]
async fn main() {
    if let Err(e) = dotenvy::from_path(format!("{FOLDER}/.env"))
        && !e.not_found()
    {
        // Pesan aslinya memuat isi baris, yang bisa berupa key.
        berhenti("backend/.env tidak bisa dibaca. Pastikan setiap baris berbentuk NAMA=nilai".into());
    }
    let app = siapkan().unwrap_or_else(|e| berhenti(e));
    let dist = isi_env("DIST_DIR").unwrap_or(format!("{FOLDER}/../frontend/dist"));
    // Layanan hosting memberi tahu port lewat PORT. Dockerfile mengisi HOST_DENGAR supaya bisa dibuka dari luar.
    let alamat = isi_env("ALAMAT").unwrap_or_else(|| {
        format!("{}:{}", isi_env("HOST_DENGAR").unwrap_or("127.0.0.1".into()), isi_env("PORT").unwrap_or("8787".into()))
    });
    // Di balik tunnel atau proxy, alamatnya lokal tetapi aplikasinya bisa dibuka dari internet.
    let publik = isi_env("PUBLIK").is_some();
    let lokal = !publik && ["127.0.0.1:", "localhost:", "[::1]:"].iter().any(|a| alamat.starts_with(a));
    let penjaga: Penjaga = match isi_env("KATA_SANDI") {
        Some(s) => Some(Arc::new(Masuk::baru(&s, !lokal).unwrap_or_else(|e| berhenti(e)))),
        None if lokal => None,
        // Tanpa login, siapa pun bisa menghabiskan kuota Claude dan Geoapify.
        None => berhenti("KATA_SANDI wajib diisi bila aplikasi bisa dibuka dari luar komputer ini".into()),
    };
    println!("Login: {}", if penjaga.is_some() { "aktif" } else { "tidak aktif, hanya untuk komputer ini" });
    let rute = Router::new()
        .route("/api/konfigurasi", get(konfigurasi))
        .route("/api/tempat", get(daftar_tempat))
        .route("/api/rekomendasi", post(rekomendasi))
        .route_layer(middleware::from_fn(wajib_masuk))
        .route("/api/masuk", post(masuk))
        .route("/api/keluar", post(keluar))
        .route("/api/sehat", get(|| async { "ok" }))
        .with_state(Arc::new(app))
        .fallback_service(ServeDir::new(dist))
        .layer(Extension(penjaga))
        .layer(middleware::from_fn(kepala_aman));
    let pendengar = match tokio::net::TcpListener::bind(&alamat).await {
        Ok(p) => p,
        Err(e) => berhenti(format!("Tidak bisa membuka {alamat}: {e}")),
    };
    println!("itenary-ai berjalan di http://{alamat}");
    axum::serve(pendengar, rute)
        .with_graceful_shutdown(tanda_berhenti())
        .await
        .expect("server berhenti");
}

/// Ctrl+C di terminal, atau SIGTERM dari layanan hosting.
async fn tanda_berhenti() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut sigterm = signal(SignalKind::terminate()).expect("sinyal tersedia");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = sigterm.recv() => {}
    }
}
