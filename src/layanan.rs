//! Menggabungkan Claude, Geoapify, dan data contoh. Setiap layanan yang gagal punya cadangan.
use crate::aktivitas::Pelapor;
use crate::cuaca::{self, Peramal};
use crate::simpan::{StatusTempat, TempatSimpan};
use crate::claude::{Bacaan, Bentuk, Claude, Kategori, Keinginan, TempatViral, Tujuan};
use crate::data::{self, Jenis, Tempat};
use crate::geo::{self, Titik};
use crate::geoapify::{self, Cari, Geoapify, Rute};
use crate::kuota::{Kuota, Layanan};
use crate::rencana::{self, Asal, Rencana, Sisa, TanpaTitik};
use crate::tanya::{self, Maksud};
use chrono::{Datelike, Days, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, hash::Hash, sync::Mutex};

/// Paket gratis Geoapify menerima 5 permintaan per detik.
const MAKS_PENCARIAN: usize = 4;
/// Tiap penyusunan ulang memakai paling banyak 5 kredit rute.
const MAKS_SUSUN: usize = 4;
const KM_BAGIAN: f64 = 0.2;
const MAKS_HARI_KE_DEPAN: i64 = 60;
/// GPS di luar jarak ini berarti pengguna merencanakan kota lain.
const KM_KOTA: f64 = 45.0;
/// Pencarian viral membaca beberapa halaman web, jadi biayanya jauh di atas membaca pertanyaan.
const HARGA_VIRAL: u32 = 5;
const KM_VIRAL_DEKAT: f64 = 15.0;
const JOGJA: Titik = (-7.7932, 110.3658);

pub struct Aplikasi {
    pub contoh: Vec<Tempat>,
    pub claude: Option<Claude>,
    pub geoapify: Option<Geoapify>,
    pub kuota: Kuota,
    pub ingatan: Ingatan,
    pub peramal: Peramal,
    pub keadaan: Keadaan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pihak {
    Claude,
    Peta,
    Cuaca,
    Simpanan,
}

/// Galat terakhir tiap layanan, kosong bila panggilan terakhirnya berhasil.
#[derive(Default)]
pub struct Keadaan(Mutex<HashMap<Pihak, String>>);

impl Keadaan {
    pub fn catat(&self, pihak: Pihak, galat: Option<&str>) {
        let mut k = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match galat {
            Some(g) => k.insert(pihak, g.to_string()),
            None => k.remove(&pihak),
        };
    }
    pub fn galat(&self, pihak: Pihak) -> Option<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(&pihak).cloned()
    }
}

/// Jawaban yang sudah dibayar, supaya tombol Lewati tidak menagih lagi.
#[derive(Default)]
pub struct Ingatan {
    bacaan: Simpanan<String, Bacaan>,
    pencarian: Simpanan<(Cari, String), Vec<Tempat>>,
    titik: Simpanan<String, Option<Tempat>>,
    rute: Simpanan<String, Rute>,
    daerah: Simpanan<String, Option<String>>,
    viral: Simpanan<String, Vec<(TempatViral, Option<Tempat>)>>,
}

struct Simpanan<K, V>(Mutex<HashMap<K, V>>);

impl<K, V> Default for Simpanan<K, V> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K: Eq + Hash, V: Clone> Simpanan<K, V> {
    fn ambil(&self, k: &K) -> Option<V> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(k).cloned()
    }
    fn simpan(&self, k: K, v: V) {
        let mut isi = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if isi.len() >= 200 {
            isi.clear();
        }
        isi.insert(k, v);
    }
}

pub struct Galat {
    pub kode: &'static str,
    pub pesan: String,
}

#[derive(Clone)]
pub struct Permintaan<'a> {
    pub pertanyaan: &'a str,
    pub lokasi: Option<Titik>,
    /// GPS sudah dicoba dan gagal, jadi pusat kota boleh dipakai.
    pub tanpa_gps: bool,
    pub jam_mulai: Option<i32>,
    pub lewati: Vec<String>,
    pub kini: i32,
    /// Hari ini.
    pub tanggal: NaiveDate,
    /// Lama perjalanan. Kosong berarti dibaca dari pertanyaan.
    pub hari: Option<u32>,
    /// Tempat pulang tiap malam, sekaligus titik berangkat hari berikutnya.
    pub penginapan: Option<Asal>,
    pub hindari_hujan: bool,
    pub tersimpan: &'a [TempatSimpan],
    pub pelapor: &'a Pelapor,
    /// Diisi untuk hari kedua dan seterusnya.
    pub asal_tetap: Option<Asal>,
    pub awalan: String,
}

impl Permintaan<'_> {
    fn lapor(&self, teks: &str) {
        let teks = if self.awalan.is_empty() { teks.to_string() } else { format!("{}{}", self.awalan, teks.to_lowercase()) };
        self.pelapor.mulai(teks);
    }
}

struct Waktu {
    mulai: i32,
    /// 1 = Senin sampai 7 = Minggu, pada hari berangkat.
    hari: u32,
    /// Hari ke berapa dalam setahun, untuk jam matahari terbenam.
    hari_ke: u32,
    tanggal: NaiveDate,
}

fn galat(kode: &'static str, pesan: impl Into<String>) -> Galat {
    Galat { kode, pesan: pesan.into() }
}

fn galat_peta(pesan: String) -> Galat {
    galat("peta", pesan)
}

fn butuh_lokasi() -> Galat {
    galat("butuh_lokasi", "Posisimu belum diketahui. Izinkan GPS atau tulis tempatnya, misalnya \"saya di Malioboro\"")
}

const HARI: [&str; 7] = ["Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu"];
const BULAN: [&str; 12] =
    ["Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember"];

fn di_jogja(teks: &str) -> bool {
    let teks = teks.to_lowercase();
    teks.contains("jogja") || teks.contains("yogya")
}

fn catatan_kota(kota: &str) -> String {
    format!("Dihitung dari pusat {kota}. Nyalakan GPS atau tulis tempatnya supaya lebih tepat")
}

fn nama_hari(t: NaiveDate) -> &'static str {
    HARI[t.weekday().num_days_from_monday() as usize]
}

