//! Menyusun urutan perhentian dari posisi, jam, dan maksud pertanyaan.
use crate::cuaca::Cuaca;
use crate::data::{Jenis, PATOKAN, Tempat};
use crate::geo::{self, Titik};
use crate::tanya::Maksud;
use serde::{Deserialize, Serialize};

const MAKS_PERHENTIAN: usize = 4;
/// Dari pagi sampai senja butuh lebih banyak perhentian supaya tidak lama menunggu.
const MAKS_PERHENTIAN_SEHARI: usize = 6;
const BATAS_BAWAAN: i32 = 8 * 60;
/// Lama satu hari dalam perjalanan beberapa hari.
const BATAS_SEHARI: i32 = 12 * 60;
/// Setelah ini rencana bawaan tidak lagi menambah perhentian.
const BATAS_MALAM: i32 = 23 * 60 + 30;
const MAKS_KM_SEKALI_JALAN: f64 = 35.0;
const MAKS_KM_DEKAT: f64 = 6.0;
const MAKS_PILIHAN: usize = 8;
/// Pilihan yang tutup sebelum sempat singgah selama ini tidak ditampilkan.
const MIN_SEMPAT: i32 = 30;
/// Dipakai bila lokasi tidak diketahui.
const TERBENAM_BAWAAN: i32 = 1070;
/// Tiba paling awal sekian menit sebelum matahari terbenam supaya masih disebut menjelang senja.
const SEBELUM_TERBENAM: i32 = 110;
/// Kunjungan senja berlangsung sampai sekian menit setelah matahari terbenam.
const SESUDAH_TERBENAM: i32 = 10;
const MAKS_TUNGGU_SENJA: i32 = 75;
const MAKS_TUNGGU_AKHIR: i32 = 480;
const JANGKAUAN_KM: f64 = 90.0;
/// Tempat tanpa jam buka dipakai hanya bila tidak ada yang lebih pasti.
const RAGU_JAM: f64 = 15.0;

#[derive(Debug, Serialize)]
pub struct Perhentian {
    pub id: String,
    pub nama: String,
    pub jenis: Jenis,
    pub lat: f64,
    pub lng: f64,
    pub km: f64,
    pub km_kumulatif: f64,
    pub menit: i32,
    /// Jeda di tempat sebelumnya supaya tiba menjelang senja.
    pub tunggu: i32,
    pub durasi: i32,
    /// Matahari terbenam yang dikejar di tempat ini.
    #[serde(skip)]
    terbenam: Option<i32>,
    pub derajat: f64,
    pub arah: &'static str,
    pub tiba: String,
    pub berangkat: String,
    pub tutup: Option<String>,
    pub jam_perkiraan: bool,
    pub jam_tidak_ada: bool,
    pub alasan: String,
    #[serde(skip)]
    alasan_utama: String,
    pub catatan: String,
    /// Halaman web yang menyebut tempat ini viral.
    pub sumber_web: Option<String>,
    /// Titiknya hanya perkiraan dari nama jalan, jadi navigasi memakai `tujuan_maps`.
    pub lokasi_perkiraan: bool,
    /// Nama dan alamat untuk dicari Google Maps.
    pub tujuan_maps: Option<String>,
    /// Jam buka dan tutup dalam menit sejak awal hari berangkat, untuk menyusun ulang di jalan.
    pub buka_menit: Option<i32>,
    pub tutup_menit: Option<i32>,
    #[serde(skip)]
    pub tiba_menit: i32,
    pub luar_ruang: bool,
    pub cuaca: Option<Cuaca>,
}

/// Perjalanan kembali ke penginapan.
#[derive(Clone, Debug, Serialize)]
pub struct Pulang {
    pub nama: String,
    pub lat: f64,
    pub lng: f64,
    pub km: f64,
    pub menit: i32,
    pub tiba: String,
}

/// Tempat dari web yang belum ditemukan di peta.
#[derive(Clone, Debug, Serialize)]
pub struct TanpaTitik {
    pub nama: String,
    pub catatan: String,
    pub sumber_web: String,
    pub maps_url: String,
}

