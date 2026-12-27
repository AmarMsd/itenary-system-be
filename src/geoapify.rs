//! Geoapify: pencarian tempat, titik dari nama, dan rute. Hasilnya boleh disimpan.
use crate::data::{Jenis, Tempat};
use crate::geo::{self, Titik};
use crate::jam;
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;

const JANGKAUAN_KM: f64 = 90.0;
pub const TAK_TERCAPAI: &str = "Ada tempat yang tidak tercapai jalan mobil";
const KM_COCOK: f64 = 60.0;
/// Jalan yang ruasnya tersebar lebih jauh dari ini tidak bisa dipakai untuk memperkirakan lokasi.
const KM_SEBARAN_JALAN: f64 = 2.0;

pub struct Geoapify {
    http: Client,
    key: String,
    url: String,
}

/// Satu pencarian beserta arti hasilnya bagi perencana.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Cari {
    pub kategori: &'static str,
    /// Saring berdasarkan nama, untuk hal yang tidak punya kategori seperti sate.
    pub nama: Option<String>,
    pub syarat: Option<&'static str>,
    /// Nama pengganti untuk tempat tanpa nama, seperti ATM. Bila kosong, tempat tanpa nama dilewati.
    pub tanpa_nama: Option<&'static str>,
    pub tag: Vec<String>,
    pub senja: bool,
    pub radius_m: u32,
    pub jumlah: u32,
}

impl Cari {
    /// Setiap 20 tempat dihitung satu kredit.
    pub fn kredit(&self) -> u32 {
        self.jumlah.div_ceil(20)
    }
}

#[derive(Clone)]
pub struct Rute {
    /// Jarak (km) dan waktu (menit) untuk tiap ruas.
    pub ruas: Vec<(f64, i32)>,
    /// Titik jalan sebagai [lat, lng].
    pub garis: Vec<[f64; 2]>,
}

fn jenis_dan_label(kategori: &[&str]) -> (Jenis, &'static str) {
    let ada = |k: &str| kategori.iter().any(|x| *x == k || x.starts_with(&format!("{k}.")));
    if ada("catering.cafe") {
        return (Jenis::Kopi, "Kafe");
    }
    if ada("catering") {
        return (Jenis::Makan, if ada("catering.fast_food") { "Makanan cepat saji" } else { "Tempat makan" });
    }
    let label = [
        ("beach", "Pantai"),
        ("entertainment.museum", "Museum"),
        ("entertainment.zoo", "Kebun binatang"),
        ("entertainment.theme_park", "Taman hiburan"),
        ("tourism.sights.place_of_worship.temple", "Candi atau tempat ibadah"),
        ("tourism.sights.archaeological_site", "Situs purbakala"),
        ("tourism.sights.ruines", "Reruntuhan"),
        ("tourism.attraction.viewpoint", "Titik pandang"),
        ("natural.mountain.cave_entrance", "Gua"),
        ("natural.mountain", "Gunung atau bukit"),
        ("natural.forest", "Hutan"),
        ("natural.protected_area", "Wisata alam"),
        ("national_park", "Taman nasional"),
        ("commercial.marketplace", "Pasar"),
        ("commercial.gift_and_souvenir", "Oleh-oleh"),
        ("heritage", "Bangunan bersejarah"),
    ];
    (Jenis::Wisata, label.iter().find(|(k, _)| ada(k)).map_or("Tempat wisata", |(_, l)| l))
}

