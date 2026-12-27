//! Login satu pengguna dengan username dan kata sandi. Sesi disimpan di cookie bertanda tangan, jadi tetap berlaku setelah server dimulai ulang.
//! Mengganti username atau kata sandi membatalkan semua sesi.
use argon2::Argon2;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const NAMA_COOKIE: &str = "sesi";
const UMUR_DETIK: u64 = 30 * 24 * 3600;
const PANJANG_MINIMAL: usize = 12;
const MAKS_GAGAL: usize = 10;
const JENDELA: Duration = Duration::from_secs(15 * 60);

pub struct Masuk {
    kunci: [u8; 32],
    percobaan: Mutex<VecDeque<Instant>>,
    /// Cookie hanya dikirim lewat HTTPS. Dimatikan untuk localhost.
    aman: bool,
}

#[derive(Debug, PartialEq)]
pub enum Tolak {
    Salah,
    TerlaluSering,
}

/// Username tidak membedakan huruf besar, supaya koreksi otomatis di HP tidak menggagalkan login.
fn turunkan(nama: &str, sandi: &str) -> [u8; 32] {
    let gabung = format!("{}\0{sandi}", nama.trim().to_lowercase());
    let mut k = [0; 32];
    Argon2::default().hash_password_into(gabung.as_bytes(), b"itenary-ai/sesi-v2", &mut k).expect("ukuran kunci tetap");
    k
}

fn detik_kini() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Masuk {
    pub fn baru(nama: &str, sandi: &str, aman: bool) -> Result<Self, String> {
        if sandi.chars().count() < PANJANG_MINIMAL {
            return Err(format!("KATA_SANDI terlalu pendek, minimal {PANJANG_MINIMAL} karakter"));
        }
        Ok(Self { kunci: turunkan(nama, sandi), percobaan: Mutex::default(), aman })
    }

    fn tanda(&self, isi: &str) -> Hmac<Sha256> {
        let mut m = Hmac::<Sha256>::new_from_slice(&self.kunci).expect("panjang kunci bebas");
        m.update(isi.as_bytes());
        m
    }

    /// Memeriksa username dan kata sandi, lalu mengembalikan isi header Set-Cookie. Lambat dengan sengaja.
    pub fn coba(&self, nama: &str, sandi: &str) -> Result<String, Tolak> {
        {
            // Dicatat sebelum diperiksa, supaya percobaan serentak tetap terhitung.
            let mut p = self.percobaan.lock().unwrap_or_else(|e| e.into_inner());
            while p.front().is_some_and(|t| t.elapsed() > JENDELA) {
                p.pop_front();
            }
            if p.len() >= MAKS_GAGAL {
                return Err(Tolak::TerlaluSering);
            }
            p.push_back(Instant::now());
        }
        // Dibandingkan lewat tanda tangan, yang waktunya tidak bergantung pada isi.
        let coba = Self { kunci: turunkan(nama, sandi), percobaan: Mutex::default(), aman: self.aman };
        let bukti = coba.tanda("sandi").finalize().into_bytes();
        self.tanda("sandi").verify_slice(&bukti).map_err(|_| Tolak::Salah)?;
        self.percobaan.lock().unwrap_or_else(|e| e.into_inner()).clear();
        Ok(self.cookie(&self.token(detik_kini() + UMUR_DETIK), UMUR_DETIK))
    }

    fn token(&self, sampai: u64) -> String {
        let hex: String = self.tanda(&format!("sesi {sampai}")).finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect();
        format!("{sampai}.{hex}")
    }

    fn cookie(&self, isi: &str, umur: u64) -> String {
        format!("{NAMA_COOKIE}={isi}; Path=/; HttpOnly; SameSite=Strict; Max-Age={umur}{}", if self.aman { "; Secure" } else { "" })
    }

    pub fn keluar(&self) -> String {
        self.cookie("", 0)
    }

    /// Memeriksa isi header Cookie.
    pub fn sah(&self, cookie: &str) -> bool {
        cookie.split(';').filter_map(|c| c.trim().split_once('=')).any(|(n, v)| n == NAMA_COOKIE && self.token_sah(v))
    }

    fn token_sah(&self, token: &str) -> bool {
        let Some((sampai, hex)) = token.split_once('.') else { return false };
        let Ok(batas) = sampai.parse::<u64>() else { return false };
        if hex.len() != 64 || !hex.is_ascii() {
            return false;
        }
        let bita: Option<Vec<u8>> = (0..32).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect();
        batas > detik_kini() && bita.is_some_and(|b| self.tanda(&format!("sesi {batas}")).verify_slice(&b).is_ok())
    }
}

#[cfg(test)]
mod uji {
    use super::*;

    const SANDI: &str = "sandi-khusus-tes";

    #[test]
    fn sesi_hanya_untuk_sandi_yang_benar() {
        let m = Masuk::baru("amar", SANDI, true).unwrap();
        let c = m.coba(" Amar", SANDI).unwrap();
        assert!(c.contains("HttpOnly") && c.contains("Secure") && c.contains("SameSite=Strict"));
        let isi = c.split(';').next().unwrap();
        assert!(m.sah(&format!("lain=1; {isi}")));
        assert!(!m.sah(&isi.replace("sesi=1", "sesi=2")));
        assert!(!m.sah("sesi=") && !m.sah("") && !m.sah("sesi=9999999999.00"));
        assert!(!m.sah(&format!("sesi={}", m.token(detik_kini() - 1))));
        assert!(!Masuk::baru("amar", "sandi-lain-untuk-tes", true).unwrap().sah(isi));
        assert!(!Masuk::baru("lain", SANDI, true).unwrap().sah(isi));
        assert_eq!(m.coba("lain", SANDI), Err(Tolak::Salah));
    }

    #[test]
    fn percobaan_dibatasi_dan_sandi_pendek_ditolak() {
        assert!(Masuk::baru("amar", "pendek", false).is_err());
        let m = Masuk::baru("amar", SANDI, false).unwrap();
        for _ in 0..MAKS_GAGAL {
            assert_eq!(m.coba("amar", "salah"), Err(Tolak::Salah));
        }
        assert_eq!(m.coba("amar", SANDI), Err(Tolak::TerlaluSering));
    }
}