#[derive(Debug, Serialize)]
pub struct Rencana {
    /// YYYY-MM-DD
    pub tanggal: String,
    pub pulang: Option<Pulang>,
    /// Keinginan yang belum terpenuhi, untuk dicoba lagi di hari berikutnya.
    #[serde(skip)]
    pub belum: Vec<String>,
    #[serde(skip)]
    pub selesai_menit: i32,
    /// true bila `perhentian` adalah daftar untuk dipilih, masing-masing dihitung dari titik awal.
    pub pilihan: bool,
    pub tanpa_titik: Vec<TanpaTitik>,
    pub asal: Asal,
    pub mulai: String,
    pub selesai: String,
    pub total_km: f64,
    pub total_menit_jalan: i32,
    pub perhentian: Vec<Perhentian>,
    pub peringatan: Vec<String>,
    pub maps_url: String,
    /// Titik jalan [lat, lng], kosong bila hanya perkiraan garis lurus.
    pub garis: Option<Vec<[f64; 2]>>,
    /// Hari berangkat bila bukan hari ini, misalnya "Selasa 29 Desember".
    pub hari_berangkat: Option<String>,
    /// "geoapify" atau "contoh"
    pub sumber: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct Asal {
    pub nama: String,
    pub lat: f64,
    pub lng: f64,
    pub dari_gps: bool,
}

pub fn jam(menit: i32) -> String {
    let m = menit.rem_euclid(1440);
    format!("{:02}.{:02}", m / 60, m % 60)
}

pub fn dalam_jangkauan(t: Titik) -> bool {
    geo::km_lurus((-7.78291, 110.36707), t) <= JANGKAUAN_KM
}

pub fn asal_gps(t: Titik) -> Asal {
    let nama = PATOKAN
        .iter()
        .map(|p| (geo::km_lurus(t, (p.lat, p.lng)), p.nama))
        .filter(|(km, _)| *km < 0.7)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or("Lokasimu sekarang".to_string(), |(_, n)| format!("Dekat {n}"));
    Asal { nama, lat: t.0, lng: t.1, dari_gps: true }
}

fn waktu_makan(m: i32) -> Option<&'static str> {
    match m.rem_euclid(1440) {
        360..=570 => Some("sarapan"),
        660..=840 => Some("makan siang"),
        1050..=1290 => Some("makan malam"),
        _ => None,
    }
}

fn cocok(t: &Tempat, minat: &str) -> bool {
    match minat {
        "makan" => t.jenis == Jenis::Makan,
        "kopi" => t.jenis == Jenis::Kopi,
        m => t.tag.iter().any(|x| x == m),
    }
}

fn ingin(m: &Maksud, minat: &str) -> bool {
    m.minat.iter().any(|x| x == minat)
}

struct Calon<'a> {
    t: &'a Tempat,
    nilai: f64,
    km: f64,
    menit: i32,
    tunggu: i32,
    durasi: i32,
    terbenam: Option<i32>,
    buka: i32,
    tutup: i32,
    minat: Option<String>,
}

/// Mengikuti urutan yang diminta, kecuali urutan lain memenuhi lebih banyak permintaan.
pub fn susun(asal: Asal, mulai: i32, hari: u32, maksud: &Maksud, lewati: &[String], tempat: &[Tempat]) -> Rencana {
    let (rencana, gagal) = susun_urut(asal.clone(), mulai, hari, maksud, lewati, tempat, maksud.berurut());
    if maksud.berurut() && gagal > 0 {
        let (mut bebas, gagal_bebas) = susun_urut(asal, mulai, hari, maksud, lewati, tempat, false);
        if gagal_bebas < gagal {
            bebas.peringatan.insert(0, "Urutannya diubah supaya semua sempat dan masih buka".into());
            return bebas;
        }
    }
    rencana
}