fn jadi_tempat(p: &Value, tag: &[String], senja: bool) -> Option<Tempat> {
    let teks = |k: &str| p[k].as_str().map(str::trim).filter(|s| !s.is_empty());
    let nama = teks("name")?.to_string();
    let kategori: Vec<&str> = p["categories"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let (jenis, label) = jenis_dan_label(&kategori);
    let mentah = &p["datasource"]["raw"];
    // Patung dan tugu kecil bukan tujuan, dan cagar alam umumnya tertutup untuk wisata.
    let kecil = mentah["tourism"] == "artwork" || mentah["historic"] == "memorial" || !mentah["memorial"].is_null();
    if kecil || ["Cagar Alam", "TPU "].iter().any(|a| nama.starts_with(a)) {
        return None;
    }
    let jadwal = teks("opening_hours").and_then(jam::baca).filter(|j| !j.is_empty());
    let selalu = jadwal.as_ref().is_some_and(|j| j[0].0 < 0);
    // Tanpa rating, tempat yang datanya lengkap dianggap lebih dikenal.
    let punya = |k: &[&str]| k.iter().any(|k| !mentah[*k].is_null());
    let bobot = 3.0
        + if punya(&["wikidata", "wikipedia"]) { 3.0 } else { 0.0 }
        + if punya(&["website", "contact:website", "phone", "contact:phone", "contact:instagram"]) { 1.0 } else { 0.0 }
        + if jadwal.is_some() { 1.0 } else { 0.0 };
    // Dipakai hanya bila jamnya tidak diketahui.
    let (buka, tutup) = match (selalu, jenis) {
        (true, _) => ("00:00", "24:00"),
        (_, Jenis::Makan) => ("09:00", "21:00"),
        (_, Jenis::Kopi) => ("10:00", "22:00"),
        (_, Jenis::Wisata) if label == "Pantai" || label == "Titik pandang" => ("06:00", "19:00"),
        (_, Jenis::Wisata) => ("08:00", "16:00"),
    };
    let daerah = teks("suburb").or(teks("village")).or(teks("district")).or(teks("city")).or(teks("county"));
    Some(Tempat {
        id: teks("place_id")?.to_string(),
        nama,
        alias: vec![],
        jenis,
        tag: tag.iter().cloned().chain([label.to_lowercase()]).collect(),
        lat: p["lat"].as_f64()?,
        lng: p["lon"].as_f64()?,
        buka: buka.into(),
        tutup: tutup.into(),
        libur: vec![],
        sumber_jam: if jadwal.is_some() { "osm" } else { "tidak_ada" }.into(),
        sumber_titik: "geoapify".into(),
        durasi: match (jenis, label) {
            (Jenis::Makan, _) => 50,
            (Jenis::Kopi, _) => 45,
            (_, "Pantai") => 90,
            (_, "Titik pandang" | "Pasar" | "Oleh-oleh") => 45,
            _ => 70,
        },
        bobot,
        senja,
        catatan: daerah.map_or(label.to_string(), |d| format!("{label} di {d}")),
        jadwal,
    })
}

/// Hasil kosong atau kurang meyakinkan dianggap tidak ditemukan. Nilai keyakinan Geoapify sering 0
/// walaupun namanya cocok, jadi hasil yang cocok dan dekat juga diterima.
fn titik_terbaik(hasil: &Value, nama: &str, dekat: Option<Titik>) -> Option<Tempat> {
    let semua = hasil["results"].as_array()?;
    let bersih = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let dicari = bersih(nama.split(',').next().unwrap_or(nama));
    let yakin = |p: &&Value| p["rank"]["confidence"].as_f64().unwrap_or(0.0) >= 0.5;
    let cocok = |p: &&Value| {
        let dekat = dekat.zip(p["lat"].as_f64().zip(p["lon"].as_f64())).is_some_and(|(a, b)| geo::km_lurus(a, b) <= KM_COCOK);
        dekat && (yakin(p) || p["rank"]["match_type"] == "full_match")
    };
    // Untuk kota, urutan Geoapify sudah benar: "Kota Malang" di atas desa Malang.
    let sama = |p: &&Value| dekat.is_some() && p["name"].as_str().is_some_and(|n| bersih(n) == dicari);
    let mut p = semua
        .iter()
        .find(|p| sama(p) && (cocok(p) || yakin(p)))
        .or_else(|| semua.iter().find(cocok))
        .or_else(|| semua.iter().find(yakin))?
        .clone();
    if p["name"].as_str().is_none_or(str::is_empty) {
        p["name"] = Value::String(nama.to_string());
    }
    p["categories"] = Value::Array(vec![p["category"].clone()]);
    let mut t = jadi_tempat(&p, &[], false)?;
    // Tempat yang disebut sendiri tidak boleh gugur hanya karena jamnya tidak diketahui.
    if t.jadwal.is_none() {
        (t.buka, t.tutup) = ("05:00".into(), "23:00".into());
    }
    Some(t)
}

/// Nama jalan dari alamat, tanpa nomor: "Jl. Patimura No. 3, Yogyakarta" menjadi ["patimura"].
/// Alamat dengan patokan kilometer dilewati karena jalannya pasti panjang.
fn nama_jalan(alamat: &str) -> Option<Vec<String>> {
    let kata = |s: &str| -> Vec<String> { s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|k| !k.is_empty()).map(String::from).collect() };
    if kata(alamat).iter().any(|k| k.strip_prefix("km").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))) {
        return None;
    }
    alamat.split(',').find_map(|bagian| {
        let k = kata(bagian.split('(').next()?);
        if !["jl", "jln", "jalan"].contains(&k.first()?.as_str()) {
            return None;
        }
        let nama: Vec<String> = k.into_iter().skip(1).take_while(|k| k != "no" && k != "nomor" && !k.starts_with(|c: char| c.is_ascii_digit())).collect();
        (!nama.is_empty()).then_some(nama)
    })
}

