//! Menggabungkan Claude, Geoapify, dan data contoh. Setiap layanan yang gagal punya cadangan.
use crate::claude::{Bacaan, Claude, Kategori, Keinginan, Tujuan};
use crate::data::{self, Jenis, Tempat};
use crate::geo::{self, Titik};
use crate::geoapify::{self, Cari, Geoapify, Rute};
use crate::kuota::{Kuota, Layanan};
use crate::rencana::{self, Asal, Rencana};
use crate::tanya::{self, Maksud};
use chrono::{Datelike, Days, NaiveDate};
use std::{collections::HashMap, hash::Hash, sync::Mutex};

/// Paket gratis Geoapify menerima 5 permintaan per detik.
const MAKS_PENCARIAN: usize = 4;
/// Tiap penyusunan ulang memakai paling banyak 5 kredit rute.
const MAKS_SUSUN: usize = 4;
const KM_BAGIAN: f64 = 0.2;
const MAKS_HARI_KE_DEPAN: i64 = 60;
/// GPS di luar jarak ini berarti pengguna merencanakan kota lain.
const KM_KOTA: f64 = 45.0;
const JOGJA: Titik = (-7.7932, 110.3658);

pub struct Aplikasi {
    pub contoh: Vec<Tempat>,
    pub claude: Option<Claude>,
    pub geoapify: Option<Geoapify>,
    pub kuota: Kuota,
    pub ingatan: Ingatan,
}

/// Jawaban yang sudah dibayar, supaya tombol Lewati tidak menagih lagi.
#[derive(Default)]
pub struct Ingatan {
    bacaan: Simpanan<String, Bacaan>,
    pencarian: Simpanan<(Cari, String), Vec<Tempat>>,
    titik: Simpanan<String, Option<Tempat>>,
    rute: Simpanan<String, Rute>,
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

pub struct Permintaan<'a> {
    pub pertanyaan: &'a str,
    pub lokasi: Option<Titik>,
    /// GPS sudah dicoba dan gagal, jadi pusat kota boleh dipakai.
    pub tanpa_gps: bool,
    pub jam_mulai: Option<i32>,
    pub lewati: &'a [String],
    pub kini: i32,
    pub tanggal: NaiveDate,
}

struct Waktu {
    mulai: i32,
    /// 1 = Senin sampai 7 = Minggu, pada hari berangkat.
    hari: u32,
    /// Hari ke berapa dalam setahun, untuk jam matahari terbenam.
    hari_ke: u32,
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
    pub async fn rekomendasi(&self, p: &Permintaan<'_>) -> Result<Rencana, Galat> {
        let mut catatan = Vec::new();
        let bacaan = match self.baca(p, &mut catatan).await {
            Some(b) => b,
            None => self.bacaan_kata_kunci(p),
        };

        let tanggal = bacaan
            .tanggal
            .as_deref()
            .and_then(|t| NaiveDate::parse_from_str(t, "%Y-%m-%d").ok())
            .filter(|t| (0..=MAKS_HARI_KE_DEPAN).contains(&(*t - p.tanggal).num_days()))
            .unwrap_or(p.tanggal);
        let hari_lain = tanggal != p.tanggal;
        let waktu = Waktu {
            mulai: p
                .jam_mulai
                .or_else(|| bacaan.jam_mulai.as_deref().and_then(data::menit).filter(|m| *m < 1440))
                // Untuk hari lain, jam sekarang tidak ada artinya.
                .unwrap_or(if hari_lain { 8 * 60 } else { p.kini }),
            hari: tanggal.weekday().number_from_monday(),
            hari_ke: tanggal.ordinal(),
        };

        let mut hasil = match &self.geoapify {
            Some(g) => match self.dengan_geoapify(g, p, &bacaan, &waktu, &mut catatan).await {
                Err(e) if e.kode == "peta" => {
                    // Data contoh hanya masuk akal bila posisinya memang di sekitar Jogja.
                    catatan.clear();
                    let Ok(r) = self.dengan_contoh(p, &bacaan, &waktu, &mut catatan) else { return Err(e) };
                    catatan.insert(0, format!("{}. Sementara memakai data contoh", e.pesan));
                    r
                }
                lain => lain?,
            },
            None => self.dengan_contoh(p, &bacaan, &waktu, &mut catatan)?,
        };
        catatan.append(&mut hasil.peringatan);
        hasil.peringatan = catatan;
        hasil.hari_berangkat =
            hari_lain.then(|| format!("{} {} {}", nama_hari(tanggal), tanggal.day(), BULAN[tanggal.month0() as usize]));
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
                self.ingatan.bacaan.simpan(kunci, b.clone());
                Some(b)
            }
            Err(e) => {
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
        }
    }

    fn dengan_contoh(&self, p: &Permintaan<'_>, b: &Bacaan, w: &Waktu, catatan: &mut Vec<String>) -> Result<Rencana, Galat> {
        let mut m = maksud_dasar(b);
        if let Some(k) = b.kota.as_ref().filter(|k| !di_jogja(k)) {
            return Err(galat("luar_jangkauan", format!("Data contoh baru mencakup Jogja, belum {k}")));
        }
        let asal = match (&b.posisi, p.lokasi) {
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
        Ok(rencana::susun(asal, w.mulai, w.hari, &m, p.lewati, &self.contoh))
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
        let mut m = maksud_dasar(b);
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

        let kunci = |c: &Cari| (c.clone(), petak(pusat));
        let daftar = pencarian(b);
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
                gabung(&mut tempat, t);
            }
        }
        m.hindari = self.hindari(b, &tempat);

        // Waktu tempuh asli sering lebih lama. Bila ada yang keburu tutup, susun lagi dengan waktu itu.
        let mut lewati = p.lewati.to_vec();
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
            let tutup = hasil.pakai_rute(&r.ruas, r.garis, w.mulai, w.hari, &tempat);
            m.lambat = m.lambat.max(hasil.total_menit_jalan as f64 / perkiraan.max(1.0) * 1.1 - 1.0).min(2.0);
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
        Ok(terbaik.expect("minimal satu putaran").1)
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
    let mut m = Maksud { batas_menit: b.batas_menit.filter(|m| (30..=1440).contains(m)), dekat: b.dekat, ..Default::default() };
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
fn pencarian(b: &Bacaan) -> Vec<Cari> {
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
        let c = Cari { kategori, nama, syarat, tag: semua_tag, senja: cocok_senja, radius_m: radius(60000), jumlah: 40 };
        if !daftar.contains(&c) {
            daftar.push(c);
        }
    }
    let ada_makan = daftar.iter().any(|c| c.kategori == MAKAN);
    let umum = |kategori, jenis, radius_m, jumlah| Cari {
        kategori,
        nama: None,
        syarat: None,
        tag: if jenis == Jenis::Makan { vec!["makan".into()] } else { vec![] },
        senja: false,
        radius_m: radius(radius_m),
        jumlah,
    };
    daftar.push(umum(WISATA, Jenis::Wisata, 40000, 60));
    if !ada_makan {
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
