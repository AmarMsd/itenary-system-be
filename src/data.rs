//! Data contoh Jogja. Hasil Geoapify memakai bentuk `Tempat` yang sama.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Jenis {
    Wisata,
    Makan,
    Kopi,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tempat {
    pub id: String,
    pub nama: String,
    pub alias: Vec<String>,
    pub jenis: Jenis,
    pub tag: Vec<String>,
    pub lat: f64,
    pub lng: f64,
    pub buka: String,
    pub tutup: String,
    /// Hari libur, 1 = Senin sampai 7 = Minggu.
    pub libur: Vec<u32>,
    pub sumber_jam: String,
    pub sumber_titik: String,
    pub durasi: i32,
    pub bobot: f64,
    pub senja: bool,
    pub catatan: String,
    /// Jam dari Geoapify, menit sejak Senin 00.00. Kalau ada, `buka` dan `tutup` diabaikan.
    #[serde(skip)]
    pub jadwal: Option<Vec<(i32, i32)>>,
}

/// Titik yang bisa disebut sebagai posisi, tapi bukan tujuan.
pub struct Patokan {
    pub nama: &'static str,
    pub alias: &'static [&'static str],
    pub lat: f64,
    pub lng: f64,
}

pub const PATOKAN: &[Patokan] = &[
    Patokan { nama: "Malioboro", alias: &["malioboro"], lat: -7.79325, lng: 110.36578 },
    Patokan { nama: "Stasiun Tugu", alias: &["stasiun tugu", "stasiun yogyakarta", "stasiun jogja"], lat: -7.78925, lng: 110.36359 },
    Patokan { nama: "Tugu Jogja", alias: &["tugu jogja", "tugu pal putih", "tugu"], lat: -7.78291, lng: 110.36707 },
    Patokan { nama: "Bandara YIA", alias: &["yia", "bandara"], lat: -7.89742, lng: 110.0613 },
];

pub fn muat() -> Vec<Tempat> {
    serde_json::from_str(include_str!("../data/tempat.json")).expect("data/tempat.json tidak valid")
}

/// "08:30" menjadi menit sejak tengah malam. "24:00" diterima sebagai akhir hari.
pub fn menit(jam: &str) -> Option<i32> {
    let (j, m) = jam.split_once(':')?;
    let (j, m): (i32, i32) = (j.parse().ok()?, m.parse().ok()?);
    ((0..=24).contains(&j) && (0..60).contains(&m) && j * 60 + m <= 1440).then_some(j * 60 + m)
}

impl Tempat {
    /// Kunjungannya terganggu bila hujan.
    pub fn luar_ruang(&self) -> bool {
        const DALAM: [&str; 5] = ["museum", "belanja", "oleh-oleh", "pasar", "bangunan bersejarah"];
        self.jenis == Jenis::Wisata && !self.tag.iter().any(|t| DALAM.contains(&t.as_str()))
    }

    /// Jam tutup (menit) bila tempat buka sepanjang `dari..=sampai`.
    /// Menit boleh melewati 1440 untuk rencana yang menyeberang tengah malam.
    pub fn buka_selama(&self, dari: i32, sampai: i32, hari: u32) -> Option<i32> {
        self.rentang_buka(dari, sampai, hari).map(|(_, tutup)| tutup)
    }

    /// Seperti `buka_selama`, beserta jam bukanya.
    pub fn rentang_buka(&self, dari: i32, sampai: i32, hari: u32) -> Option<(i32, i32)> {
        if let Some(jadwal) = &self.jadwal {
            let awal_hari = (hari as i32 - 1) * 1440;
            return jadwal.iter().find_map(|(b, t)| {
                [-10080, 0, 10080].into_iter().find_map(|geser| {
                    let (b, t) = (b + geser - awal_hari, t + geser - awal_hari);
                    (dari >= b && sampai <= t).then_some((b, t))
                })
            });
        }
        let buka = menit(&self.buka)?;
        let mut tutup = menit(&self.tutup)?;
        if tutup <= buka {
            tutup += 1440;
        }
        // Coba jadwal kemarin, hari ini, dan besok.
        (-1..=1).find_map(|geser: i32| {
            let hari_jadwal = (hari as i32 - 1 + geser).rem_euclid(7) as u32 + 1;
            let (b, t) = (buka + geser * 1440, tutup + geser * 1440);
            (!self.libur.contains(&hari_jadwal) && dari >= b && sampai <= t).then_some((b, t))
        })
    }
}
