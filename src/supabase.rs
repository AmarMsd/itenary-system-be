//! Penyimpanan di Supabase lewat REST dan Storage. Hanya server ini yang memegang key-nya.
use crate::aktivitas::Catatan;
use crate::simpan::{Album, FotoAlbum, Gagal, Isi, Lokasi, Perjalanan, Setelan, TempatSimpan};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode, redirect::Policy};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::time::Duration;

const BUCKET: &str = "marsneary-foto";
const MAKS_CATATAN: usize = 200;

pub struct Supabase {
    http: Client,
    url: String,
    key: String,
}

type Hasil<T> = Result<T, Gagal>;

/// Kalimat untuk pengguna. Rinciannya hanya ditulis di log server.
fn arti(status: StatusCode, isi: &str) -> &'static str {
    let kode = serde_json::from_str::<Value>(isi).ok().and_then(|v| v["code"].as_str().map(String::from)).unwrap_or_default();
    match (status.as_u16(), kode.as_str()) {
        (_, "PGRST205" | "42P01" | "PGRST204" | "42703") => "Tabel di Supabase belum lengkap. Jalankan deploy/supabase.sql di SQL Editor",
        (_, "42501") | (401 | 403, _) => "Supabase menolak key yang dipakai. Periksa SUPABASE_SERVICE_ROLE_KEY",
        _ => "Penyimpanan data sedang bermasalah. Coba lagi sebentar lagi",
    }
}

impl Supabase {
    pub fn baru(url: &str, key: String) -> Result<Self, String> {
        let url = url.trim_end_matches('/').to_string();
        let sah = reqwest::Url::parse(&url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.path() == "/");
        if !sah {
            return Err("SUPABASE_URL harus berupa alamat dasarnya saja, misalnya https://supabase.domainmu.com".into());
        }
        // Pengalihan ditolak supaya key tidak ikut terkirim ke alamat lain.
        let http = Client::builder().timeout(Duration::from_secs(15)).connect_timeout(Duration::from_secs(5)).redirect(Policy::none());
        Ok(Self { http: http.build().map_err(|e| e.to_string())?, url, key })
    }

    fn minta(&self, cara: Method, jalur: &str) -> RequestBuilder {
        self.http.request(cara, format!("{}{jalur}", self.url)).header("apikey", &self.key).bearer_auth(&self.key)
    }

    async fn kirim(&self, r: RequestBuilder) -> Hasil<Response> {
        let res = r.send().await.map_err(|e| {
            eprintln!("Supabase tidak bisa dihubungi: {}", e.without_url());
            Gagal::Server("Penyimpanan data tidak bisa dihubungi. Coba lagi sebentar lagi".into())
        })?;
        let status = res.status();
        if status.is_success() {
            return Ok(res);
        }
        let isi: String = res.text().await.unwrap_or_default().chars().take(300).collect();
        eprintln!("Supabase menjawab {status}: {isi}");
        Err(Gagal::Server(arti(status, &isi).into()))
    }

    async fn ambil<T: DeserializeOwned>(&self, tabel: &str, saring: &[(&str, &str)]) -> Hasil<Vec<T>> {
        let res = self.kirim(self.minta(Method::GET, &format!("/rest/v1/{tabel}")).query(saring)).await?;
        res.json().await.map_err(|e| {
            eprintln!("Isi tabel {tabel} tidak dikenali: {}", e.without_url());
            Gagal::Server("Data di Supabase tidak bisa dibaca. Rinciannya ada di log server".into())
        })
    }

    async fn taruh<T: Serialize>(&self, tabel: &str, isi: &T) -> Hasil<()> {
        let r = self.minta(Method::POST, &format!("/rest/v1/{tabel}")).query(&[("on_conflict", "id")]);
        self.kirim(r.header("Prefer", "resolution=merge-duplicates,return=minimal").json(isi)).await.map(|_| ())
    }

    async fn buang(&self, tabel: &str, saring: (&str, &str)) -> Hasil<()> {
        self.kirim(self.minta(Method::DELETE, &format!("/rest/v1/{tabel}")).query(&[saring])).await.map(|_| ())
    }

    pub async fn tempat(&self) -> Hasil<Vec<TempatSimpan>> {
        self.ambil("marsneary_tempat", &[("select", "*"), ("order", "dibuat")]).await
    }

    pub async fn semua(&self) -> Hasil<Isi> {
        let perjalanan = self.ambil("marsneary_perjalanan", &[("select", "*"), ("order", "dibuat")]);
        let setelan = self.ambil::<Setelan>("marsneary_setelan", &[("select", "*")]);
        let (tempat, perjalanan, setelan) = tokio::try_join!(self.tempat(), perjalanan, setelan)?;
        Ok(Isi { tempat, perjalanan, setelan: setelan.into_iter().next().unwrap_or_default(), album: None })
    }