impl Aplikasi {
    /// Satu rencana untuk tiap hari. Daftar pilihan selalu satu.
    pub async fn cari(&self, p: &Permintaan<'_>) -> Result<Vec<Rencana>, Galat> {
        let mut catatan = Vec::new();
        p.pelapor.mulai("Memahami pertanyaanmu");
        let mut bacaan = match self.baca(p, &mut catatan).await {
            Some(b) => b,
            None => self.bacaan_kata_kunci(p),
        };
        if catatan.is_empty() {
            p.pelapor.hasil(ringkas(&bacaan));
        } else {
            p.pelapor.masalah("Asisten pintar tidak tersedia, jadi dibaca dari kata kuncinya");
        }

        let berangkat = bacaan
            .tanggal
            .as_deref()
            .and_then(|t| NaiveDate::parse_from_str(t, "%Y-%m-%d").ok())
            .filter(|t| (0..=MAKS_HARI_KE_DEPAN).contains(&(*t - p.tanggal).num_days()))
            .unwrap_or(p.tanggal);
        let diminta = p.hari.unwrap_or_else(|| tanya::jumlah_hari(p.pertanyaan)).clamp(1, tanya::MAKS_HARI);
        if diminta > 1 {
            // Meminta beberapa hari berarti meminta rencana, bukan daftar.
            bacaan.bentuk = Bentuk::Perjalanan;
        }
        let jumlah = if memilih(&bacaan) { 1 } else { diminta };

        let jam_diminta = p.jam_mulai.or_else(|| bacaan.jam_mulai.as_deref().and_then(data::menit).filter(|m| *m < 1440));
        // Rencana beberapa hari yang diminta sore atau malam dimulai besok pagi.
        let sudah_sore = jumlah > 1 && jam_diminta.is_none() && berangkat == p.tanggal && p.kini >= 17 * 60;
        let berangkat = if sudah_sore { berangkat.checked_add_days(Days::new(1)).unwrap_or(berangkat) } else { berangkat };

        let mut hasil: Vec<Rencana> = Vec::new();
        for ke in 0..jumlah {
            let mut b = bacaan.clone();
            let mut p = p.clone();
            let tanggal = berangkat.checked_add_days(Days::new(ke as u64)).unwrap_or(berangkat);
            if jumlah > 1 {
                b.batas_menit = None;
                p.awalan = format!("Hari {}: ", ke + 1);
            }
            if let Some(kemarin) = hasil.last() {
                // Yang sudah didapat tidak dicari lagi, dan malamnya kembali ke titik semula atau penginapan.
                b.keinginan.retain(|k| kemarin.belum.contains(&nama_minat(k)));
                b.viral = false;
                p.lewati.extend(hasil.iter().flat_map(|r| r.perhentian.iter().map(|x| x.id.clone())));
                p.asal_tetap = p.penginapan.clone().or(Some(hasil[0].asal.clone()));
            }
            let mulai = match jam_diminta.filter(|_| ke == 0) {
                Some(jam) => jam,
                // Untuk hari lain, jam sekarang tidak ada artinya.
                None if tanggal != p.tanggal => 8 * 60,
                None if jumlah > 1 => p.kini.max(8 * 60),
                None => p.kini,
            };
            let waktu = Waktu { mulai, hari: tanggal.weekday().number_from_monday(), hari_ke: tanggal.ordinal(), tanggal };
            let mut r = self.sehari_dengan_cuaca(&mut p, &b, &waktu).await?;
            r.tanggal = tanggal.to_string();
            r.hari_berangkat = (tanggal != p.tanggal || jumlah > 1)
                .then(|| format!("{} {} {}", nama_hari(tanggal), tanggal.day(), BULAN[tanggal.month0() as usize]));
            r.peringatan.splice(0..0, catatan.drain(..));
            hasil.push(r);
        }
        // Tujuan yang tidak muat di satu hari tetapi masuk hari lain bukan masalah.
        let semua: Vec<String> = hasil.iter().flat_map(|r| r.perhentian.iter().map(|x| x.nama.clone())).collect();
        for r in &mut hasil {
            r.peringatan.retain(|w| !semua.iter().any(|n| w.starts_with(n.as_str()) && w.contains("tidak masuk rencana")));
        }
        Ok(hasil)
    }

    async fn sehari_dengan_cuaca(&self, p: &mut Permintaan<'_>, b: &Bacaan, w: &Waktu) -> Result<Rencana, Galat> {
        let mut r = self.sehari(p, b, w).await?;
        if r.pilihan || r.perhentian.is_empty() || (w.tanggal - p.tanggal).num_days() > cuaca::MAKS_HARI {
            return Ok(r);
        }
        let mut diganti: Vec<String> = Vec::new();
        for putaran in 0..3 {
            p.lapor("Mengecek cuaca");
            let titik: Vec<_> = r.perhentian.iter().map(|x| ((x.lat, x.lng), x.tiba_menit)).collect();
            let ramalan = match self.peramal.ramal(&titik, w.tanggal).await {
                Ok(c) => c,
                Err(e) => {
                    self.keadaan.catat(Pihak::Cuaca, Some(&e));
                    p.pelapor.masalah(e);
                    break;
                }
            };
            self.keadaan.catat(Pihak::Cuaca, None);
            for (x, c) in r.perhentian.iter_mut().zip(ramalan) {
                x.cuaca = c;
            }
            let basah: Vec<_> = r.perhentian.iter().filter(|x| x.luar_ruang && x.cuaca.as_ref().is_some_and(|c| c.hujan)).collect();
            p.pelapor.hasil(match basah.len() {
                0 => "Tidak ada hujan yang mengganggu".to_string(),
                n => format!("Diperkirakan hujan di {n} tempat terbuka"),
            });
            if !p.hindari_hujan || basah.is_empty() || putaran == 2 {
                break;
            }
            diganti.extend(basah.iter().map(|x| x.nama.clone()));
            p.lewati.extend(basah.iter().map(|x| x.id.clone()));
            r = self.sehari(p, b, w).await?;
        }
        if !diganti.is_empty() {
            r.peringatan.insert(0, format!("{} dilewati karena diperkirakan hujan", diganti.join(", ")));
        }
        Ok(r)
    }

    async fn sehari(&self, p: &Permintaan<'_>, bacaan: &Bacaan, waktu: &Waktu) -> Result<Rencana, Galat> {
        let mut catatan = Vec::new();
        let mut hasil = match &self.geoapify {
            Some(g) => match self.dengan_geoapify(g, p, bacaan, waktu, &mut catatan).await {
                Err(e) if e.kode == "peta" => {
                    self.keadaan.catat(Pihak::Peta, Some(&e.pesan));
                    p.pelapor.masalah("Layanan peta bermasalah, mencoba data contoh");
                    // Data contoh hanya masuk akal bila posisinya memang di sekitar Jogja.
                    catatan.clear();
                    let Ok(r) = self.dengan_contoh(p, bacaan, waktu, &mut catatan) else { return Err(e) };
                    catatan.insert(0, format!("{}. Sementara memakai data contoh", e.pesan));
                    r
                }
                Ok(r) => {
                    self.keadaan.catat(Pihak::Peta, None);
                    r
                }
                lain => lain?,
            },
            None => self.dengan_contoh(p, bacaan, waktu, &mut catatan)?,
        };
        catatan.append(&mut hasil.peringatan);
        hasil.peringatan = catatan;
        Ok(hasil)
    }