/// Titik di jalan yang disebut, hanya bila nama jalannya sama dan ruasnya berdekatan.
fn titik_jalan(hasil: &Value, jalan: &[String]) -> Option<Titik> {
    let cocok: Vec<Titik> = hasil["results"]
        .as_array()?
        .iter()
        .filter(|p| nama_jalan(p["street"].as_str().unwrap_or("")).as_deref() == Some(jalan))
        .filter_map(|p| Some((p["lat"].as_f64()?, p["lon"].as_f64()?)))
        .collect();
    let awal = *cocok.first()?;
    cocok.iter().all(|t| geo::km_lurus(awal, *t) <= KM_SEBARAN_JALAN).then_some(awal)
}

/// Semua kata penting pada nama yang lebih pendek harus ada di nama yang lain, dan nama di peta
/// tidak boleh memuat kata yang tidak ada di web, karena itu biasanya cabang lain.
/// Nama daerah sengaja tidak dipakai, karena beberapa tempat berbeda bisa punya nama daerah yang sama.
fn nama_terdekat(r: &Value) -> Option<String> {
    let jarak = r["distance"].as_f64()?;
    let tempat = r["name"].as_str().filter(|n| !n.is_empty() && jarak <= 30.0);
    let jalan = r["street"].as_str().filter(|j| j.to_lowercase().starts_with("jalan ") && jarak <= 150.0);
    tempat.or(jalan).map(String::from)
}

fn nama_mirip(web: &str, alamat: &str, peta: &str) -> bool {
    const UMUM: [&str; 16] = [
        "cafe", "kafe", "coffee", "kopi", "resto", "restoran", "restaurant", "warung", "rumah", "makan", "wisata", "the", "dan", "and", "jogja", "yogyakarta",
    ];
    let kata = |s: &str| -> Vec<String> {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|k| !k.is_empty() && !UMUM.contains(k)).map(String::from).collect()
    };
    let (a, b, dikenal) = (kata(web), kata(peta), kata(&format!("{web} {alamat}")));
    let b_dikenal = b.iter().all(|k| dikenal.contains(k));
    let (pendek, panjang) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    // Satu kata umum seperti "Bukit" tidak cukup untuk nama yang panjang.
    !pendek.is_empty() && pendek.len() * 2 >= panjang.len() && pendek.iter().all(|k| panjang.contains(k)) && b_dikenal
}

impl Geoapify {
    pub fn baru(key: String, url: Option<String>) -> Result<Self, String> {
        Ok(Self {
            http: Client::builder().timeout(Duration::from_secs(15)).build().map_err(|e| e.to_string())?,
            key,
            url: url.unwrap_or("https://api.geoapify.com".into()),
        })
    }