    pub async fn album(&self) -> Hasil<Album> {
        let lokasi = self.ambil("marsneary_lokasi", &[("select", "*"), ("order", "dibuat")]);
        // Diurutkan juga menurut id, supaya urutan halaman berikutnya pasti.
        let foto = async {
            let mut semua: Vec<FotoAlbum> = vec![];
            loop {
                // Supabase biasanya membatasi 1000 baris sekali ambil.
                let mulai = semua.len().to_string();
                let bagian = self.ambil("marsneary_album", &[("select", "*"), ("order", "dibuat,id"), ("offset", &mulai), ("limit", "500")]).await?;
                let habis = bagian.len() < 500;
                semua.extend(bagian);
                if habis {
                    return Ok(semua);
                }
            }
        };
        let (lokasi, foto) = tokio::try_join!(lokasi, foto)?;
        Ok(Album { lokasi, foto })
    }

    pub async fn taruh_lokasi(&self, l: &Lokasi) -> Hasil<()> {
        self.taruh("marsneary_lokasi", l).await
    }

    pub async fn buang_lokasi(&self, id: &str) -> Hasil<()> {
        self.buang("marsneary_lokasi", ("id", &format!("eq.{id}"))).await
    }

    pub async fn taruh_foto_album(&self, f: &FotoAlbum) -> Hasil<()> {
        self.taruh("marsneary_album", f).await
    }

    pub async fn buang_foto_album(&self, id: &str) -> Hasil<()> {
        self.buang("marsneary_album", ("id", &format!("eq.{id}"))).await
    }

    pub async fn taruh_tempat(&self, t: &TempatSimpan) -> Hasil<()> {
        self.taruh("marsneary_tempat", t).await
    }

    pub async fn buang_tempat(&self, id: &str) -> Hasil<()> {
        self.buang("marsneary_tempat", ("id", &format!("eq.{id}"))).await
    }

    pub async fn taruh_setelan(&self, s: &Setelan) -> Hasil<()> {
        self.taruh("marsneary_setelan", &json!({ "id": 1, "km_per_liter": s.km_per_liter, "harga_bbm": s.harga_bbm })).await
    }

    /// `kolom` adalah "id" atau "bagikan".
    pub async fn perjalanan(&self, kolom: &str, nilai: &str) -> Hasil<Option<Perjalanan>> {
        let saring = format!("eq.{nilai}");
        Ok(self.ambil("marsneary_perjalanan", &[("select", "*"), (kolom, &saring)]).await?.into_iter().next())
    }

    pub async fn taruh_perjalanan(&self, p: &Perjalanan) -> Hasil<()> {
        self.taruh("marsneary_perjalanan", p).await
    }

    pub async fn buang_perjalanan(&self, id: &str) -> Hasil<()> {
        self.buang("marsneary_perjalanan", ("id", &format!("eq.{id}"))).await
    }

    pub async fn taruh_foto(&self, id: &str, isi: Vec<u8>) -> Hasil<()> {
        let r = self.minta(Method::POST, &format!("/storage/v1/object/{BUCKET}/{id}.jpg"));
        self.kirim(r.header("Content-Type", "image/jpeg").body(isi)).await.map(|_| ())
    }

    pub async fn foto(&self, id: &str) -> Hasil<Option<Vec<u8>>> {
        let res = self.kirim(self.minta(Method::GET, &format!("/storage/v1/object/{BUCKET}/{id}.jpg"))).await?;
        Ok(res.bytes().await.ok().map(|b| b.to_vec()))
    }

    pub async fn buang_foto(&self, id: &[String]) -> Hasil<()> {
        let nama: Vec<String> = id.iter().map(|i| format!("{i}.jpg")).collect();
        self.kirim(self.minta(Method::DELETE, &format!("/storage/v1/object/{BUCKET}")).json(&json!({ "prefixes": nama }))).await.map(|_| ())
    }

    pub async fn catat(&self, c: &Catatan) -> Hasil<()> {
        let r = self.minta(Method::POST, "/rest/v1/marsneary_aktivitas").header("Prefer", "return=minimal");
        self.kirim(r.json(c)).await?;
        let mulai = MAKS_CATATAN.to_string();
        let lama: Vec<Value> = self.ambil("marsneary_aktivitas", &[("select", "id"), ("order", "id.desc"), ("offset", &mulai), ("limit", "1")]).await?;
        if let Some(id) = lama.first().and_then(|b| b["id"].as_i64()) {
            self.buang("marsneary_aktivitas", ("id", &format!("lte.{id}"))).await?;
        }
        Ok(())
    }

    pub async fn riwayat(&self) -> Hasil<Vec<Catatan>> {
        self.ambil("marsneary_aktivitas", &[("select", "*"), ("order", "id.desc"), ("limit", "200")]).await
    }

    pub async fn kosongkan(&self) -> Hasil<()> {
        self.buang("marsneary_aktivitas", ("id", "gt.0")).await
    }
}

#[cfg(test)]
mod uji {
    use super::*;

    #[test]
    fn galat_dijelaskan_dan_alamat_diperiksa() {
        assert!(arti(StatusCode::NOT_FOUND, r#"{"code":"PGRST205"}"#).contains("supabase.sql"));
        assert!(arti(StatusCode::UNAUTHORIZED, "").contains("SERVICE_ROLE"));
        assert!(arti(StatusCode::BAD_GATEWAY, "<html>").contains("bermasalah"));
        for (url, sah) in [("https://db.contoh.id/", true), ("http://localhost:8000", true), ("https://db.contoh.id/rest/v1", false), ("db.contoh.id", false)] {
            assert_eq!(Supabase::baru(url, "k".into()).is_ok(), sah, "{url}");
        }
    }
}