/// Mengembalikan rencana dan jumlah permintaan yang tidak terpenuhi.
fn susun_urut(
    asal: Asal,
    mulai: i32,
    hari: u32,
    maksud: &Maksud,
    lewati: &[String],
    tempat: &[Tempat],
    urut: bool,
) -> (Rencana, usize) {
    let titik_asal = (asal.lat, asal.lng);
    let terbenam = maksud.terbenam.unwrap_or(TERBENAM_BAWAAN);
    let senja = terbenam - SEBELUM_TERBENAM..=terbenam;
    let akhir = match maksud.batas_menit {
        Some(b) => mulai + b,
        // Kalau minta senja, hari tidak boleh berakhir sebelum matahari terbenam.
        None if ingin(maksud, "senja") && mulai <= *senja.end() => (mulai + BATAS_BAWAAN).clamp(terbenam + 150, BATAS_MALAM),
        None if maksud.sehari_penuh => (mulai + BATAS_SEHARI).min(BATAS_MALAM),
        None => (mulai + BATAS_BAWAAN).min(BATAS_MALAM.max(mulai + 120)),
    };

    let (mut posisi, mut waktu) = (titik_asal, mulai);
    let mut sisa_tujuan: Vec<&String> = maksud.tujuan.iter().filter(|id| !lewati.contains(id)).collect();
    let mut sisa_minat = maksud.minat.clone();
    let mut dipilih: Vec<&Tempat> = Vec::new();
    let mut makan_terakhir: Option<i32> = None;
    let mut hasil: Vec<Perhentian> = Vec::new();
    let (mut total_km, mut total_menit) = (0.0, 0);

    let sehari = (maksud.sehari_penuh || ingin(maksud, "senja")) && mulai < 11 * 60;
    let tahap = |k: &str| if urut { maksud.tahap(k) } else { 1 };
    // Permintaan yang tidak bisa dipenuhi pada gilirannya, supaya tahap berikutnya tetap jalan.
    let (mut gagal_tujuan, mut gagal_minat): (Vec<&String>, Vec<String>) = Default::default();
    let mut sabar = false;
    let maks = if sehari { MAKS_PERHENTIAN_SEHARI } else { MAKS_PERHENTIAN };
    while hasil.len() < maks {
        // Selama senja masih bisa dikejar, tempat terakhir disimpan untuknya.
        let kini = sisa_tujuan.iter().map(|k| tahap(k)).chain(sisa_minat.iter().map(|k| tahap(k))).min();
        let giliran = |k: &str| kini == Some(tahap(k));
        let kejar_senja = sisa_minat.iter().any(|m| m == "senja" && giliran(m)) && waktu < *senja.end();
        let butuh = if urut {
            let gabung = sisa_minat.len() > 1 && sisa_minat.iter().any(|m| m == "senja") && sisa_minat.iter().any(|m| m == "pantai");
            sisa_tujuan.len() + sisa_minat.len() - gabung as usize
        } else {
            1
        };
        let slot_terakhir = hasil.len() + butuh.max(1) >= maks;
        let maks_tunggu = if slot_terakhir || sabar { MAKS_TUNGGU_AKHIR } else { MAKS_TUNGGU_SENJA };
        let terbaik = tempat
            .iter()
            .filter(|t| !lewati.contains(&t.id) && !maksud.hindari.contains(&t.id))
            .filter(|t| !dipilih.iter().any(|d| d.id == t.id))
            // Jangan menyarankan tempat yang sedang ditempati.
            .filter(|t| geo::km_lurus(titik_asal, (t.lat, t.lng)) > 0.05 || maksud.tujuan.contains(&t.id))
            .filter_map(|t| {
                let km = geo::km_jalan(posisi, (t.lat, t.lng));
                let menit_dasar = geo::menit_jalan(km);
                let menit = (menit_dasar as f64 * (1.0 + maksud.lambat)).ceil() as i32;
                // Bila minta senja, geser keberangkatan supaya tidak tiba kesiangan.
                let ingin_senja = t.senja && sisa_minat.iter().any(|m| m == "senja" && giliran(m));
                let kurang = mulai_senja(terbenam, t.durasi) - (waktu + menit);
                let tunggu = if ingin_senja && !hasil.is_empty() && (1..=maks_tunggu).contains(&kurang) { kurang } else { 0 };
                let tiba = waktu + tunggu + menit;
                let saat_senja = senja.contains(&tiba.rem_euclid(1440));
                let terbenam_di_sini = (ingin_senja && saat_senja).then_some(terbenam);
                let durasi = lama_kunjungan(t, tiba, terbenam_di_sini);
                let pergi = tiba + durasi;
                if pergi > akhir {
                    return None;
                }
                let (buka, tutup) = t.rentang_buka(tiba, pergi, hari)?;
                let tujuan = sisa_tujuan.iter().any(|id| **id == t.id && giliran(id));
                // Tempat senja disimpan sampai jamnya tiba.
                let menunda = kejar_senja && !(t.senja && saat_senja);
                let cocok_minat: Vec<String> = if menunda && t.jenis == Jenis::Wisata {
                    Vec::new()
                } else {
                    sisa_minat.iter().filter(|m| giliran(m) && cocok(t, m)).cloned().collect()
                };
                let diminta = tujuan || (urut && !cocok_minat.is_empty());
                if menunda && slot_terakhir && !diminta {
                    return None;
                }
                if urut && kini.is_some() && !diminta {
                    // Selingan hanya untuk mengisi waktu sebelum senja, dan tidak boleh mendahului permintaan lain.
                    let mendahului = sisa_tujuan.contains(&&t.id) || sisa_minat.iter().any(|m| cocok(t, m));
                    if !menunda || mendahului {
                        return None;
                    }
                }
                let minat = cocok_minat.first().cloned();
                if maksud.dekat && !tujuan && km > MAKS_KM_DEKAT {
                    return None;
                }
                if !tujuan && minat.is_none() && km > MAKS_KM_SEKALI_JALAN {
                    return None;
                }

                let mut nilai = t.bobot * 2.0 - menit_dasar as f64 * 0.6;
                if t.sumber_jam == "tidak_ada" {
                    nilai -= RAGU_JAM;
                }
                if tujuan {
                    nilai += 300.0;
                }
                nilai += 70.0 * cocok_minat.len() as f64;
                let jam_tiba = tiba.rem_euclid(1440);
                match t.jenis {
                    Jenis::Makan => {
                        let kenyang = makan_terakhir.is_some_and(|m| tiba - m < 210);
                        nilai += if waktu_makan(tiba).is_some() && !kenyang { 35.0 } else { -60.0 };
                    }
                    Jenis::Kopi => {
                        let sudah = dipilih.iter().any(|d| d.jenis == Jenis::Kopi);
                        nilai += if sudah { -80.0 } else if jam_tiba >= 1200 { 10.0 } else { -25.0 };
                    }
                    Jenis::Wisata => {
                        let mirip = dipilih.iter().filter(|d| d.tag.iter().any(|x| t.tag.contains(x))).count();
                        nilai -= 12.0 * mirip as f64;
                        if t.senja {
                            nilai += if saat_senja { 25.0 } else { -8.0 };
                        }
                    }
                }
                (nilai > -20.0 || (urut && diminta)).then_some(Calon { t, nilai, km, menit, tunggu, durasi, terbenam: terbenam_di_sini, buka, tutup, minat })
            })
            .max_by(|a, b| a.nilai.total_cmp(&b.nilai));

        let Some(c) = terbaik else {
            if !urut || kini.is_none() {
                break;
            }
            if kejar_senja && !sabar {
                sabar = true;
                continue;
            }
            gagal_tujuan.extend(sisa_tujuan.extract_if(.., |k| kini == Some(tahap(k))));
            gagal_minat.extend(sisa_minat.extract_if(.., |k| kini == Some(tahap(k))));
            sabar = false;
            continue;
        };
        sabar = false;
        let tiba = waktu + c.tunggu + c.menit;
        let pergi = tiba + c.durasi;
        if let Some(sebelum) = hasil.last_mut() {
            sebelum.berangkat = jam(waktu + c.tunggu);
        }
        let tujuan = maksud.tujuan.contains(&c.t.id);
        let dari = hasil.last().map_or(asal.nama.as_str(), |p| p.nama.as_str());
        let titik = (c.t.lat, c.t.lng);
        let utama = alasan_utama(&c, tujuan, tiba, senja.contains(&tiba.rem_euclid(1440)));
        let derajat = geo::derajat(posisi, titik);
        total_km += c.km;
        total_menit += c.menit;
        let selalu_buka = c.t.buka == "00:00" && c.t.tutup == "24:00";

        hasil.push(Perhentian {
            id: c.t.id.clone(),
            nama: c.t.nama.clone(),
            jenis: c.t.jenis,
            lat: c.t.lat,
            lng: c.t.lng,
            km: bulat(c.km),
            km_kumulatif: bulat(total_km),
            menit: c.menit,
            tunggu: c.tunggu,
            durasi: c.durasi,
            terbenam: c.terbenam,
            derajat: derajat.round(),
            arah: geo::arah(derajat),
            tiba: jam(tiba),
            berangkat: jam(pergi),
            tutup: (!selalu_buka).then(|| jam(c.tutup)),
            jam_perkiraan: c.t.sumber_jam == "perkiraan",
            jam_tidak_ada: c.t.sumber_jam == "tidak_ada",
            alasan: lengkapi(&utama, c.menit, dari),
            alasan_utama: utama,
            catatan: c.t.catatan.clone(),
            sumber_web: None,
            lokasi_perkiraan: false,
            tujuan_maps: None,
            buka_menit: (c.t.sumber_jam != "tidak_ada").then_some(c.buka),
            tutup_menit: (c.t.sumber_jam != "tidak_ada").then_some(c.tutup),
            tiba_menit: tiba,
            luar_ruang: c.t.luar_ruang(),
            cuaca: None,
        });

        sisa_tujuan.retain(|id| **id != c.t.id);
        sisa_minat.retain(|m| !cocok(c.t, m) || kini != Some(tahap(m)) || (m == "senja" && !senja.contains(&tiba.rem_euclid(1440))));
        if c.t.jenis == Jenis::Makan {
            makan_terakhir = Some(tiba);
        }
        dipilih.push(c.t);
        (posisi, waktu) = (titik, pergi);
    }

    sisa_tujuan.extend(gagal_tujuan);
    sisa_minat.extend(gagal_minat);
    let gagal = sisa_tujuan.len() + sisa_minat.len();
    let mut peringatan: Vec<String> = sisa_tujuan
        .iter()
        .filter_map(|id| tempat.iter().find(|t| &&t.id == id))
        .map(|t| format!("{} tidak masuk rencana karena tutup atau waktunya tidak cukup", t.nama))
        .collect();
    if !hasil.is_empty() {
        peringatan.extend(sisa_minat.iter().map(|m| format!("Tidak ada pilihan {m} yang buka dan cukup waktu")));
    }

    let rencana = Rencana {
        tanggal: String::new(),
        pulang: None,
        belum: sisa_minat,
        selesai_menit: waktu,
        pilihan: false,
        tanpa_titik: vec![],
        garis: None,
        hari_berangkat: None,
        sumber: "contoh",
        maps_url: maps_url(titik_asal, &hasil),
        mulai: jam(mulai),
        selesai: jam(waktu),
        total_km: bulat(total_km),
        total_menit_jalan: total_menit,
        perhentian: hasil,
        peringatan,
        asal,
    };
    (rencana, gagal)
}