    async fn ambil(&self, jalur: &str, isian: &[(&str, String)]) -> Result<Value, String> {
        let hasil = self
            .http
            .get(format!("{}{jalur}", self.url))
            .query(isian)
            .query(&[("apiKey", &self.key)])
            .send()
            .await
            .map_err(|e| {
                // URL memuat key, jadi tidak boleh ikut tercatat.
                eprintln!("Geoapify gagal: {}", e.without_url());
                "Geoapify tidak bisa dihubungi".to_string()
            })?;
        let status = hasil.status();
        let isi: Value = hasil.json().await.map_err(|_| "Jawaban Geoapify tidak terbaca".to_string())?;
        if status.is_success() {
            return Ok(isi);
        }
        eprintln!("Geoapify {jalur} {status}: {}", isi["message"].as_str().unwrap_or("tanpa pesan").replace(&self.key, "***"));
        Err(match status.as_u16() {
            401 | 403 => "API key Geoapify ditolak",
            429 => "Kuota Geoapify habis",
            400 if isi["message"].as_str().is_some_and(|m| m.contains("No suitable edges")) => TAK_TERCAPAI,
            _ => "Permintaan ke Geoapify gagal",
        }
        .to_string())
    }

    pub async fn cari(&self, c: &Cari, pusat: Titik) -> Result<Vec<Tempat>, String> {
        let mut isian = vec![
            ("categories", c.kategori.to_string()),
            ("filter", format!("circle:{},{},{}", pusat.1, pusat.0, c.radius_m)),
            ("bias", format!("proximity:{},{}", pusat.1, pusat.0)),
            ("limit", c.jumlah.to_string()),
            ("lang", "id".to_string()),
        ];
        isian.extend(c.nama.clone().map(|n| ("name", n)));
        // Hutan dan taman tanpa nama tidak berguna sebagai tujuan.
        if c.tanpa_nama.is_none() {
            isian.push(("conditions", c.syarat.map_or("named".into(), |s| format!("named,{s}"))));
        }
        let hasil = self.ambil("/v2/places", &isian).await?;
        let fitur = hasil["features"].as_array().ok_or("Jawaban Geoapify tidak terbaca")?;
        let jadi = |f: &Value| {
            let mut p = f["properties"].clone();
            if let Some(n) = c.tanpa_nama
                && p["name"].as_str().is_none_or(|s| s.trim().is_empty())
            {
                p["name"] = n.into();
            }
            jadi_tempat(&p, &c.tag, c.senja)
        };
        Ok(fitur.iter().filter_map(jadi).collect())
    }

    /// Mencari satu tempat dari namanya, di Indonesia, mendahulukan yang dekat.
    /// `dekat` kosong untuk mencari kota, supaya "Bandung" tidak menjadi nama desa di dekat pengguna.
    pub async fn titik(&self, nama: &str, dekat: Option<Titik>) -> Result<Option<Tempat>, String> {
        let mut isian = vec![
            ("text", nama.to_string()),
            ("filter", "countrycode:id".to_string()),
            ("limit", "5".to_string()),
            ("lang", "id".to_string()),
            ("format", "json".to_string()),
        ];
        isian.extend(dekat.map(|t| ("bias", format!("proximity:{},{}", t.1, t.0))));
        let hasil = self.ambil("/v1/geocode/search", &isian).await?;
        Ok(titik_terbaik(&hasil, nama, dekat))
    }

    /// Seperti `titik`, tetapi namanya harus benar-benar mirip. Dipakai untuk nama dari web,
    /// supaya kafe yang belum ada di peta tidak berubah menjadi jalan atau kotanya.
    pub async fn titik_tepat(&self, nama: &str, alamat: &str, dekat: Titik) -> Result<Option<Tempat>, String> {
        let isian = [
            // Alamat dari web sering membuat Geoapify mengembalikan jalannya, bukan tempatnya.
            ("text", nama.to_string()),
            ("filter", format!("circle:{},{},{}", dekat.1, dekat.0, (KM_COCOK * 1000.0) as u32)),
            ("bias", format!("proximity:{},{}", dekat.1, dekat.0)),
            ("limit", "5".to_string()),
            ("lang", "id".to_string()),
            ("format", "json".to_string()),
        ];
        let mut mirip = self.ambil("/v1/geocode/search", &isian).await?;
        if let Some(r) = mirip["results"].as_array_mut() {
            r.retain(|p| p["name"].as_str().is_some_and(|n| nama_mirip(nama, alamat, n)));
            for p in r {
                p["rank"]["confidence"] = 1.into();
            }
        }
        Ok(titik_terbaik(&mirip, nama, Some(dekat)))
    }

