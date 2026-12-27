//! Batas pemakaian harian. Disimpan ke file supaya tidak kembali ke nol saat server dijalankan ulang.
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layanan {
    Claude,
    Geoapify,
}

#[derive(Default, Serialize, Deserialize)]
struct Catatan {
    tanggal: String,
    terpakai: HashMap<Layanan, u32>,
}

pub struct Kuota {
    berkas: Option<PathBuf>,
    batas: HashMap<Layanan, u32>,
    catatan: Mutex<Catatan>,
}

impl Kuota {
    pub fn baru(berkas: Option<PathBuf>, claude: u32, geoapify: u32) -> Self {
        let catatan = berkas
            .as_ref()
            .and_then(|b| std::fs::read_to_string(b).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let batas = [(Layanan::Claude, claude), (Layanan::Geoapify, geoapify)].into();
        Self { berkas, batas, catatan: Mutex::new(catatan) }
    }

    /// Pemakaian hari ini dan batasnya.
    pub fn lihat(&self, layanan: Layanan, tanggal: &str) -> (u32, u32) {
        let c = self.catatan.lock().unwrap_or_else(|e| e.into_inner());
        let terpakai = if c.tanggal == tanggal { c.terpakai.get(&layanan).copied().unwrap_or(0) } else { 0 };
        (terpakai, self.batas[&layanan])
    }

    /// Mencatat `n` pemakaian sebelum panggilan dikirim. `false` berarti batas hari ini tercapai.
    pub fn ambil(&self, layanan: Layanan, n: u32, tanggal: &str) -> bool {
        let mut c = self.catatan.lock().unwrap_or_else(|e| e.into_inner());
        if c.tanggal != tanggal {
            *c = Catatan { tanggal: tanggal.to_string(), terpakai: HashMap::new() };
        }
        let terpakai = c.terpakai.entry(layanan).or_default();
        if *terpakai + n > self.batas[&layanan] {
            return false;
        }
        *terpakai += n;
        if let Some(b) = &self.berkas
            && let Err(e) = std::fs::write(b, serde_json::to_string(&*c).unwrap_or_default())
        {
            // Tanpa catatan, batas tidak bisa dijamin setelah server dijalankan ulang.
            eprintln!("Gagal menyimpan catatan kuota: {e}");
            return false;
        }
        true
    }
}