/// Daftar tempat yang sesuai permintaan, bukan rangkaian. Yang tutup saat tiba tidak ditampilkan,
/// sedangkan yang jamnya tidak diketahui tetap ditampilkan dengan keterangan.
pub fn pilih(asal: Asal, mulai: i32, hari: u32, maksud: &Maksud, lewati: &[String], tempat: &[Tempat]) -> Rencana {
    let titik_asal = (asal.lat, asal.lng);
    let mut calon: Vec<(f64, Perhentian)> = tempat
        .iter()
        .filter(|t| !lewati.contains(&t.id) && !maksud.hindari.contains(&t.id))
        .filter(|t| maksud.minat.is_empty() || maksud.minat.iter().any(|m| cocok(t, m)))
        .filter_map(|t| {
            let km = geo::km_jalan(titik_asal, (t.lat, t.lng));
            let menit = geo::menit_jalan(km);
            let tiba = mulai + menit;
            let rentang = t.rentang_buka(tiba, tiba + MIN_SEMPAT, hari);
            let tutup = rentang.map(|(_, t)| t);
            let tak_pasti = t.sumber_jam == "tidak_ada";
            if tutup.is_none() && !tak_pasti {
                return None;
            }
            let derajat = geo::derajat(titik_asal, (t.lat, t.lng));
            let selalu_buka = t.buka == "00:00" && t.tutup == "24:00";
            // "Terdekat" berarti jarak yang menentukan. Selain itu, tempat yang lebih dikenal boleh sedikit lebih jauh.
            let urutan = if maksud.dekat { km } else { km - t.bobot };
            let p = Perhentian {
                id: t.id.clone(),
                nama: t.nama.clone(),
                jenis: t.jenis,
                lat: t.lat,
                lng: t.lng,
                km: bulat(km),
                km_kumulatif: bulat(km),
                menit,
                tunggu: 0,
                durasi: t.durasi,
                terbenam: None,
                derajat: derajat.round(),
                arah: geo::arah(derajat),
                tiba: jam(tiba),
                berangkat: jam(tiba + t.durasi),
                tutup: tutup.filter(|_| !selalu_buka && !tak_pasti).map(jam),
                jam_perkiraan: t.sumber_jam == "perkiraan",
                jam_tidak_ada: tak_pasti,
                alasan: lengkapi(t.catatan.trim_end_matches('.'), menit, &asal.nama),
                alasan_utama: String::new(),
                catatan: t.catatan.clone(),
                sumber_web: None,
                lokasi_perkiraan: t.sumber_titik == "alamat",
                tujuan_maps: None,
                buka_menit: rentang.filter(|_| !tak_pasti).map(|(b, _)| b),
                tutup_menit: tutup.filter(|_| !tak_pasti),
                tiba_menit: tiba,
                luar_ruang: t.luar_ruang(),
                cuaca: None,
            };
            Some((urutan, p))
        })
        .collect();
    calon.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut perhentian: Vec<Perhentian> = Vec::new();
    for (_, p) in calon {
        // Tanpa jenis yang diminta, warung terdekat tidak boleh memenuhi seluruh daftar.
        let sejenis = perhentian.iter().filter(|x| (x.jenis == Jenis::Wisata) == (p.jenis == Jenis::Wisata)).count();
        if perhentian.len() < MAKS_PILIHAN && (!maksud.minat.is_empty() || !maksud.campur || sejenis < MAKS_PILIHAN / 2) {
            perhentian.push(p);
        }
    }
    Rencana {
        tanggal: String::new(),
        pulang: None,
        belum: vec![],
        selesai_menit: mulai,
        pilihan: true,
        tanpa_titik: vec![],
        garis: None,
        hari_berangkat: None,
        sumber: "contoh",
        maps_url: String::new(),
        mulai: jam(mulai),
        selesai: jam(mulai),
        total_km: 0.0,
        total_menit_jalan: 0,
        perhentian,
        peringatan: vec![],
        asal,
    }
}