    async fn baca(&self, p: &Permintaan<'_>, catatan: &mut Vec<String>) -> Option<Bacaan> {
        let claude = self.claude.as_ref()?;
        let teks = p.pertanyaan.trim();
        if teks.is_empty() {
            return None;
        }
        let kunci = format!("{} {} {teks}", p.tanggal, p.kini / 60);
        if let Some(b) = self.ingatan.bacaan.ambil(&kunci) {
            return Some(b);
        }
        let hasil = if self.kuota.ambil(Layanan::Claude, 1, &p.tanggal.to_string()) {
            let waktu = format!("{} {}, pukul {}", nama_hari(p.tanggal), p.tanggal, rencana::jam(p.kini));
            claude.baca(teks, &waktu).await
        } else {
            Err("Batas harian Claude tercapai".to_string())
        };
        match hasil {
            Ok(b) => {
                self.keadaan.catat(Pihak::Claude, None);
                self.ingatan.bacaan.simpan(kunci, b.clone());
                Some(b)
            }
            Err(e) => {
                self.keadaan.catat(Pihak::Claude, Some(&e));
                catatan.push(format!("{e}. Pertanyaan dibaca dengan kata kunci"));
                None
            }
        }
    }

    /// Kata kunci diubah ke bentuk yang sama dengan bacaan Claude.
    fn bacaan_kata_kunci(&self, p: &Permintaan<'_>) -> Bacaan {
        let m = tanya::baca(p.pertanyaan, &self.contoh);
        let nama = |id: &String| self.contoh.iter().find(|t| &t.id == id).map(|t| t.nama.clone());
        let geser = tanya::geser_hari(p.pertanyaan, p.tanggal.weekday().number_from_monday());
        Bacaan {
            kota: Some("Jogja".to_string()).filter(|_| di_jogja(p.pertanyaan)),
            posisi: m.asal.as_ref().map(|(n, _)| n.clone()),
            tujuan: m.tujuan.iter().filter_map(|id| Some(Tujuan { nama: nama(id)?, tahap: m.tahap(id) })).collect(),
            hindari: m.hindari.iter().filter_map(nama).collect(),
            keinginan: m
                .minat
                .iter()
                .filter_map(|x| {
                    let kategori = serde_json::from_value(serde_json::Value::String(x.clone())).ok()?;
                    Some(Keinginan { kategori, kata_cari: x.clone(), tahap: m.tahap(x) })
                })
                .collect(),
            batas_menit: m.batas_menit,
            tanggal: p.tanggal.checked_add_days(Days::new(geser as u64)).map(|t| t.to_string()),
            jam_mulai: None,
            dekat: m.dekat,
            bentuk: if m.minat.len() == 1 && m.minat[0] != "senja" && m.batas_menit.is_none() { Bentuk::Pilihan } else { Bentuk::Perjalanan },
            viral: tanya::minta_viral(p.pertanyaan),
        }
    }

    fn dengan_contoh(&self, p: &Permintaan<'_>, b: &Bacaan, w: &Waktu, catatan: &mut Vec<String>) -> Result<Rencana, Galat> {
        let mut m = maksud_dasar(b);
        m.sehari_penuh = !p.awalan.is_empty();
        if b.viral {
            catatan.push("Info tempat viral butuh Geoapify dan Claude. Ini daftar biasa".into());
        }
        if let Some(k) = b.kota.as_ref().filter(|k| !di_jogja(k)) {
            return Err(galat("luar_jangkauan", format!("Data contoh baru mencakup Jogja, belum {k}")));
        }
        let asal = match (&b.posisi, p.lokasi) {
            _ if p.asal_tetap.is_some() => p.asal_tetap.clone().expect("sudah diperiksa"),
            // Posisi yang ditulis lebih jelas maksudnya daripada GPS.
            (Some(nama), _) => {
                let Some((_, nama, t)) = tanya::kenali(nama, &self.contoh) else {
                    return Err(galat("luar_jangkauan", format!("{nama} belum ada di data contoh. Pakai GPS atau tulis tempat lain di Jogja")));
                };
                Asal { nama, lat: t.0, lng: t.1, dari_gps: false }
            }
            (None, Some(t)) if rencana::dalam_jangkauan(t) => rencana::asal_gps(t),
            (None, lokasi) if b.kota.is_some() && (p.tanpa_gps || lokasi.is_some()) => {
                catatan.push(catatan_kota("Jogja"));
                Asal { nama: "pusat Jogja".into(), lat: JOGJA.0, lng: JOGJA.1, dari_gps: false }
            }
            (None, Some(_)) => {
                return Err(galat(
                    "luar_jangkauan",
                    "Lokasimu di luar Jogja, sedangkan data contoh baru mencakup Jogja. Tulis titik awalnya, misalnya \"saya di Malioboro\"",
                ));
            }
            (None, None) => return Err(butuh_lokasi()),
        };
        for Tujuan { nama, tahap } in &b.tujuan {
            match tanya::kenali(nama, &self.contoh) {
                Some((Some(t), ..)) => tuju(&mut m, t, *tahap),
                _ => catatan.push(format!("{nama} belum ada di data contoh")),
            }
        }
        m.hindari = self.hindari(b, &self.contoh);
        m.terbenam = Some(geo::terbenam((asal.lat, asal.lng), w.hari_ke));
        if memilih(b) {
            return Ok(rencana::pilih(asal, w.mulai, w.hari, &m, &p.lewati, &self.contoh));
        }
        p.lapor("Menyusun urutan perjalanan");
        let (mut tempat, mut lewati) = (self.contoh.clone(), p.lewati.clone());
        selera(p, &m, (asal.lat, asal.lng), &mut tempat, &mut lewati);
        let mut r = rencana::susun(asal, w.mulai, w.hari, &m, &lewati, &tempat);
        if let Some(ke) = p.penginapan.as_ref().filter(|_| !r.perhentian.is_empty()) {
            r.perkirakan_pulang(ke);
        }
        p.pelapor.hasil(format!("{} perhentian", r.perhentian.len()));
        Ok(r)
    }

    fn hindari(&self, b: &Bacaan, tempat: &[Tempat]) -> Vec<String> {
        let dikenal: Vec<String> = b.hindari.iter().filter_map(|n| Some(tanya::kenali(n, &self.contoh)?.0?.id.clone())).collect();
        let sama = |t: &Tempat| b.hindari.iter().any(|h| !h.trim().is_empty() && t.nama.to_lowercase().contains(&h.trim().to_lowercase()));
        tempat.iter().filter(|t| dikenal.contains(&t.id) || sama(t)).map(|t| t.id.clone()).collect()
    }

    fn bayar(&self, kredit: u32, p: &Permintaan<'_>) -> Result<(), String> {
        if kredit == 0 || self.kuota.ambil(Layanan::Geoapify, kredit, &p.tanggal.to_string()) {
            Ok(())
        } else {
            Err("Batas harian Geoapify tercapai".into())
        }
    }

    async fn titik(&self, g: &Geoapify, nama: &str, dekat: Option<Titik>, p: &Permintaan<'_>) -> Result<Option<Tempat>, String> {
        let kunci = format!("{} {}", nama.to_lowercase(), dekat.map_or("kota".into(), petak));
        if let Some(t) = self.ingatan.titik.ambil(&kunci) {
            return Ok(t);
        }
        self.bayar(1, p)?;
        let t = g.titik(nama, dekat).await?;
        self.ingatan.titik.simpan(kunci, t.clone());
        Ok(t)
    }

