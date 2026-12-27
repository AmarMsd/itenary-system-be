//! Catatan kegiatan dalam bahasa sehari-hari, untuk halaman Aktivitas dan proses yang sedang berjalan.
use crate::simpan::{Hasil, baca_json, tulis_json};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, path::PathBuf, sync::Mutex};
use tokio::sync::mpsc::UnboundedSender;

const MAKS_CATATAN: usize = 200;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Langkah {
    pub teks: String,
    #[serde(default)]
    pub hasil: Option<String>,
    /// Langkah ini gagal, tetapi pekerjaan dilanjutkan dengan cara lain.
    #[serde(default)]
    pub masalah: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Berhasil,
    /// Ada hasil, tetapi salah satu layanan bermasalah.
    Sebagian,
    Gagal,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catatan {
    /// Waktu setempat, "YYYY-MM-DD HH.MM".
    pub waktu: String,
    pub judul: String,
    pub ringkasan: String,
    pub status: Status,
    #[serde(default)]
    pub detik: u64,
    #[serde(default)]
    pub langkah: Vec<Langkah>,
}

/// Mengirim langkah ke layar pengguna sambil mencatatnya.
#[derive(Default)]
pub struct Pelapor {
    kirim: Option<UnboundedSender<Vec<Langkah>>>,
    langkah: Mutex<Vec<Langkah>>,
}

impl Pelapor {
    pub fn baru(kirim: UnboundedSender<Vec<Langkah>>) -> Self {
        Self { kirim: Some(kirim), langkah: Mutex::default() }
    }

    fn ubah(&self, f: impl FnOnce(&mut Vec<Langkah>)) {
        let mut l = self.langkah.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut l);
        if let Some(k) = &self.kirim {
            // Pengguna boleh menutup halaman di tengah proses.
            let _ = k.send(l.clone());
        }
    }

    pub fn mulai(&self, teks: impl Into<String>) {
        self.ubah(|l| l.push(Langkah { teks: teks.into(), hasil: None, masalah: false }));
    }

    pub fn hasil(&self, teks: impl Into<String>) {
        self.ubah(|l| {
            if let Some(x) = l.last_mut() {
                x.hasil = Some(teks.into());
            }
        });
    }

    pub fn masalah(&self, teks: impl Into<String>) {
        self.ubah(|l| {
            if let Some(x) = l.last_mut() {
                (x.hasil, x.masalah) = (Some(teks.into()), true);
            }
        });
    }

    pub fn semua(&self) -> Vec<Langkah> {
        self.langkah.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

pub struct Aktivitas {
    berkas: PathBuf,
    isi: Mutex<VecDeque<Catatan>>,
}

impl Aktivitas {
    pub fn buka(berkas: PathBuf) -> Self {
        // Catatan ini boleh hilang, jadi file yang rusak dimulai dari kosong.
        let isi = baca_json(&berkas).unwrap_or_else(|e| {
            eprintln!("{e}");
            VecDeque::new()
        });
        Self { berkas, isi: Mutex::new(isi) }
    }

    pub fn catat(&self, c: Catatan) -> Hasil<()> {
        let mut isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        isi.push_front(c);
        isi.truncate(MAKS_CATATAN);
        tulis_json(&self.berkas, &*isi)
    }

    pub fn semua(&self) -> Vec<Catatan> {
        self.isi.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }

    pub fn kosongkan(&self) -> Hasil<()> {
        let mut isi = self.isi.lock().unwrap_or_else(|e| e.into_inner());
        tulis_json(&self.berkas, &VecDeque::<Catatan>::new())?;
        isi.clear();
        Ok(())
    }
}
