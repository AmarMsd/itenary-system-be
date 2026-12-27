mod aktivitas;
mod api;
mod claude;
mod cuaca;
mod data;
mod geo;
mod geoapify;
mod jam;
mod kuota;
mod layanan;
mod masuk;
mod rencana;
mod simpan;
mod supabase;
mod tanya;
#[cfg(test)]
mod uji;

use api::{Penjaga, Server, galat};
use axum::{
    Extension, Router,
    extract::Request,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::Response,
};
use layanan::Aplikasi;
use masuk::Masuk;
use std::{path::PathBuf, sync::Arc};
use tower_http::services::ServeDir;

const FOLDER: &str = env!("CARGO_MANIFEST_DIR");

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
    let simpan = if res.headers().get(header::CONTENT_TYPE).is_some_and(|t| t == "image/jpeg") && jalur.starts_with("/api/") {
        // Isi foto tidak pernah berubah, tetapi tidak boleh tersimpan di Cloudflare.
        "private, max-age=86400"
    } else if jalur.starts_with("/api/") {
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

fn siapkan() -> Result<Server, String> {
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
    let simpan = match (isi_env("SUPABASE_URL"), isi_env("SUPABASE_SERVICE_ROLE_KEY")) {
        (Some(url), Some(key)) => {
            println!("Data pribadi: Supabase");
            simpan::Simpan::supabase(supabase::Supabase::baru(&url, key)?)
        }
        (None, None) => {
            let folder: PathBuf = isi_env("DATA_DIR").map_or(format!("{FOLDER}/pribadi").into(), Into::into);
            println!("Data pribadi: {}", folder.display());
            simpan::Simpan::berkas(folder)?
        }
        // Jangan diam-diam menyimpan di tempat lain.
        _ => return Err("SUPABASE_URL dan SUPABASE_SERVICE_ROLE_KEY harus diisi keduanya".into()),
    };
    let peramal = cuaca::Peramal::baru(isi_env("UJI_CUACA_URL"))?;
    let app = Aplikasi { contoh: data::muat(), claude, geoapify, kuota, ingatan: Default::default(), peramal, keadaan: Default::default() };
    Ok(Server { app, simpan })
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
    let server = siapkan().unwrap_or_else(|e| berhenti(e));
    let dist = isi_env("DIST_DIR").unwrap_or(format!("{FOLDER}/../frontend/dist"));
    // Layanan hosting memberi tahu port lewat PORT. Dockerfile mengisi HOST_DENGAR supaya bisa dibuka dari luar.
    let alamat = isi_env("ALAMAT").unwrap_or_else(|| {
        format!("{}:{}", isi_env("HOST_DENGAR").unwrap_or("127.0.0.1".into()), isi_env("PORT").unwrap_or("8787".into()))
    });
    // Di balik tunnel atau proxy, alamatnya lokal tetapi aplikasinya bisa dibuka dari internet.
    let publik = isi_env("PUBLIK").is_some();
    let lokal = !publik && ["127.0.0.1:", "localhost:", "[::1]:"].iter().any(|a| alamat.starts_with(a));
    if let Err(e) = server.simpan.semua().await {
        // Pencarian tetap bisa dipakai, jadi server tidak dihentikan.
        println!("Data pribadi belum bisa dibuka: {}", e.pesan());
        server.app.keadaan.catat(layanan::Pihak::Simpanan, Some(e.pesan()));
    }
    let nama = isi_env("NAMA_PENGGUNA").unwrap_or("admin".into());
    let penjaga: Penjaga = match isi_env("KATA_SANDI") {
        Some(s) => Some(Arc::new(Masuk::baru(&nama, &s, !lokal).unwrap_or_else(|e| berhenti(e)))),
        None if lokal => None,
        // Tanpa login, siapa pun bisa menghabiskan kuota Claude dan Geoapify.
        None => berhenti("KATA_SANDI wajib diisi bila aplikasi bisa dibuka dari luar komputer ini".into()),
    };
    println!("Login: {}", if penjaga.is_some() { "aktif" } else { "tidak aktif, hanya untuk komputer ini" });
    let rute = Router::new()
        .merge(api::wajib().route_layer(middleware::from_fn(wajib_masuk)))
        .merge(api::bebas())
        .with_state(Arc::new(server))
        .fallback_service(ServeDir::new(dist))
        .layer(Extension(penjaga))
        .layer(middleware::from_fn(kepala_aman));
    let pendengar = match tokio::net::TcpListener::bind(&alamat).await {
        Ok(p) => p,
        Err(e) => berhenti(format!("Tidak bisa membuka {alamat}: {e}")),
    };
    println!("Marsneary berjalan di http://{alamat}");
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