    async fn dengan_geoapify(
        &self,
        g: &Geoapify,
        p: &Permintaan<'_>,
        b: &Bacaan,
        w: &Waktu,
        catatan: &mut Vec<String>,
    ) -> Result<Rencana, Galat> {
        p.lapor("Mencari titik awalmu");
        let kota: Option<(String, Titik)> = match &b.kota {
            None => None,
            Some(k) if di_jogja(k) => Some(("Jogja".into(), JOGJA)),
            Some(k) => self.titik(g, k, None, p).await.map_err(galat_peta)?.map(|t| (t.nama, (t.lat, t.lng))),
        };
        let gps = p.lokasi.filter(|t| kota.as_ref().is_none_or(|(_, k)| geo::km_lurus(*t, *k) <= KM_KOTA));
        let dekat = kota.as_ref().map(|k| k.1).or(p.lokasi).unwrap_or(JOGJA);
        let lengkap = |nama: &str| match &b.kota {
            Some(k) if !nama.to_lowercase().contains(&k.split(',').next().unwrap_or(k).trim().to_lowercase()) => format!("{nama}, {k}"),
            _ => nama.to_string(),
        };
        let asal = match (&b.posisi, gps, &kota) {
            _ if p.asal_tetap.is_some() => p.asal_tetap.clone().expect("sudah diperiksa"),
            (Some(nama), ..) => {
                let dikenal = tanya::kenali(nama, &self.contoh).filter(|_| rencana::dalam_jangkauan(dekat));
                let (nama, t) = match dikenal {
                    Some((_, n, t)) => (n, t),
                    None => match self.titik(g, &lengkap(nama), Some(dekat), p).await.map_err(galat_peta)? {
                        Some(t) => (t.nama, (t.lat, t.lng)),
                        None if kota.is_some() => {
                            let (k, t) = kota.clone().unwrap_or_default();
                            catatan.push(format!("{nama} tidak ditemukan. {}", catatan_kota(&k)));
                            (format!("pusat {k}"), t)
                        }
                        None => return Err(galat("luar_jangkauan", format!("{nama} tidak ditemukan. Tulis nama yang lebih lengkap, atau pakai GPS"))),
                    },
                };
                Asal { nama, lat: t.0, lng: t.1, dari_gps: false }
            }
            (None, Some(t), _) => rencana::asal_gps(t),
            (None, None, Some((k, t))) if p.tanpa_gps || p.lokasi.is_some() => {
                catatan.push(catatan_kota(k));
                Asal { nama: format!("pusat {k}"), lat: t.0, lng: t.1, dari_gps: false }
            }
            _ => return Err(butuh_lokasi()),
        };
        let pusat = (asal.lat, asal.lng);
        p.pelapor.hasil(asal.nama.clone());
        let mut m = maksud_dasar(b);
        m.sehari_penuh = !p.awalan.is_empty();
        m.terbenam = Some(geo::terbenam(pusat, w.hari_ke));

        // Data contoh sudah dipilih dan jamnya lebih lengkap, jadi didahulukan di sekitar Jogja.
        let mut tempat: Vec<Tempat> = if rencana::dalam_jangkauan(pusat) { self.contoh.clone() } else { vec![] };
        for Tujuan { nama, tahap } in b.tujuan.iter().take(3) {
            if let Some((Some(t), ..)) = tanya::kenali(nama, &tempat) {
                tuju(&mut m, t, *tahap);
                continue;
            }
            match self.titik(g, &lengkap(nama), Some(pusat), p).await.map_err(galat_peta)? {
                Some(t) if geoapify::terjangkau(pusat, &t) => {
                    tuju(&mut m, &t, *tahap);
                    tempat.push(t);
                }
                Some(t) => catatan.push(format!("{} terlalu jauh untuk perjalanan ini", t.nama)),
                None => catatan.push(format!("{nama} tidak ditemukan")),
            }
        }

        let mut viral = None;
        if b.viral {
            p.lapor("Mencari info tempat viral di web");
            match self.viral(g, p, b, pusat).await {
                Ok(v) if v.is_empty() => catatan.push("Tidak ada info tempat viral di sekitar sini. Ini daftar biasa".into()),
                Ok(v) => {
                    p.pelapor.hasil(format!("{} tempat disebut di web", v.len()));
                    viral = Some(v)
                }
                Err(e) => {
                    p.pelapor.masalah(e.clone());
                    catatan.push(format!("{e}. Info viral tidak tersedia, jadi ini daftar biasa"))
                }
            }
        }
        if memilih(b) {
            let mut hasil = match viral {
                Some(v) => self.pilihan_viral(asal, w, p, b, &v),
                None => {
                    p.lapor("Mencari yang kamu minta di sekitar");
                    self.cari_semua(g, p, pusat, &pencarian(b, false), &mut tempat).await?;
                    m.hindari = self.hindari(b, &tempat);
                    let sedikit = rencana::pilih(asal.clone(), w.mulai, w.hari, &m, &p.lewati, &tempat);
                    if b.dekat && sedikit.perhentian.len() < 3 {
                        self.cari_semua(g, p, pusat, &pencarian(&Bacaan { dekat: false, ..b.clone() }, false), &mut tempat).await?;
                        rencana::pilih(asal, w.mulai, w.hari, &m, &p.lewati, &tempat)
                    } else {
                        sedikit
                    }
                }
            };
            hasil.sumber = "geoapify";
            p.pelapor.hasil(format!("{} pilihan", hasil.perhentian.len() + hasil.tanpa_titik.len()));
            return Ok(hasil);
        }
        // Untuk perjalanan, tempat viral ikut dipertimbangkan dan lebih diutamakan.
        for mut t in viral.into_iter().flatten().filter_map(|(_, t)| t).filter(|t| t.sumber_titik != "alamat") {
            t.bobot = 12.0;
            gabung(&mut tempat, t);
        }
        p.lapor("Mencari tempat wisata dan makan di sekitar");
        self.cari_semua(g, p, pusat, &pencarian(b, true), &mut tempat).await?;
        p.pelapor.hasil(format!("{} tempat ditemukan", tempat.len()));
        m.hindari = self.hindari(b, &tempat);

        // Waktu tempuh asli sering lebih lama. Bila ada yang keburu tutup, susun lagi dengan waktu itu.
        let mut lewati = p.lewati.clone();
        selera(p, &m, pusat, &mut tempat, &mut lewati);
        p.lapor("Menyusun urutan dan menghitung waktu di jalan");
        let mut terbaik: Option<(usize, Rencana)> = None;
        for putaran in 0..MAKS_SUSUN {
            let mut hasil = rencana::susun(asal.clone(), w.mulai, w.hari, &m, &lewati, &tempat);
            hasil.sumber = "geoapify";
            if hasil.perhentian.is_empty() {
                terbaik = terbaik.or(Some((0, hasil)));
                break;
            }
            let mut titik = vec![pusat];
            titik.extend(hasil.perhentian.iter().map(|x| (x.lat, x.lng)));
            titik.extend(p.penginapan.iter().map(|x| (x.lat, x.lng)));
            let r = match self.rute(g, &titik, p).await {
                Ok(r) => r,
                Err(e) if e == geoapify::TAK_TERCAPAI && putaran + 1 < MAKS_SUSUN => {
                    // Titik kawasan alam sering jatuh di tengah hutan, jauh dari gerbangnya.
                    let alam = |id: &String| tempat.iter().any(|t| &t.id == id && t.tag.iter().any(|x| x == "wisata alam" || x == "taman nasional"));
                    let baru: Vec<String> = hasil.perhentian.iter().map(|x| x.id.clone()).filter(|id| alam(id) && !m.tujuan.contains(id)).collect();
                    if baru.is_empty() {
                        catatan.push(format!("{e}. Jarak dan waktu memakai perkiraan"));
                        terbaik = terbaik.or(Some((0, hasil)));
                        break;
                    }
                    lewati.extend(baru);
                    continue;
                }
                Err(e) => {
                    // Rencana sebelumnya yang sudah memakai rute asli lebih baik daripada perkiraan.
                    if terbaik.is_none() {
                        catatan.push(format!("{e}. Jarak dan waktu memakai perkiraan"));
                        terbaik = Some((0, hasil));
                    }
                    break;
                }
            };
            let perkiraan = hasil.total_menit_jalan as f64 / (1.0 + m.lambat);
            let jumlah_ruas = hasil.perhentian.len();
            let r_menit: Vec<i32> = r.ruas.iter().take(jumlah_ruas).map(|x| x.1).collect();
            let ruas_pulang = p.penginapan.as_ref().and(r.ruas.last().copied());
            let tutup = hasil.pakai_rute(&r.ruas, r.garis, w.mulai, w.hari, &tempat);
            if let Some((ke, (km, menit))) = p.penginapan.as_ref().zip(ruas_pulang) {
                hasil.pasang_pulang(ke, km, menit);
            }
            let nyata: i32 = r_menit.iter().sum();
            m.lambat = m.lambat.max(nyata as f64 / perkiraan.max(1.0) * 1.1 - 1.0).min(2.0);
            if putaran > 0 {
                // Waktunya sudah disesuaikan dan tetap tidak sempat, jadi tempat selingan dilepas.
                lewati.extend(tutup.iter().filter(|id| !m.tujuan.contains(id)).cloned());
            }
            let jumlah = tutup.len();
            if terbaik.as_ref().is_none_or(|(n, _)| jumlah < *n) {
                terbaik = Some((jumlah, hasil));
            }
            if jumlah == 0 {
                break;
            }
        }
        let mut hasil = terbaik.expect("minimal satu putaran").1;
        if hasil.pulang.is_none()
            && let Some(ke) = p.penginapan.as_ref().filter(|_| !hasil.perhentian.is_empty())
        {
            hasil.perkirakan_pulang(ke);
        }
        p.pelapor.hasil(format!("{} perhentian, {} km", hasil.perhentian.len(), hasil.total_km.to_string().replace('.', ",")));
        Ok(hasil)
    }