impl Rencana {
    /// Mengganti perkiraan dengan jarak dan waktu sebenarnya, lalu menghitung ulang jamnya.
    /// Mengembalikan id tempat yang ternyata tutup sebelum kunjungan selesai.
    pub fn pakai_rute(&mut self, ruas: &[(f64, i32)], garis: Vec<[f64; 2]>, mulai: i32, hari: u32, tempat: &[Tempat]) -> Vec<String> {
        let mut keburu_tutup = Vec::new();
        let (mut waktu, mut total_km, mut total_menit) = (mulai, 0.0, 0);
        let mut dari = self.asal.nama.clone();
        for i in 0..self.perhentian.len().min(ruas.len()) {
            let (km, menit) = ruas[i];
            let Some(t) = tempat.iter().find(|t| t.id == self.perhentian[i].id) else { continue };
            let tunggu = match self.perhentian[i].terbenam {
                Some(s) if i > 0 => (mulai_senja(s, t.durasi) - waktu - menit).max(0),
                _ => 0,
            };
            if i > 0 {
                self.perhentian[i - 1].berangkat = jam(waktu + tunggu);
            }
            total_km += km;
            total_menit += menit;
            let p = &mut self.perhentian[i];
            let tiba = waktu + tunggu + menit;
            p.durasi = lama_kunjungan(t, tiba, p.terbenam);
            waktu = tiba + p.durasi;
            (p.km, p.km_kumulatif, p.menit, p.tunggu) = (bulat(km), bulat(total_km), menit, tunggu);
            (p.tiba, p.berangkat, p.tiba_menit) = (jam(tiba), jam(waktu), tiba);
            p.alasan = lengkapi(&p.alasan_utama, menit, &dari);
            dari = p.nama.clone();
            if t.sumber_jam != "tidak_ada" && t.buka_selama(tiba, waktu, hari).is_none() {
                keburu_tutup.push(p.id.clone());
                self.peringatan.push(format!("{} bisa tutup sebelum kunjunganmu selesai", p.nama));
            }
        }
        self.selesai = jam(waktu);
        self.selesai_menit = waktu;
        self.total_km = bulat(total_km);
        self.total_menit_jalan = total_menit;
        self.garis = Some(garis);
        keburu_tutup
    }

