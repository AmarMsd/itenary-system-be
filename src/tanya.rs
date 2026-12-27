//! Membaca pertanyaan dengan kata kunci. Dipakai bila Claude tidak tersedia.
use crate::data::{PATOKAN, Tempat};
use crate::geo::Titik;
use std::collections::HashMap;

#[derive(Debug, Default)]
pub struct Maksud {
    /// Bagian dari perjalanan beberapa hari, jadi diisi dari pagi sampai malam.
    pub sehari_penuh: bool,
    pub asal: Option<(String, Titik)>,
    pub tujuan: Vec<String>,
    pub hindari: Vec<String>,
    /// Keinginan sesuai urutan disebut, misalnya "makan" lalu "pantai".
    pub minat: Vec<String>,
    pub batas_menit: Option<i32>,
    pub dekat: bool,
    /// Daftar pilihan tanpa jenis tertentu, jadi wisata dan makan dibagi rata.
    pub campur: bool,
    /// Urutan yang diminta untuk tiap id tujuan atau minat. Yang tidak tercatat berarti 1.
    pub tahap: HashMap<String, i32>,
    /// Tambahan waktu jalan dari rute asli, 0,5 berarti 50% lebih lama dari perkiraan.
    pub lambat: f64,
    /// Jam matahari terbenam di tempat tujuan, dalam menit.
    pub terbenam: Option<i32>,
}

impl Maksud {
    pub fn tahap(&self, k: &str) -> i32 {
        let catat = |k: &str| self.tahap.get(k).copied().unwrap_or(1);
        // "Ke pantai terus lihat sunset" biasanya satu tempat, jadi tidak dipisah.
        let serempak = k == "pantai" && self.minat.iter().any(|m| m == "senja") && (catat("senja") - catat("pantai")).abs() == 1;
        catat(if serempak { "senja" } else { k })
    }

    pub fn berurut(&self) -> bool {
        let mut semua = self.tujuan.iter().chain(&self.minat).map(|k| self.tahap(k));
        semua.next().is_some_and(|awal| semua.any(|t| t != awal))
    }
}

const MINAT: &[(&str, &[&str])] = &[
    ("makan", &["makan", "lapar", "laper", "kuliner", "sarapan", "restoran", "restauran", "restaurant", "resto", "warung"]),
    ("gudeg", &["gudeg"]),
    ("sate", &["sate"]),
    ("soto", &["soto"]),
    ("mie", &["mie", "mi", "bakmi"]),
    ("vegetarian", &["vegetarian", "vegan", "jamur"]),
    ("kopi", &["kopi", "ngopi", "nongkrong", "kafe", "cafe"]),
    ("pantai", &["pantai", "laut"]),
    ("candi", &["candi"]),
    ("museum", &["museum"]),
    ("sejarah", &["sejarah", "budaya"]),
    ("alam", &["alam", "hutan", "gunung"]),
    ("sejuk", &["sejuk", "adem", "dingin"]),
    ("senja", &["senja", "sunset"]),
    ("belanja", &["belanja", "batik", "oleh"]),
    ("anak", &["anak", "keluarga"]),
];

/// Mencari tempat dari namanya: data contoh dulu, lalu patokan seperti Malioboro.
pub fn kenali<'a>(nama: &str, tempat: &'a [Tempat]) -> Option<(Option<&'a Tempat>, String, Titik)> {
    let bersih: String = nama.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let teks = format!(" {} ", bersih.split_whitespace().collect::<Vec<_>>().join(" "));
    let ada = |a: &str| teks.contains(&format!(" {a} "));
    let t = tempat.iter().find(|t| t.alias.iter().any(|a| ada(a))).map(|t| (Some(t), t.nama.clone(), (t.lat, t.lng)));
    t.or_else(|| kenali_patokan(nama).map(|(n, t)| (None, n, t)))
}

pub fn kenali_patokan(nama: &str) -> Option<(String, Titik)> {
    let teks = nama.to_lowercase();
    let teks = teks.trim();
    PATOKAN
        .iter()
        .find(|p| p.alias.iter().any(|a| teks == *a || teks == format!("jalan {a}")))
        .map(|p| (p.nama.to_string(), (p.lat, p.lng)))
}

const AWALAN_POSISI: &[&str] = &[
    "lagi di", "sedang di", "sekarang di", "posisi di", "berada di", "ada di", "sudah di", "udah di",
    "saya di", "aku di", "mulai di", "dari", "lagi di dekat", "lagi di sekitar",
];
const AWALAN_HINDARI: &[&str] = &["selain", "kecuali", "jangan", "jangan ke", "sudah ke", "udah ke", "pernah ke", "bukan"];

/// Hari yang dimaksud, dihitung dari hari ini (1 = Senin).
pub fn geser_hari(teks: &str, hari_ini: u32) -> u32 {
    const NAMA: [&str; 7] = ["senin", "selasa", "rabu", "kamis", "jumat", "sabtu", "minggu"];
    let teks = teks.to_lowercase();
    let kata: Vec<&str> = teks.split(|c: char| !c.is_alphanumeric()).filter(|k| !k.is_empty()).collect();
    for (i, k) in kata.iter().enumerate() {
        // "minggu" sering berarti pekan, jadi harus didahului "hari" atau "besok".
        let jelas = *k != "minggu" || (i > 0 && ["hari", "besok"].contains(&kata[i - 1]));
        if let Some(n) = NAMA.iter().position(|h| h == k).filter(|_| jelas) {
            return (n as u32 + 8 - hari_ini) % 7;
        }
    }
    if kata.contains(&"lusa") {
        2
    } else if kata.contains(&"besok") || kata.contains(&"besuk") {
        1
    } else {
        0
    }
}