    /// Tempat yang dibutuhkan di jalan, dari yang terdekat. Tidak memakai Claude.
    pub async fn kebutuhan(&self, k: Kebutuhan, p: &Permintaan<'_>) -> Result<Rencana, Galat> {
        let g = self.geoapify.as_ref().ok_or_else(|| galat("peta", "Fitur ini butuh API key Geoapify"))?;
        let t = p.lokasi.ok_or_else(butuh_lokasi)?;
        let (kategori, label) = k.cari();
        p.lapor(&format!("Mencari {} terdekat", k.dalam_kalimat()));
        let c = |radius_m| Cari { kategori, nama: None, syarat: None, tanpa_nama: Some(label), tag: vec![], senja: false, radius_m, jumlah: 20 };
        let mut tempat = Vec::new();
        let mut hasil = self.cari_semua(g, p, t, &[c(5000)], &mut tempat).await;
        if hasil.is_ok() && tempat.len() < 3 {
            hasil = self.cari_semua(g, p, t, &[c(30000)], &mut tempat).await;
        }
        self.keadaan.catat(Pihak::Peta, hasil.as_ref().err().map(|e| e.pesan.as_str()));
        hasil?;
        for x in &mut tempat {
            let daerah = x.catatan.split_once(" di ").map(|(_, d)| format!(" di {d}")).unwrap_or_default();
            x.catatan = format!("{label}{daerah}");
        }
        let m = Maksud { dekat: true, ..Default::default() };
        let hari = p.tanggal.weekday().number_from_monday();
        let mut r = rencana::pilih(rencana::asal_gps(t), p.kini, hari, &m, &p.lewati, &tempat);
        (r.sumber, r.tanggal) = ("geoapify", p.tanggal.to_string());
        p.pelapor.hasil(format!("{} ditemukan", r.perhentian.len()));
        Ok(r)
    }

    /// Menghitung ulang sisa perjalanan dari posisi dan jam sekarang.
    pub async fn susun_ulang(&self, dari: Titik, mulai: i32, sisa: &[Sisa], pulang: Option<Titik>, p: &Permintaan<'_>) -> SusunUlang {
        let urutan = rencana::urutkan_sisa(dari, mulai, sisa);
        let terurut: Vec<&Sisa> = urutan.iter().map(|i| &sisa[*i]).collect();
        let mut titik = vec![dari];
        titik.extend(terurut.iter().map(|s| (s.lat, s.lng)).chain(pulang));
        let asli = match &self.geoapify {
            Some(g) if titik.len() > 1 => self.rute(g, &titik, p).await.map_err(|e| eprintln!("Susun ulang memakai perkiraan: {e}")).ok(),
            _ => None,
        };
        let perkiraan = asli.is_none();
        let ruas = asli.map_or_else(
            || titik.windows(2).map(|w| geo::km_jalan(w[0], w[1])).map(|km| (km, geo::menit_jalan(km))).collect::<Vec<_>>(),
            |r| r.ruas,
        );
        SusunUlang {
            urutan_berubah: urutan.windows(2).any(|w| w[0] > w[1]),
            perhentian: rencana::jadwal_sisa(mulai, &terurut, &ruas),
            perkiraan,
        }
    }

    async fn cari_semua(&self, g: &Geoapify, p: &Permintaan<'_>, pusat: Titik, daftar: &[Cari], tempat: &mut Vec<Tempat>) -> Result<(), Galat> {
        let kunci = |c: &Cari| (c.clone(), petak(pusat));
        let kredit = daftar.iter().filter(|c| self.ingatan.pencarian.ambil(&kunci(c)).is_none()).map(Cari::kredit).sum();
        self.bayar(kredit, p).map_err(galat_peta)?;
        let tugas = daftar.iter().map(|c| async move {
            let kunci = (c.clone(), petak(pusat));
            if let Some(t) = self.ingatan.pencarian.ambil(&kunci) {
                return Ok(t);
            }
            let t = g.cari(c, pusat).await?;
            self.ingatan.pencarian.simpan(kunci, t.clone());
            Ok::<_, String>(t)
        });
        for hasil in bersama(tugas.collect()).await {
            for t in hasil.map_err(galat_peta)? {
                gabung(tempat, t);
            }
        }
        Ok(())
    }