    /// Perkiraan titik dari alamat, untuk tempat yang belum ada di peta.
    pub async fn titik_alamat(&self, alamat: &str, dekat: Titik) -> Result<Option<Titik>, String> {
        let Some(jalan) = nama_jalan(alamat) else { return Ok(None) };
        let isian = [
            ("text", alamat.to_string()),
            ("filter", format!("circle:{},{},{}", dekat.1, dekat.0, (KM_COCOK * 1000.0) as u32)),
            ("bias", format!("proximity:{},{}", dekat.1, dekat.0)),
            ("limit", "5".to_string()),
            ("lang", "id".to_string()),
            ("format", "json".to_string()),
        ];
        Ok(titik_jalan(&self.ambil("/v1/geocode/search", &isian).await?, &jalan))
    }

    async fn sekitar(&self, t: Titik) -> Result<Value, String> {
        let isian = [("lat", t.0.to_string()), ("lon", t.1.to_string()), ("lang", "id".into()), ("limit", "1".into()), ("format", "json".into())];
        self.ambil("/v1/geocode/reverse", &isian).await
    }

    /// Nama tempat atau jalan tepat di sebuah titik.
    pub async fn nama_titik(&self, t: Titik) -> Result<Option<String>, String> {
        Ok(nama_terdekat(&self.sekitar(t).await?["results"][0]))
    }

    /// Kecamatan dan kota dari sebuah titik, misalnya "Gedong Tengen, Yogyakarta".
    pub async fn daerah(&self, t: Titik) -> Result<Option<String>, String> {
        let hasil = self.sekitar(t).await?;
        let r = &hasil["results"][0];
        let mut bagian: Vec<&str> = ["district", "city", "county", "state"].iter().filter_map(|k| r[*k].as_str()).filter(|s| !s.is_empty()).collect();
        bagian.dedup();
        Ok((!bagian.is_empty()).then(|| bagian.join(", ")))
    }

    pub async fn rute(&self, titik: &[Titik]) -> Result<Rute, String> {
        let isian = [
            ("waypoints", titik.iter().map(|t| format!("{},{}", t.0, t.1)).collect::<Vec<_>>().join("|")),
            ("mode", "drive".to_string()),
            ("traffic", "approximated".to_string()),
            ("format", "geojson".to_string()),
        ];
        let hasil = self.ambil("/v1/routing", &isian).await?;
        let f = &hasil["features"][0];
        let ruas: Option<Vec<(f64, i32)>> = f["properties"]["legs"].as_array().and_then(|l| {
            l.iter().map(|x| Some((x["distance"].as_f64()? / 1000.0, (x["time"].as_f64()? / 60.0).ceil() as i32))).collect()
        });
        let garis: Vec<[f64; 2]> = f["geometry"]["coordinates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(|t| Some([t[1].as_f64()?, t[0].as_f64()?]))
            .collect();
        match ruas {
            Some(ruas) if ruas.len() + 1 == titik.len() && garis.len() > 1 => Ok(Rute { ruas, garis }),
            _ => Err("Rute mobil untuk semua perhentian tidak ditemukan".into()),
        }
    }
}

pub fn terjangkau(pusat: Titik, t: &Tempat) -> bool {
    geo::km_lurus(pusat, (t.lat, t.lng)) <= JANGKAUAN_KM
}

#[cfg(test)]
mod uji {
    use super::*;
    use serde_json::json;

    #[test]
    fn nama_titik_tidak_memakai_nama_daerah() {
        let nama = |r| nama_terdekat(&r);
        assert_eq!(nama(json!({ "name": "Gedung Sate", "street": "Jalan Diponegoro", "distance": 3 })).as_deref(), Some("Gedung Sate"));
        assert_eq!(nama(json!({ "name": "Indonesia Buku", "street": "Jalan Patehan Wetan", "distance": 116 })).as_deref(), Some("Jalan Patehan Wetan"));
        assert_eq!(nama(json!({ "name": "Halte", "street": "Halte", "city": "Bantul", "distance": 270 })), None);
        assert_eq!(nama(Value::Null), None);
    }