    /// Menutup hari dengan kembali ke penginapan.
    pub fn pasang_pulang(&mut self, ke: &Asal, km: f64, menit: i32) {
        self.selesai_menit += menit;
        self.selesai = jam(self.selesai_menit);
        self.total_km = bulat(self.total_km + km);
        self.total_menit_jalan += menit;
        self.pulang = Some(Pulang { nama: ke.nama.clone(), lat: ke.lat, lng: ke.lng, km: bulat(km), menit, tiba: self.selesai.clone() });
        let mut titik: Vec<Titik> = self.perhentian.iter().map(|p| (p.lat, p.lng)).collect();
        titik.push((ke.lat, ke.lng));
        self.maps_url = maps_url_titik((self.asal.lat, self.asal.lng), &titik);
    }

    pub fn perkirakan_pulang(&mut self, ke: &Asal) {
        let dari = self.perhentian.last().map_or((self.asal.lat, self.asal.lng), |p| (p.lat, p.lng));
        let km = geo::km_jalan(dari, (ke.lat, ke.lng));
        self.pasang_pulang(ke, km, geo::menit_jalan(km));
    }
}

/// Perhentian yang belum didatangi saat rencana disusun ulang di jalan.
#[derive(Clone, Debug, Deserialize)]
pub struct Sisa {
    pub id: String,
    pub lat: f64,
    pub lng: f64,
    pub durasi: i32,
    pub buka: Option<i32>,
    pub tutup: Option<i32>,
}