    /// Usulan nama untuk lokasi foto. Kosong bila tidak diketahui, karena pengguna bisa menulisnya sendiri.
    pub async fn nama_lokasi(&self, t: Titik, p: &Permintaan<'_>) -> Option<String> {
        let g = self.geoapify.as_ref()?;
        self.bayar(1, p).ok()?;
        g.nama_titik(t).await.ok().flatten()
    }

    /// Tempat viral dari web beserta titiknya di peta, bila ketemu.
    async fn viral(&self, g: &Geoapify, p: &Permintaan<'_>, b: &Bacaan, pusat: Titik) -> Result<Vec<(TempatViral, Option<Tempat>)>, String> {
        let claude = self.claude.as_ref().ok_or("Claude belum aktif")?;
        let minat: Vec<String> = b.keinginan.iter().map(|k| k.kata_cari.trim().to_lowercase()).collect();
        let kunci = format!("{} {} {}", p.tanggal, petak(pusat), minat.join(","));
        if let Some(v) = self.ingatan.viral.ambil(&kunci) {
            return Ok(v);
        }
        let daerah = match self.ingatan.daerah.ambil(&petak(pusat)) {
            Some(d) => d,
            None => {
                self.bayar(1, p)?;
                let d = g.daerah(pusat).await?;
                self.ingatan.daerah.simpan(petak(pusat), d.clone());
                d
            }
        }
        .ok_or("Nama daerahmu tidak ditemukan")?;
        if !self.kuota.ambil(Layanan::Claude, HARGA_VIRAL, &p.tanggal.to_string()) {
            return Err("Batas harian Claude tercapai".into());
        }
        let bulan = format!("{} {}", BULAN[p.tanggal.month0() as usize], p.tanggal.year());
        let ditemukan = claude.viral(p.pertanyaan.trim(), &daerah, &bulan).await?;
        self.bayar(ditemukan.len() as u32, p)?;
        let mut hasil: Vec<(TempatViral, Option<Tempat>)> = Vec::new();
        for (i, kelompok) in ditemukan.chunks(MAKS_PENCARIAN).enumerate() {
            if i > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
            let titik = bersama(kelompok.iter().map(|v| g.titik_tepat(&v.nama, &v.alamat, pusat)).collect()).await;
            for (v, t) in kelompok.iter().zip(titik) {
                // Tanpa titik, tempatnya tetap bisa dibuka lewat pencarian Google Maps.
                let t = t.unwrap_or_else(|e| {
                    eprintln!("Titik {} gagal: {e}", v.nama);
                    None
                });
                let t = t.map(|t| Tempat { jenis: v.jenis, nama: v.nama.clone(), catatan: v.alasan.clone(), ..t });
                hasil.push((v.clone(), t));
            }
        }
        // Yang belum ada di peta diperkirakan dari nama jalannya.
        let belum: Vec<usize> = (0..hasil.len()).filter(|i| hasil[*i].1.is_none()).collect();
        if self.bayar(belum.len() as u32, p).is_ok() {
            for kelompok in belum.chunks(MAKS_PENCARIAN) {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                let titik = bersama(kelompok.iter().map(|i| g.titik_alamat(&hasil[*i].0.alamat, pusat)).collect()).await;
                for (i, t) in kelompok.iter().zip(titik) {
                    let t = t.unwrap_or_else(|e| {
                        eprintln!("Alamat {} gagal: {e}", hasil[*i].0.nama);
                        None
                    });
                    hasil[*i].1 = t.map(|t| perkiraan(&hasil[*i].0, t));
                }
            }
        }
        self.ingatan.viral.simpan(kunci, hasil.clone());
        Ok(hasil)
    }

    fn pilihan_viral(&self, asal: Asal, w: &Waktu, p: &Permintaan<'_>, b: &Bacaan, viral: &[(TempatViral, Option<Tempat>)]) -> Rencana {
        let batas = if b.dekat { KM_VIRAL_DEKAT } else { KM_KOTA };
        let pusat = (asal.lat, asal.lng);
        let mut tempat: Vec<Tempat> = Vec::new();
        for t in viral.iter().filter_map(|(_, t)| t.as_ref()).filter(|t| geo::km_lurus(pusat, (t.lat, t.lng)) <= batas) {
            if !tempat.iter().any(|x| x.id == t.id) {
                tempat.push(t.clone());
            }
        }
        // Jenisnya sudah disaring Claude, jadi minat tidak diperiksa lagi.
        let m = Maksud { dekat: b.dekat, hindari: self.hindari(b, &tempat), ..Default::default() };
        let mut hasil = rencana::pilih(asal, w.mulai, w.hari, &m, &p.lewati, &tempat);
        for h in &mut hasil.perhentian {
            let Some((v, _)) = viral.iter().find(|(v, _)| v.nama == h.nama) else { continue };
            h.sumber_web = Some(v.sumber.clone());
            h.tujuan_maps = h.lokasi_perkiraan.then(|| format!("{}, {}", v.nama, v.alamat));
        }
        let dihindari = |n: &str| b.hindari.iter().any(|h| !h.trim().is_empty() && n.to_lowercase().contains(&h.trim().to_lowercase()));
        hasil.tanpa_titik = viral
            .iter()
            .filter(|(v, t)| t.is_none() && !dihindari(&v.nama))
            .map(|(v, _)| TanpaTitik {
                nama: v.nama.clone(),
                catatan: v.alasan.clone(),
                sumber_web: v.sumber.clone(),
                maps_url: rencana::cari_maps(&format!("{}, {}", v.nama, v.alamat)),
            })
            .collect();
        hasil
    }