    #[test]
    fn nama_dari_web_harus_mirip() {
        assert!(nama_mirip("Kopi Klotok", "Pakem", "Warung Kopi Klotok"));
        assert!(!nama_mirip("Kopi Klotok", "Pakem, Sleman", "Kopi Klotok Menoreh"));
        assert!(nama_mirip("Tempo Gelato", "Prawirotaman", "Tempo Gelato Prawirotaman"));
        assert!(nama_mirip("Mie Gacoan Kotabaru", "", "Mie Gacoan"));
        assert!(!nama_mirip("Bukit Lintang Sewu", "", "Bukit"));
        assert!(!nama_mirip("Nimna Cafe Yogyakarta", "", "Yogyakarta"));
        assert!(!nama_mirip("Tempo Gelato", "Jalan Prawirotaman", "Jalan Prawirotaman"));
    }

    #[test]
    fn alamat_hanya_dipakai_bila_jalannya_jelas() {
        let jalan = |a: &str| nama_jalan(a).map(|k| k.join(" "));
        assert_eq!(jalan("Jl. Patimura No. 3, Gondokusuman").as_deref(), Some("patimura"));
        assert_eq!(jalan("Jl. Affandi (Gejayan), Yogyakarta").as_deref(), Some("affandi"));
        assert_eq!(jalan("Ruko Hijau, Jalan Asem Gede 8, Jetis").as_deref(), Some("asem gede"));
        assert_eq!(jalan("Jalan Kaliurang KM 16, Pakem"), None);
        assert_eq!(jalan("Jalan Kaliurang km16, Pakem"), None);
        assert_eq!(jalan("Seturan, Depok"), None);
        let hasil = |b: &[(&str, f64)]| json!({ "results": b.iter().map(|(s, lat)| json!({ "street": s, "lat": lat, "lon": 110.36 })).collect::<Vec<_>>() });
        let gede = ["asem".to_string(), "gede".to_string()];
        assert_eq!(titik_jalan(&hasil(&[("Jalan Affandi", -7.77), ("Jalan Asem Gede", -7.782), ("Jalan Asem Gede", -7.781)]), &gede), Some((-7.782, 110.36)));
        assert_eq!(titik_jalan(&hasil(&[("Jalan Asem Gede", -7.78), ("Jalan Asem Gede", -7.70)]), &gede), None);
        assert_eq!(titik_jalan(&hasil(&[("Jalan Affandi", -7.77)]), &gede), None);
        assert_eq!(titik_jalan(&json!({ "results": [{ "city": "Yogyakarta", "lat": -7.8, "lon": 110.3 }] }), &gede), None);
    }

    #[test]
    fn titik_kosong_atau_ragu_tidak_dipakai() {
        assert!(titik_terbaik(&json!({ "results": [] }), "x", None).is_none());
        assert!(titik_terbaik(&json!({}), "x", None).is_none());
        let hasil = |yakin: f64| json!({ "results": [{ "place_id": "a", "lat": -7.9, "lon": 110.6, "rank": { "confidence": yakin } }] });
        assert!(titik_terbaik(&hasil(0.2), "x", None).is_none());
        assert_eq!(titik_terbaik(&hasil(0.9), "Wonosari", None).unwrap().nama, "Wonosari");
        let baris = |nama: &str, lat: f64| json!({ "place_id": nama, "name": nama, "lat": lat, "lon": 107.6, "rank": { "confidence": 0, "match_type": "full_match" } });
        let hasil = json!({ "results": [baris("Kawah Upas", -6.8), baris("Kawah Putih", -7.1)] });
        assert_eq!(titik_terbaik(&hasil, "Kawah Putih, Bandung", Some((-6.92, 107.6))).unwrap().nama, "Kawah Putih");
        assert!(titik_terbaik(&hasil, "Kawah Putih", Some((-8.6, 115.2))).is_none());
    }
}