impl Sisa {
    fn sempat(&self, tiba: i32) -> bool {
        self.buka.is_none_or(|b| tiba >= b) && self.tutup.is_none_or(|t| tiba + self.durasi.min(MIN_SEMPAT) <= t)
    }
}

/// Urutan semula dipertahankan, kecuali urutan lain membuat lebih banyak tempat masih buka.
pub fn urutkan_sisa(dari: Titik, mulai: i32, sisa: &[Sisa]) -> Vec<usize> {
    let nilai = |urutan: &[usize]| {
        let (mut posisi, mut waktu, mut telat) = (dari, mulai, 0);
        for &i in urutan {
            let s = &sisa[i];
            waktu += geo::menit_jalan(geo::km_jalan(posisi, (s.lat, s.lng)));
            telat += !s.sempat(waktu) as i32;
            waktu += s.durasi;
            posisi = (s.lat, s.lng);
        }
        (telat, waktu)
    };
    let semula: Vec<usize> = (0..sisa.len()).collect();
    let awal = nilai(&semula);
    // 7 perhentian berarti 5.040 urutan, masih seketika.
    if awal.0 == 0 || sisa.len() > 7 {
        return semula;
    }
    let mut terbaik = (awal, semula.clone());
    acak_urutan(&mut semula.clone(), 0, &mut |u| {
        let n = nilai(u);
        if n.0 < terbaik.0.0 || (n.0 == terbaik.0.0 && terbaik.1 != semula && n.1 < terbaik.0.1) {
            terbaik = (n, u.to_vec());
        }
    });
    terbaik.1
}