    async fn rute(&self, g: &Geoapify, titik: &[Titik], p: &Permintaan<'_>) -> Result<Rute, String> {
        let kunci = titik.iter().map(|t| format!("{:.4},{:.4}", t.0, t.1)).collect::<Vec<_>>().join("|");
        if let Some(r) = self.ingatan.rute.ambil(&kunci) {
            return Ok(r);
        }
        self.bayar(titik.len() as u32 - 1, p)?;
        let r = g.rute(titik).await?;
        self.ingatan.rute.simpan(kunci, r.clone());
        Ok(r)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kebutuhan {
    Spbu,
    Masjid,
    Atm,
    Toilet,
    Bengkel,
    Apotek,
    RumahSakit,
    Penginapan,
}

impl Kebutuhan {
    fn cari(self) -> (&'static str, &'static str) {
        match self {
            Self::Spbu => ("service.vehicle.fuel", "SPBU"),
            Self::Masjid => ("religion.place_of_worship.islam", "Masjid"),
            Self::Atm => ("service.financial.atm", "ATM"),
            Self::Toilet => ("amenity.toilet", "Toilet"),
            Self::Bengkel => ("service.vehicle.repair", "Bengkel"),
            Self::Apotek => ("healthcare.pharmacy", "Apotek"),
            Self::RumahSakit => ("healthcare.hospital", "Rumah sakit"),
            Self::Penginapan => ("accommodation", "Penginapan"),
        }
    }

    pub fn dalam_kalimat(self) -> String {
        let label = self.cari().1;
        // Singkatan tetap huruf besar.
        if matches!(self, Self::Spbu | Self::Atm) { label.into() } else { label.to_lowercase() }
    }
}

#[derive(Debug, Serialize)]
pub struct SusunUlang {
    perhentian: Vec<rencana::Baru>,
    urutan_berubah: bool,
    /// Rute asli tidak tersedia, jadi waktunya dihitung dari jarak lurus.
    perkiraan: bool,
}

/// Kalimat singkat tentang apa yang dipahami dari pertanyaan.
fn ringkas(b: &Bacaan) -> String {
    let mut isi: Vec<String> = b.tujuan.iter().map(|t| t.nama.clone()).collect();
    isi.extend(b.keinginan.iter().map(nama_minat).filter(|n| !n.is_empty()));
    if b.viral {
        isi.push("yang sedang viral".into());
    }
    if isi.is_empty() { "Rute terbaik dari posisimu".into() } else { format!("Kamu mencari {}", isi.join(", ")) }
}

/// Memakai tempat tersimpan: yang sudah pernah dilewati, yang diinginkan dan disukai didahulukan.
fn selera(p: &Permintaan<'_>, m: &Maksud, pusat: Titik, tempat: &mut Vec<Tempat>, lewati: &mut Vec<String>) {
    for s in p.tersimpan {
        let sama = |t: &Tempat| t.id == s.id || (geo::km_lurus((t.lat, t.lng), (s.lat, s.lng)) < 0.3 && t.nama.eq_ignore_ascii_case(&s.nama));
        let ada = tempat.iter().position(sama);
        let suka = s.nilai >= 4;
        match (s.status, ada) {
            (StatusTempat::Pernah, Some(i)) if !suka => {
                if !m.tujuan.contains(&tempat[i].id) {
                    lewati.push(tempat[i].id.clone());
                }
            }
            (StatusTempat::Pernah, Some(i)) => tempat[i].bobot += 2.0,
            (StatusTempat::Ingin, Some(i)) => tempat[i].bobot += 6.0,
            (StatusTempat::Ingin, None) if geo::km_lurus(pusat, (s.lat, s.lng)) <= KM_KOTA => {
                let v = TempatViral { nama: s.nama.clone(), jenis: s.jenis, alamat: String::new(), alasan: s.catatan.clone(), sumber: String::new() };
                tempat.push(Tempat { id: s.id.clone(), sumber_titik: "tersimpan".into(), bobot: 14.0, ..perkiraan(&v, (s.lat, s.lng)) });
            }
            _ => {}
        }
    }
}

/// Tempat viral yang lokasinya hanya diketahui sampai nama jalannya.
fn perkiraan(v: &TempatViral, t: Titik) -> Tempat {
    Tempat {
        id: format!("alamat:{}", v.nama.to_lowercase()),
        nama: v.nama.clone(),
        alias: vec![],
        jenis: v.jenis,
        tag: vec![],
        lat: t.0,
        lng: t.1,
        buka: "08:00".into(),
        tutup: "21:00".into(),
        libur: vec![],
        sumber_jam: "tidak_ada".into(),
        sumber_titik: "alamat".into(),
        durasi: 50,
        bobot: 3.0,
        senja: false,
        catatan: v.alasan.clone(),
        jadwal: None,
    }
}

/// Pengguna ingin memilih satu tempat, bukan dibuatkan rangkaian.
fn memilih(b: &Bacaan) -> bool {
    b.bentuk == Bentuk::Pilihan && b.tujuan.is_empty() && (b.viral || !b.keinginan.is_empty())
}

/// Petak sekitar 1 km, supaya GPS yang bergeser sedikit tidak memicu pencarian baru.
fn petak(t: Titik) -> String {
    format!("{:.2},{:.2}", t.0, t.1)
}

/// Menambahkan tempat tanpa menggandakan yang sudah ada.
fn gabung(tempat: &mut Vec<Tempat>, baru: Tempat) {
    let nama = baru.nama.to_lowercase();
    let sama = |t: &Tempat| {
        let km = geo::km_lurus((t.lat, t.lng), (baru.lat, baru.lng));
        // Gerbang, diorama, atau wahana di dalam tempat contoh bukan tujuan tersendiri.
        let bagian = km < KM_BAGIAN && t.sumber_titik != "geoapify" && (t.jenis, baru.jenis) == (Jenis::Wisata, Jenis::Wisata);
        t.id == baru.id || bagian || (km < 0.6 && (t.nama.to_lowercase() == nama || t.alias.iter().any(|a| nama.contains(a.as_str()))))
    };
    match tempat.iter_mut().find(|t| sama(t)) {
        // Tempat yang muncul di dua pencarian memenuhi kedua keinginan.
        Some(t) => {
            t.tag.extend(baru.tag);
            t.senja |= baru.senja;
        }
        None => tempat.push(baru),
    }
}

fn nama_minat(k: &Keinginan) -> String {
    if k.kategori == Kategori::Lainnya { k.kata_cari.trim().to_lowercase() } else { k.kategori.nama().to_string() }
}

fn tuju(m: &mut Maksud, t: &Tempat, tahap: i32) {
    if !m.tujuan.contains(&t.id) {
        m.tahap.insert(t.id.clone(), tahap);
        m.tujuan.push(t.id.clone());
    }
}

fn maksud_dasar(b: &Bacaan) -> Maksud {
    let mut m = Maksud { batas_menit: b.batas_menit.filter(|m| (30..=1440).contains(m)), dekat: b.dekat, campur: b.keinginan.is_empty(), ..Default::default() };
    for (nama, tahap) in b.keinginan.iter().map(|k| (nama_minat(k), k.tahap)).filter(|(n, _)| !n.is_empty()) {
        if !m.minat.contains(&nama) {
            m.tahap.insert(nama.clone(), tahap);
            m.minat.push(nama);
        }
    }
    m
}

/// Menjalankan semua pencarian bersamaan dan menjaga urutannya.
async fn bersama<F: Future>(tugas: Vec<F>) -> Vec<F::Output> {
    let mut tugas: Vec<_> = tugas.into_iter().map(|t| (Box::pin(t), None)).collect();
    std::future::poll_fn(move |cx| {
        let mut selesai = true;
        for (t, hasil) in &mut tugas {
            if hasil.is_none() {
                match t.as_mut().poll(cx) {
                    std::task::Poll::Ready(h) => *hasil = Some(h),
                    std::task::Poll::Pending => selesai = false,
                }
            }
        }
        if selesai {
            std::task::Poll::Ready(tugas.iter_mut().filter_map(|(_, h)| h.take()).collect())
        } else {
            std::task::Poll::Pending
        }
    })
    .await
}

/// Keinginan lebih dulu, lalu wisata dan makan umum untuk mengisi sisa rencana.
/// Tanpa `pengisi`, hanya yang diminta yang dicari.
fn pencarian(b: &Bacaan, pengisi: bool) -> Vec<Cari> {
    let radius = |m: u32| if b.dekat { 6000 } else { m };
    let senja = b.keinginan.iter().any(|k| k.kategori == Kategori::Senja);
    let mut daftar: Vec<Cari> = Vec::new();
    for k in &b.keinginan {
        let tag = nama_minat(k);
        if tag.is_empty() {
            continue;
        }
        let (kategori, nama, syarat) = match k.kategori {
            Kategori::Makan => (MAKAN, None, None),
            Kategori::Gudeg | Kategori::Sate | Kategori::Soto | Kategori::Mie => ("catering", Some(tag.clone()), None),
            Kategori::Vegetarian => (MAKAN, None, Some("vegetarian")),
            Kategori::Kopi => ("catering.cafe", None, None),
            Kategori::Pantai => ("beach", None, None),
            Kategori::Candi => (
                "tourism.sights.place_of_worship.temple,tourism.sights.archaeological_site,tourism.sights.ruines",
                None,
                None,
            ),
            Kategori::Museum => ("entertainment.museum", None, None),
            Kategori::Sejarah => ("heritage,tourism.sights.archaeological_site,entertainment.museum", None, None),
            Kategori::Alam => ("national_park,natural.protected_area,tourism.attraction.viewpoint", None, None),
            Kategori::Sejuk => ("national_park,natural.protected_area", None, None),
            Kategori::Senja => ("tourism.attraction.viewpoint", None, None),
            Kategori::Belanja => ("commercial.marketplace,commercial.gift_and_souvenir", None, None),
            Kategori::Anak => ("entertainment.zoo,entertainment.theme_park", None, None),
            Kategori::Lainnya => ("tourism,entertainment,natural,catering,commercial", Some(tag.clone()), None),
        };
        // Satu tempat bisa memenuhi "pantai" dan "sunset" sekaligus.
        let cocok_senja = senja && matches!(k.kategori, Kategori::Pantai | Kategori::Alam | Kategori::Candi | Kategori::Senja);
        let mut semua_tag = vec![tag];
        if cocok_senja && k.kategori != Kategori::Senja {
            semua_tag.push("senja".into());
        }
        let c = Cari { kategori, nama, syarat, tanpa_nama: None, tag: semua_tag, senja: cocok_senja, radius_m: radius(60000), jumlah: 40 };
        if !daftar.contains(&c) {
            daftar.push(c);
        }
    }
    let ada_makan = daftar.iter().any(|c| c.kategori == MAKAN);
    let umum = |kategori, jenis, radius_m, jumlah| Cari {
        kategori,
        nama: None,
        syarat: None,
        tanpa_nama: None,
        tag: if jenis == Jenis::Makan { vec!["makan".into()] } else { vec![] },
        senja: false,
        radius_m: radius(radius_m),
        jumlah,
    };
    let pengisi = pengisi || daftar.is_empty();
    if pengisi {
        daftar.push(umum(WISATA, Jenis::Wisata, 40000, 60));
    }
    if pengisi && !ada_makan {
        daftar.push(umum(MAKAN, Jenis::Makan, 20000, 40));
    }
    daftar.truncate(MAKS_PENCARIAN);
    daftar
}

const MAKAN: &str = "catering.restaurant,catering.fast_food";
const WISATA: &str = "tourism.attraction,entertainment.museum,entertainment.zoo,beach";

#[cfg(test)]
mod uji {
    use super::*;

    fn ingin(kategori: Kategori) -> Bacaan {
        Bacaan {
            keinginan: vec![Keinginan { kategori, kata_cari: kategori.nama().into(), tahap: 1 }],
            bentuk: Bentuk::Pilihan,
            dekat: true,
            ..Default::default()
        }
    }

    #[test]
    fn pilihan_restoran_tidak_mencari_wisata() {
        let daftar = pencarian(&ingin(Kategori::Makan), false);
        assert_eq!(daftar.iter().map(|c| c.kategori).collect::<Vec<_>>(), [MAKAN]);
        // Tanpa jenis, misalnya "tempat viral" saat web tidak tersedia, keduanya dicari.
        assert_eq!(pencarian(&Bacaan { viral: true, ..Default::default() }, false).len(), 2);
    }

    #[test]
    fn pilihan_restoran_hanya_berisi_tempat_makan() {
        let app = Aplikasi { contoh: data::muat(), claude: None, geoapify: None, kuota: Kuota::baru(None, 1, 1), ingatan: Default::default(), peramal: Peramal::baru(None).unwrap(), keadaan: Default::default() };
        let pelapor = Pelapor::default();
        let p = Permintaan {
            pertanyaan: "restoran terdekat",
            lokasi: Some(JOGJA),
            tanpa_gps: false,
            jam_mulai: None,
            lewati: vec![],
            kini: 12 * 60,
            tanggal: NaiveDate::from_ymd_opt(2026, 12, 30).unwrap(),
            hari: None,
            penginapan: None,
            hindari_hujan: false,
            tersimpan: &[],
            pelapor: &pelapor,
            asal_tetap: None,
            awalan: String::new(),
        };
        let b = app.bacaan_kata_kunci(&p);
        assert!(memilih(&b));
        let r = app.dengan_contoh(&p, &b, &Waktu { mulai: 720, hari: 3, hari_ke: 364, tanggal: p.tanggal }, &mut vec![]).ok().unwrap();
        assert!(r.pilihan && r.perhentian.len() > 2);
        assert!(r.perhentian.iter().all(|x| x.jenis == Jenis::Makan));
        assert!(r.perhentian.is_sorted_by(|a, b| a.km <= b.km));
    }

    #[test]
    fn bagian_tempat_contoh_tidak_digandakan() {
        let contoh = data::muat();
        let keraton = contoh.iter().find(|t| t.nama == "Keraton Yogyakarta").unwrap();
        let baru = |nama: &str, geser: f64, jenis| Tempat {
            id: nama.into(),
            nama: nama.into(),
            alias: vec![],
            jenis,
            lat: keraton.lat + geser,
            sumber_titik: "geoapify".into(),
            ..keraton.clone()
        };
        let mut semua = contoh.clone();
        gabung(&mut semua, baru("Karaton Ngayogyakarta Hadiningrat", 0.0, Jenis::Wisata));
        assert_eq!(semua.len(), contoh.len());
        gabung(&mut semua, baru("Warung Dekat", 0.0, Jenis::Makan));
        gabung(&mut semua, baru("Museum Lain", 0.0025, Jenis::Wisata));
        assert_eq!(semua.len(), contoh.len() + 2);
    }
}