/// "3 hari di Jogja" atau "2 malam". Bawaannya satu hari.
pub fn jumlah_hari(teks: &str) -> u32 {
    let teks = teks.to_lowercase();
    let kata: Vec<&str> = teks.split(|c: char| !c.is_alphanumeric()).filter(|k| !k.is_empty()).collect();
    let angka = |k: &str| match k {
        "satu" | "sehari" => Some(1),
        "dua" => Some(2),
        "tiga" => Some(3),
        "empat" => Some(4),
        "lima" => Some(5),
        k => k.parse::<u32>().ok(),
    };
    // "3 hari lagi" berarti berangkatnya nanti, bukan lamanya.
    let hari = (0..kata.len()).filter_map(|i| {
        let lagi = matches!(kata.get(i + 2), Some(&"lagi" | &"kemudian" | &"lalu"));
        let n = angka(kata[i])?;
        match kata.get(i + 1) {
            Some(&"hari") if !lagi => Some(n),
            Some(&"malam") if !lagi => Some(n + 1),
            _ => None,
        }
    });
    hari.max().unwrap_or(1).clamp(1, MAKS_HARI)
}

pub fn minta_viral(teks: &str) -> bool {
    const VIRAL: [&str; 8] = ["viral", "hits", "hitz", "ngetren", "trending", "populer", "kekinian", "fyp"];
    teks.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|k| VIRAL.contains(&k))
}

pub const MAKS_HARI: u32 = 5;

const SAMBUNG: &[&str] = &["terus", "trus", "lalu", "kemudian", "habis itu", "abis itu", "setelah itu"];

/// Membaca pertanyaan, lalu mencatat urutan dari kata sambung seperti "terus".
pub fn baca(teks: &str, tempat: &[Tempat]) -> Maksud {
    let mut m = baca_isi(teks, tempat);
    let bersih: String = teks.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let mut potong = format!(" {} ", bersih.split_whitespace().collect::<Vec<_>>().join(" "));
    for s in SAMBUNG {
        potong = potong.replace(&format!(" {s} "), " | ");
    }
    let mut tahap = 0;
    for bagian in potong.split('|') {
        let b = baca_isi(bagian, tempat);
        let baru: Vec<&String> =
            b.tujuan.iter().chain(&b.minat).filter(|k| (m.tujuan.contains(k) || m.minat.contains(k)) && !m.tahap.contains_key(*k)).collect();
        if !baru.is_empty() {
            tahap += 1;
            for k in baru {
                m.tahap.insert(k.clone(), tahap);
            }
        }
    }
    m
}

fn baca_isi(teks: &str, tempat: &[Tempat]) -> Maksud {
    let bersih: String = teks
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let kata: Vec<&str> = bersih.split_whitespace().collect();
    // Spasi di kedua ujung membuat pencarian selalu tepat pada batas kata.
    let mut sisa = format!(" {} ", kata.join(" "));
    let mut m = Maksud::default();

    // Alias terpanjang lebih dulu, supaya "stasiun tugu" tidak terbaca sebagai "tugu".
    let mut kamus: Vec<(String, Option<&Tempat>, &str, Titik)> = Vec::new();
    for t in tempat {
        kamus.extend(t.alias.iter().map(|a| (a.clone(), Some(t), t.nama.as_str(), (t.lat, t.lng))));
    }
    for p in PATOKAN {
        kamus.extend(p.alias.iter().map(|a| (a.to_string(), None, p.nama, (p.lat, p.lng))));
    }
    kamus.sort_by_key(|k| std::cmp::Reverse(k.0.len()));

    for (alias, t, nama, titik) in kamus {
        let cari = format!(" {alias} ");
        let Some(i) = sisa.find(&cari) else { continue };
        let sebelum = sisa[..i].to_string();
        let diawali = |daftar: &[&str]| daftar.iter().any(|a| sebelum.ends_with(&format!(" {a}")));
        if diawali(AWALAN_HINDARI) {
            m.hindari.extend(t.map(|t| t.id.clone()));
        } else if t.is_none() || diawali(AWALAN_POSISI) {
            if m.asal.is_none() {
                m.asal = Some((nama.to_string(), titik));
            }
        } else if let Some(t) = t
            && !m.tujuan.contains(&t.id)
        {
            m.tujuan.push(t.id.clone());
        }
        // Buang namanya supaya "Candi Prambanan" tidak ikut dihitung sebagai minat candi.
        sisa.replace_range(i..i + cari.len(), " | ");
    }
    for umum in ["candi |", "pantai |", "museum |", "sate |", "mie ayam bu |", "mie ayam |", "soto |", "gudeg |"] {
        sisa = sisa.replace(&format!(" {umum}"), " |");
    }

    let sisa_kata: Vec<&str> = sisa.split_whitespace().collect();
    for k in &sisa_kata {
        if let Some((minat, _)) = MINAT.iter().find(|(_, daftar)| daftar.contains(k))
            && !m.minat.iter().any(|x| x == minat)
        {
            m.minat.push(minat.to_string());
        }
    }
    // "makan sate" adalah satu keinginan, bukan dua.
    if m.minat.iter().any(|x| ["gudeg", "sate", "soto", "mie", "vegetarian"].contains(&x.as_str())) {
        m.minat.retain(|x| x != "makan");
    }

    // "3 jam" adalah durasi, "jam 3" bukan.
    m.batas_menit = kata.windows(2).enumerate().find_map(|(i, w)| {
        let n: i32 = w[0].parse().ok()?;
        (w[1] == "jam" && (1..=24).contains(&n) && (i == 0 || kata[i - 1] != "jam")).then_some(n * 60)
    });
    m.dekat = kata.iter().any(|k| ["dekat", "terdekat", "deket"].contains(k));
    m
}