fn acak_urutan(u: &mut [usize], i: usize, f: &mut impl FnMut(&[usize])) {
    if i == u.len() {
        return f(u);
    }
    for j in i..u.len() {
        u.swap(i, j);
        acak_urutan(u, i + 1, f);
        u.swap(i, j);
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Baru {
    pub id: String,
    pub km: f64,
    pub menit: i32,
    pub tiba: String,
    pub berangkat: String,
    /// false bila sudah tutup atau hampir tutup saat tiba.
    pub sempat: bool,
}

/// Jam baru untuk `sisa` yang sudah berurutan.
pub fn jadwal_sisa(mulai: i32, sisa: &[&Sisa], ruas: &[(f64, i32)]) -> Vec<Baru> {
    let mut waktu = mulai;
    sisa.iter()
        .zip(ruas)
        .map(|(s, (km, menit))| {
            let tiba = waktu + menit;
            waktu = tiba + s.durasi;
            Baru { id: s.id.clone(), km: bulat(*km), menit: *menit, tiba: jam(tiba), berangkat: jam(waktu), sempat: s.sempat(tiba) }
        })
        .collect()
}

fn bulat(km: f64) -> f64 {
    (km * 10.0).round() / 10.0
}

/// Waktu tiba yang pas supaya kunjungan selesai setelah matahari terbenam.
fn mulai_senja(terbenam: i32, durasi: i32) -> i32 {
    (terbenam + SESUDAH_TERBENAM - durasi).max(terbenam - SEBELUM_TERBENAM)
}

fn lama_kunjungan(t: &Tempat, tiba: i32, terbenam: Option<i32>) -> i32 {
    terbenam.map_or(t.durasi, |s| t.durasi.max(s + SESUDAH_TERBENAM - tiba.rem_euclid(1440)))
}

fn alasan_utama(c: &Calon, tujuan: bool, tiba: i32, saat_senja: bool) -> String {
    if tujuan {
        "Kamu menyebut tempat ini".to_string()
    } else if let Some(m) = &c.minat {
        format!("Sesuai keinginanmu soal {m}")
    } else if c.t.sumber_jam == "tidak_ada" {
        "Jam bukanya perlu dicek dulu".to_string()
    } else if c.t.jenis == Jenis::Makan {
        format!("Pas untuk {}", waktu_makan(tiba).unwrap_or("makan"))
    } else if c.t.senja && saat_senja {
        "Kamu tiba menjelang senja".to_string()
    } else if c.tutup - tiba <= 240 && c.tutup.rem_euclid(1440) <= 1080 {
        format!("Didahulukan karena tutup {}", jam(c.tutup))
    } else {
        "Masih buka saat kamu tiba".to_string()
    }
}

fn lengkapi(utama: &str, menit: i32, dari: &str) -> String {
    format!("{utama}, {menit} menit dari {}", dari.replacen("Dekat ", "", 1).replace("Lokasimu", "lokasimu"))
}

/// Pencarian Google Maps dari nama dan alamat.
pub fn cari_maps(teks: &str) -> String {
    let isi: String = teks
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    format!("https://www.google.com/maps/search/?api=1&query={isi}")
}

/// Tautan resmi Google Maps, tidak butuh API key.
fn maps_url(asal: Titik, hasil: &[Perhentian]) -> String {
    maps_url_titik(asal, &hasil.iter().map(|p| (p.lat, p.lng)).collect::<Vec<_>>())
}

fn maps_url_titik(asal: Titik, titik: &[Titik]) -> String {
    let Some((akhir, antara)) = titik.split_last() else { return String::new() };
    let mut url = format!(
        "https://www.google.com/maps/dir/?api=1&travelmode=driving&origin={},{}&destination={},{}",
        asal.0, asal.1, akhir.0, akhir.1
    );
    if !antara.is_empty() {
        let w: Vec<String> = antara.iter().map(|p| format!("{},{}", p.0, p.1)).collect();
        url += &format!("&waypoints={}", w.join("%7C"));
    }
    url
}
