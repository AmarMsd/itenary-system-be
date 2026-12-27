//! Ramalan cuaca per jam dari Open-Meteo. Gratis untuk pemakaian pribadi dan tanpa API key.
use crate::geo::Titik;
use chrono::{Days, NaiveDate};
use reqwest::Client;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

/// Open-Meteo menyediakan 16 hari, termasuk hari ini.
pub const MAKS_HARI: i64 = 14;
const BATAS_HUJAN: i64 = 60;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Cuaca {
    pub keterangan: &'static str,
    /// Peluang hujan dalam persen.
    pub peluang: i64,
    pub hujan: bool,
}

pub struct Peramal {
    http: Client,
    url: String,
}

/// Kode cuaca WMO.
fn keterangan(kode: i64) -> &'static str {
    match kode {
        0 | 1 => "Cerah",
        2 => "Berawan sebagian",
        3 => "Berawan",
        45 | 48 => "Berkabut",
        51..=57 => "Gerimis",
        61..=67 | 80..=82 => "Hujan",
        95..=99 => "Hujan petir",
        _ => "Berawan",
    }
}

fn pada_jam(h: &Value, menit: i32) -> Option<Cuaca> {
    let jam = &h["hourly"];
    let i = (menit / 60) as usize;
    let kode = jam["weather_code"][i].as_i64()?;
    let peluang = jam["precipitation_probability"][i].as_i64()?;
    let basah = matches!(kode, 51..=67 | 80..=82 | 95..=99);
    Some(Cuaca { keterangan: keterangan(kode), peluang, hujan: peluang >= BATAS_HUJAN && basah })
}

impl Peramal {
    pub fn baru(url: Option<String>) -> Result<Self, String> {
        let http = Client::builder().timeout(Duration::from_secs(8)).build().map_err(|e| e.to_string())?;
        Ok(Self { http, url: url.unwrap_or("https://api.open-meteo.com".into()) })
    }

    /// Cuaca di tiap titik pada menit tibanya, dihitung sejak awal `tanggal`.
    pub async fn ramal(&self, titik: &[(Titik, i32)], tanggal: NaiveDate) -> Result<Vec<Option<Cuaca>>, String> {
        if titik.is_empty() {
            return Ok(vec![]);
        }
        // Dua desimal, sekitar 1 km, cukup untuk cuaca dan tidak membuka posisi persis.
        let gabung = |f: fn(&Titik) -> f64| titik.iter().map(|(t, _)| format!("{:.2}", f(t))).collect::<Vec<_>>().join(",");
        let besok = tanggal.checked_add_days(Days::new(1)).unwrap_or(tanggal);
        let isian = [
            ("latitude", gabung(|t| t.0)),
            ("longitude", gabung(|t| t.1)),
            ("hourly", "precipitation_probability,weather_code".into()),
            ("timezone", "auto".into()),
            ("start_date", tanggal.to_string()),
            ("end_date", besok.to_string()),
        ];
        let gagal = |e: reqwest::Error| {
            eprintln!("Cuaca gagal: {}", e.without_url());
            "Info cuaca tidak bisa diambil".to_string()
        };
        let res = self.http.get(format!("{}/v1/forecast", self.url)).query(&isian).send().await.map_err(gagal)?;
        let isi: Value = res.error_for_status().map_err(gagal)?.json().await.map_err(gagal)?;
        // Satu titik dijawab sebagai objek, beberapa titik sebagai daftar.
        let daftar = isi.as_array().cloned().unwrap_or_else(|| vec![isi]);
        Ok(titik.iter().enumerate().map(|(i, (_, m))| pada_jam(daftar.get(i)?, *m)).collect())
    }
}

#[cfg(test)]
mod uji {
    use super::*;
    use serde_json::json;

    #[test]
    fn hujan_hanya_bila_peluangnya_besar() {
        let h = json!({ "hourly": { "weather_code": [0, 61, 61, 3], "precipitation_probability": [0, 80, 30, 90] } });
        let c: Vec<_> = (0..4).map(|j| pada_jam(&h, j * 60 + 59).unwrap()).collect();
        assert_eq!(c.iter().map(|c| c.hujan).collect::<Vec<_>>(), [false, true, false, false]);
        assert_eq!((c[0].keterangan, c[1].keterangan), ("Cerah", "Hujan"));
        assert!(pada_jam(&h, 300).is_none() && pada_jam(&json!({}), 0).is_none());
    }
}
